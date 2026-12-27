use super::*;

    use super::*;

    pub const BACKEND_NAME: &str = "onnxruntime-cpu";

    pub struct Backend {
        encoder: ort::session::Session,
        segmenter: ort::session::Session,
        estimator: ort::session::Session,
        bd2dur: ort::session::Session,
    }

    pub struct Output {
        pub durations: Vec<f32>,
        pub presence: Vec<bool>,
        pub scores: Vec<f32>,
        pub mask_n: Vec<bool>,
    }

    fn environment() -> Result<&'static ort::environment::Environment, String> {
        use std::sync::OnceLock;
        static ENV: OnceLock<ort::environment::Environment> = OnceLock::new();
        if let Some(env) = ENV.get() {
            return Ok(env);
        }
        let env = ort::init()
            .with_name("vokaledit")
            .with_telemetry(false)
            .build()
            .map_err(|error| format!("Cannot start ONNX Runtime: {error}"))?;
        let _ = ENV.set(env);
        ENV.get().ok_or_else(|| "Cannot start ONNX Runtime".to_string())
    }

    fn load_session(env: &ort::environment::Environment, path: &Path) -> Result<ort::session::Session, String> {
        let mut builder = ort::session::Session::builder(env)
            .map_err(|error| format!("Cannot create ONNX session: {error}"))?
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)
            .map_err(|error| format!("Cannot configure ONNX session: {error}"))?
            .with_intra_threads(std::thread::available_parallelism().map_or(2, |n| n.get().min(4)))
            .map_err(|error| format!("Cannot configure ONNX session: {error}"))?;
        builder
            .commit_from_file(path)
            .map_err(|error| format!("Cannot load GAME model {}: {error}", path.display()))
    }

    impl Backend {
        pub fn load(folder: &Path, _config: &GameConfig) -> Result<Self, String> {
            let env = environment()?;
            Ok(Self {
                encoder: load_session(env, &folder.join("encoder.onnx"))?,
                segmenter: load_session(env, &folder.join("segmenter.onnx"))?,
                estimator: load_session(env, &folder.join("estimator.onnx"))?,
                bd2dur: load_session(env, &folder.join("bd2dur.onnx"))?,
            })
        }

        fn has_input(session: &ort::session::Session, name: &str) -> bool {
            session.inputs().iter().any(|input| input.name() == name)
        }

        pub fn run(
            mut self,
            waveform: &[f32],
            config: &GameConfig,
            options: &GameOptions,
            reporter: &mut Reporter<'_>,
        ) -> Result<Output, String> {
            use ort::value::Tensor;
            let duration = waveform.len() as f32 / config.samplerate as f32;

            // 1. Encoder: waveform [1, L], duration [1] -> x_seg, x_est, maskT
            let encoder_start = Instant::now();
            reporter.report(8.0, "GAME encoder", None, true);
            let waveform_tensor = Tensor::from_array(([1usize, waveform.len()], waveform.to_vec().into_boxed_slice()))
                .map_err(|error| format!("GAME encoder input: {error}"))?;
            let duration_tensor = Tensor::from_array(([1usize], vec![duration].into_boxed_slice()))
                .map_err(|error| format!("GAME encoder input: {error}"))?;
            let encoder_outputs = self
                .encoder
                .run(ort::inputs![
                    "waveform" => waveform_tensor,
                    "duration" => duration_tensor,
                ])
                .map_err(|error| format!("GAME encoder failed: {error}"))?;
            let (x_seg, x_est, mask_t, frames, embedding) = {
                let (x_seg_shape, x_seg) = encoder_outputs["x_seg"]
                    .try_extract_tensor::<f32>()
                    .map_err(|error| format!("GAME encoder output x_seg: {error}"))?;
                let (_, x_est) = encoder_outputs["x_est"]
                    .try_extract_tensor::<f32>()
                    .map_err(|error| format!("GAME encoder output x_est: {error}"))?;
                let (_, mask_t) = encoder_outputs["maskT"]
                    .try_extract_tensor::<bool>()
                    .map_err(|error| format!("GAME encoder output maskT: {error}"))?;
                let dims = x_seg_shape.iter().map(|dim| *dim as usize).collect::<Vec<_>>();
                let frames = dims.get(1).copied().unwrap_or(0);
                let embedding = dims.get(2).copied().unwrap_or(0);
                if frames == 0 || embedding == 0 || x_seg.len() != frames * embedding {
                    return Err("GAME encoder returned an empty feature tensor".into());
                }
                (
                    x_seg.to_vec(),
                    x_est.to_vec(),
                    mask_t.to_vec(),
                    frames,
                    embedding,
                )
            };
            log("game-a2s", &format!("stage encoder: {:.0} ms | frames={} embedding={}", encoder_start.elapsed().as_secs_f64() * 1000.0, frames, embedding));
            if reporter.cancelled() {
                return Err("Note extraction cancelled".into());
            }

            // 2. Segmenter: D3PM loop when config.loop is true.
            let segmenter_start = Instant::now();
            let known_boundaries = vec![false; frames];
            let mut boundaries = known_boundaries.clone();
            let language_id = config.language_id(options.language);
            let steps = if config.loop_sampling { options.sampling_steps.max(1) } else { 1 };
            for step in 0..steps {
                if reporter.cancelled() {
                    return Err("Note extraction cancelled".into());
                }
                reporter.report(15.0 + 55.0 * step as f32 / steps as f32, "GAME segmenter", None, false);
                let x_seg_tensor = Tensor::from_array(([1usize, frames, embedding], x_seg.clone().into_boxed_slice()))
                    .map_err(|error| format!("GAME segmenter input: {error}"))?;
                let known_tensor = Tensor::from_array(([1usize, frames], known_boundaries.clone().into_boxed_slice()))
                    .map_err(|error| format!("GAME segmenter input: {error}"))?;
                let mask_tensor = Tensor::from_array(([1usize, frames], mask_t.clone().into_boxed_slice()))
                    .map_err(|error| format!("GAME segmenter input: {error}"))?;
                let threshold = Tensor::from_array(((), vec![options.boundary_threshold].into_boxed_slice()))
                    .map_err(|error| format!("GAME segmenter input: {error}"))?;
                let radius = Tensor::from_array(((), vec![options.boundary_radius].into_boxed_slice()))
                    .map_err(|error| format!("GAME segmenter input: {error}"))?;
                let mut inputs: std::collections::HashMap<&str, ort::value::DynTensor> = std::collections::HashMap::new();
                inputs.insert("x_seg", x_seg_tensor.upcast());
                inputs.insert("known_boundaries", known_tensor.upcast());
                inputs.insert("maskT", mask_tensor.upcast());
                inputs.insert("threshold", threshold.upcast());
                inputs.insert("radius", radius.upcast());
                if Self::has_input(&self.segmenter, "prev_boundaries") {
                    let previous = if config.loop_sampling { boundaries.clone() } else { known_boundaries.clone() };
                    let tensor = Tensor::from_array(([1usize, frames], previous.into_boxed_slice()))
                        .map_err(|error| format!("GAME segmenter input: {error}"))?;
                    inputs.insert("prev_boundaries", tensor.upcast());
                }
                if Self::has_input(&self.segmenter, "t") {
                    let t = if config.loop_sampling && steps > 1 { step as f32 / steps as f32 } else { 0.0 };
                    let tensor = Tensor::from_array(([1usize], vec![t].into_boxed_slice()))
                        .map_err(|error| format!("GAME segmenter input: {error}"))?;
                    inputs.insert("t", tensor.upcast());
                }
                if Self::has_input(&self.segmenter, "language") {
                    let tensor = Tensor::from_array(([1usize], vec![language_id].into_boxed_slice()))
                        .map_err(|error| format!("GAME segmenter input: {error}"))?;
                    inputs.insert("language", tensor.upcast());
                }
                let outputs = self
                    .segmenter
                    .run(inputs)
                    .map_err(|error| format!("GAME segmenter failed: {error}"))?;
                let (_, result) = outputs["boundaries"]
                    .try_extract_tensor::<bool>()
                    .map_err(|error| format!("GAME segmenter output: {error}"))?;
                if result.len() != frames {
                    return Err("GAME segmenter returned an unexpected shape".into());
                }
                boundaries = result.to_vec();
            }
            log("game-a2s", &format!("stage segmenter: {:.0} ms | steps={} frames={} language_id={}", segmenter_start.elapsed().as_secs_f64() * 1000.0, steps, frames, language_id));
            if reporter.cancelled() {
                return Err("Note extraction cancelled".into());
            }

            // 3. bd2dur: boundaries -> durations in seconds and maskN.
            let bd2dur_start = Instant::now();
            reporter.report(75.0, "GAME bd2dur", None, true);
            let boundaries_tensor = Tensor::from_array(([1usize, frames], boundaries.clone().into_boxed_slice()))
                .map_err(|error| format!("GAME bd2dur input: {error}"))?;
            let mask_tensor = Tensor::from_array(([1usize, frames], mask_t.clone().into_boxed_slice()))
                .map_err(|error| format!("GAME bd2dur input: {error}"))?;
            let converter_outputs = self
                .bd2dur
                .run(ort::inputs![
                    "boundaries" => boundaries_tensor,
                    "maskT" => mask_tensor,
                ])
                .map_err(|error| format!("GAME bd2dur failed: {error}"))?;
            let (durations, mask_n) = {
                let (_, durations) = converter_outputs["durations"]
                    .try_extract_tensor::<f32>()
                    .map_err(|error| format!("GAME bd2dur output durations: {error}"))?;
                let (_, mask_n) = converter_outputs["maskN"]
                    .try_extract_tensor::<bool>()
                    .map_err(|error| format!("GAME bd2dur output maskN: {error}"))?;
                (durations.to_vec(), mask_n.to_vec())
            };
            log("game-a2s", &format!("stage bd2dur: {:.0} ms | notes={}", bd2dur_start.elapsed().as_secs_f64() * 1000.0, durations.len()));
            if reporter.cancelled() {
                return Err("Note extraction cancelled".into());
            }

            // 4. Estimator: presence and continuous pitches.
            let estimator_start = Instant::now();
            reporter.report(85.0, "GAME estimator", None, true);
            let x_est_tensor = Tensor::from_array(([1usize, frames, embedding], x_est.into_boxed_slice()))
                .map_err(|error| format!("GAME estimator input: {error}"))?;
            let boundaries_tensor = Tensor::from_array(([1usize, frames], boundaries.into_boxed_slice()))
                .map_err(|error| format!("GAME estimator input: {error}"))?;
            let mask_tensor = Tensor::from_array(([1usize, frames], mask_t.clone().into_boxed_slice()))
                .map_err(|error| format!("GAME estimator input: {error}"))?;
            let mask_n_tensor = Tensor::from_array(([1usize, mask_n.len()], mask_n.clone().into_boxed_slice()))
                .map_err(|error| format!("GAME estimator input: {error}"))?;
            let score_threshold = Tensor::from_array(((), vec![options.presence_threshold].into_boxed_slice()))
                .map_err(|error| format!("GAME estimator input: {error}"))?;
            let estimator_outputs = self
                .estimator
                .run(ort::inputs![
                    "x_est" => x_est_tensor,
                    "boundaries" => boundaries_tensor,
                    "maskT" => mask_tensor,
                    "maskN" => mask_n_tensor,
                    "threshold" => score_threshold,
                ])
                .map_err(|error| format!("GAME estimator failed: {error}"))?;
            let (presence, scores) = {
                let (_, presence) = estimator_outputs["presence"]
                    .try_extract_tensor::<bool>()
                    .map_err(|error| format!("GAME estimator output presence: {error}"))?;
                let (_, scores) = estimator_outputs["scores"]
                    .try_extract_tensor::<f32>()
                    .map_err(|error| format!("GAME estimator output scores: {error}"))?;
                (presence.to_vec(), scores.to_vec())
            };
            log("game-a2s", &format!("stage estimator: {:.0} ms | notes={} voiced={}", estimator_start.elapsed().as_secs_f64() * 1000.0, scores.len(), presence.iter().filter(|v| **v).count()));
            Ok(Output {
                durations,
                presence,
                scores,
                mask_n,
            })
        }
    }
