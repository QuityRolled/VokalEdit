use super::*;

    pub fn backend_name(backend: GameBackend) -> &'static str {
        match backend {
            GameBackend::DirectMl => "onnxruntime-directml",
            GameBackend::Cpu => "onnxruntime-cpu",
        }
    }

    pub struct Backend {
        encoder: ort::session::Session,
        segmenter: ort::session::Session,
        estimator: ort::session::Session,
        bd2dur: ort::session::Session,
        backend: GameBackend,
        device_label: String,
    }

    pub struct Output {
        pub durations: Vec<f32>,
        pub presence: Vec<bool>,
        pub scores: Vec<f32>,
        pub mask_n: Vec<bool>,
    }

    #[cfg(target_os = "windows")]
    const ONNX_RUNTIME_VERSION: &str = "1.24.4 DirectML";
    #[cfg(not(target_os = "windows"))]
    const ONNX_RUNTIME_VERSION: &str = "1.31.0";

    #[cfg(target_os = "windows")]
    const DIRECTML_RUNTIME_FILES: [&str; 2] = ["onnxruntime_providers_shared.dll", "DirectML.dll"];

    fn library_file_names() -> &'static [&'static str] {
        #[cfg(target_os = "windows")]
        {
            &["onnxruntime.dll"]
        }
        #[cfg(target_os = "linux")]
        {
            &[
                "libonnxruntime.so.1.31.0",
                "libonnxruntime.so.1",
                "libonnxruntime.so",
            ]
        }
        #[cfg(target_os = "macos")]
        {
            &["libonnxruntime.dylib"]
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        {
            &[]
        }
    }

    /// Finds the ONNX Runtime shared library without loading it. `ORT_DYLIB_PATH`
    /// overrides the copy that ships next to the VokalEdit executable.
    fn runtime_library_path_from(
        executable_dir: &Path,
        override_path: Option<&str>,
    ) -> Result<PathBuf, String> {
        if let Some(value) = override_path.map(str::trim).filter(|value| !value.is_empty()) {
            let path = PathBuf::from(value);
            if path.is_file() {
                return Ok(path);
            }
            return Err(format!(
                "ORT_DYLIB_PATH is set to {}, but that file does not exist.",
                path.display()
            ));
        }
        for name in library_file_names() {
            let candidate = executable_dir.join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        let expected = library_file_names().join(" or ");
        Err(format!(
            "ONNX Runtime {ONNX_RUNTIME_VERSION} library ({expected}) was not found next to the application ({}). Reinstall VokalEdit, or set ORT_DYLIB_PATH to the ONNX Runtime shared library.",
            executable_dir.display()
        ))
    }

    fn runtime_library_path() -> Result<PathBuf, String> {
        let executable_dir = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let override_path = std::env::var("ORT_DYLIB_PATH").ok();
        runtime_library_path_from(&executable_dir, override_path.as_deref())
    }

    fn environment() -> Result<&'static ort::environment::Environment, String> {
        use std::sync::OnceLock;
        static ENV: OnceLock<ort::environment::Environment> = OnceLock::new();
        if let Some(env) = ENV.get() {
            return Ok(env);
        }
        // Loading the library is deferred to the first GAME run. The official
        // Windows build (DirectML package) and Linux build are baseline x86-64;
        // the CPU execution provider is still gated separately by
        // runtime_cpu_supported(), while GPU runs may load ORT on Ivy Bridge.
        let path = runtime_library_path()?;
        let env = ort::init_from(&path)
            .map_err(|error| {
                format!(
                    "Cannot load ONNX Runtime {ONNX_RUNTIME_VERSION} from {}: {error}. Install the Microsoft Visual C++ Runtime or reinstall VokalEdit.",
                    path.display()
                )
            })?
            .with_name("vokaledit")
            .with_telemetry(false)
            .build()
            .map_err(|error| format!("Cannot start ONNX Runtime: {error}"))?;
        let _ = ENV.set(env);
        ENV.get().ok_or_else(|| "Cannot start ONNX Runtime".to_string())
    }

    /// True when the DirectML support files are next to the executable (or
    /// next to an ORT_DYLIB_PATH override). Does not load any library.
    #[cfg(target_os = "windows")]
    fn directml_runtime_files_present() -> bool {
        let Ok(ort_path) = runtime_library_path() else {
            return false;
        };
        let executable_dir = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf));
        let dirs = [ort_path.parent().map(Path::to_path_buf), executable_dir];
        DIRECTML_RUNTIME_FILES.iter().all(|name| {
            dirs.iter()
                .flatten()
                .any(|dir| dir.join(name).is_file())
        })
    }

    #[cfg(target_os = "windows")]
    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll, Wake, Waker};
        struct ThreadWaker(std::thread::Thread);
        impl Wake for ThreadWaker {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
        let mut context = Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::park(),
            }
        }
    }

    /// Cached display name of the preferred DirectX 12 hardware adapter
    /// (discrete GPU first, then integrated; software adapters ignored).
    pub fn directml_device_name() -> Option<String> {
        #[cfg(target_os = "windows")]
        {
            use std::sync::OnceLock;
            static NAME: OnceLock<Option<String>> = OnceLock::new();
            NAME.get_or_init(|| {
                let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
                descriptor.backends = wgpu::Backends::DX12;
                let instance = wgpu::Instance::new(descriptor);
                let adapters = block_on(instance.enumerate_adapters(wgpu::Backends::DX12));
                let hardware: Vec<_> = adapters
                    .into_iter()
                    .filter(|adapter| {
                        matches!(
                            adapter.get_info().device_type,
                            wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu
                        )
                    })
                    .collect();
                hardware
                    .iter()
                    .find(|adapter| adapter.get_info().device_type == wgpu::DeviceType::DiscreteGpu)
                    .or_else(|| hardware.first())
                    .map(|adapter| adapter.get_info().name)
            })
            .clone()
        }
        #[cfg(not(target_os = "windows"))]
        {
            None
        }
    }

    /// Fast availability check for the UI: support files plus a DX12 adapter.
    pub fn directml_available() -> bool {
        #[cfg(target_os = "windows")]
        {
            directml_runtime_files_present() && directml_device_name().is_some()
        }
        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }

    /// Loads ONNX Runtime and verifies the DirectML execution provider API and
    /// a DX12 adapter. Only called when a GAME GPU run starts.
    pub fn directml_preflight() -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            if !directml_runtime_files_present() {
                return Err(
                    "DirectML runtime files (onnxruntime.dll, onnxruntime_providers_shared.dll, DirectML.dll) were not found next to VokalEdit. Reinstall VokalEdit."
                        .into(),
                );
            }
            environment()?;
            if ort::ep::directml::api().is_none() {
                return Err(
                    "The loaded ONNX Runtime library does not provide the DirectML execution provider. Reinstall VokalEdit or unset ORT_DYLIB_PATH."
                        .into(),
                );
            }
            if directml_device_name().is_none() {
                return Err("No DirectX 12 graphics adapter was found for DirectML GPU execution.".into());
            }
            Ok(())
        }
        #[cfg(not(target_os = "windows"))]
        {
            Err("DirectML GPU execution is available only on Windows.".into())
        }
    }

    /// Session options required by each execution provider. DirectML needs
    /// memory pattern disabled and sequential execution; the CPU path keeps
    /// the existing threaded, memory-pattern session.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MemoryProfile {
        Standard,
        LowMemory,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct SessionPlan {
        pub backend: GameBackend,
        pub memory_pattern: bool,
        pub parallel_execution: bool,
        pub intra_threads: usize,
        pub directml_high_performance_gpu: bool,
        /// `ep.dml.disable_graph_fusion=1`: graph fusion can pre-allocate a
        /// large fused workspace and fail with 0x8007000E on 8 GB cards.
        pub disable_graph_fusion: bool,
        /// `ep.dml.disable_memory_arena=1`: lower peak memory on the retry.
        pub disable_directml_memory_arena: bool,
        /// Disable the CPU EP arena for fallback nodes on the retry.
        pub disable_cpu_memory_arena: bool,
        /// `session.disable_prepacking=1`: skip prepacked weight copies on the retry.
        pub disable_prepacking: bool,
    }

    pub fn session_plan(backend: GameBackend) -> SessionPlan {
        session_plan_with_profile(backend, MemoryProfile::Standard)
    }

    pub fn session_plan_with_profile(backend: GameBackend, profile: MemoryProfile) -> SessionPlan {
        let intra_threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(4));
        match backend {
            GameBackend::DirectMl => {
                let low_memory = profile == MemoryProfile::LowMemory;
                SessionPlan {
                    backend,
                    memory_pattern: false,
                    parallel_execution: false,
                    intra_threads,
                    directml_high_performance_gpu: true,
                    // Always disable DirectML graph fusion first: this is the
                    // known workaround for 0x8007000E in fused encoder graphs.
                    disable_graph_fusion: true,
                    disable_directml_memory_arena: low_memory,
                    disable_cpu_memory_arena: low_memory,
                    disable_prepacking: low_memory,
                }
            }
            GameBackend::Cpu => SessionPlan {
                backend,
                memory_pattern: true,
                parallel_execution: true,
                intra_threads,
                directml_high_performance_gpu: false,
                disable_graph_fusion: false,
                disable_directml_memory_arena: false,
                disable_cpu_memory_arena: false,
                disable_prepacking: false,
            },
        }
    }

    /// Session config entries for DirectML. They must be added before the
    /// DirectML execution provider is registered on the session builder.
    pub fn directml_config_entries(plan: SessionPlan) -> Vec<(&'static str, &'static str)> {
        let mut entries = Vec::new();
        if plan.backend != GameBackend::DirectMl {
            return entries;
        }
        if plan.disable_graph_fusion {
            entries.push(("ep.dml.disable_graph_fusion", "1"));
        }
        if plan.disable_directml_memory_arena {
            entries.push(("ep.dml.disable_memory_arena", "1"));
        }
        entries
    }

    fn load_session(env: &ort::environment::Environment, path: &Path, backend: GameBackend) -> Result<ort::session::Session, String> {
        load_session_with_profile(env, path, backend, MemoryProfile::Standard)
    }

    fn load_session_with_profile(
        env: &ort::environment::Environment,
        path: &Path,
        backend: GameBackend,
        profile: MemoryProfile,
    ) -> Result<ort::session::Session, String> {
        let plan = session_plan_with_profile(backend, profile);
        let mut builder = ort::session::Session::builder(env)
            .map_err(|error| format!("Cannot create ONNX session: {error}"))?
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)
            .map_err(|error| format!("Cannot configure ONNX session: {error}"))?
            .with_memory_pattern(plan.memory_pattern)
            .map_err(|error| format!("Cannot configure ONNX session: {error}"))?
            .with_parallel_execution(plan.parallel_execution)
            .map_err(|error| format!("Cannot configure ONNX session: {error}"))?
            .with_intra_threads(plan.intra_threads)
            .map_err(|error| format!("Cannot configure ONNX session: {error}"))?;
        if plan.disable_prepacking {
            builder = builder
                .with_prepacking(false)
                .map_err(|error| format!("Cannot configure ONNX session: {error}"))?;
        }
        if plan.directml_high_performance_gpu {
            for (key, value) in directml_config_entries(plan) {
                builder = builder
                    .with_config_entry(key, value)
                    .map_err(|error| format!("Cannot configure ONNX session: {error}"))?;
            }
            // DML2 selects the high-performance GPU, so a discrete card such as
            // the Radeon RX 580 is preferred over an integrated adapter.
            let mut providers = vec![ort::ep::DirectML::default()
                .with_performance_preference(ort::ep::directml::PerformancePreference::HighPerformance)
                .with_device_filter(ort::ep::directml::DeviceFilter::Gpu)
                .build()
                // Never let a failed DirectML registration silently fall
                // back to CPU while the UI claims GPU execution.
                .error_on_failure()];
            if plan.disable_cpu_memory_arena {
                // Fallback nodes still run on the CPU; skip its arena on retry.
                providers.push(ort::ep::CPU::default().with_arena_allocator(false).build());
            }
            builder = builder
                .with_execution_providers(providers)
                .map_err(|error| format!("Cannot add the DirectML execution provider: {error}"))?;
        }
        builder
            .commit_from_file(path)
            .map_err(|error| format!("Cannot load GAME model {}: {error}", path.display()))
    }

    impl Backend {
        pub fn load(folder: &Path, config: &GameConfig, backend: GameBackend) -> Result<Self, String> {
            Self::load_with_profile(folder, config, backend, MemoryProfile::Standard)
        }

        pub fn load_with_profile(
            folder: &Path,
            _config: &GameConfig,
            backend: GameBackend,
            profile: MemoryProfile,
        ) -> Result<Self, String> {
            if backend == GameBackend::DirectMl && directml_preflight().is_err() {
                return Err("DirectML is not available on this system".into());
            }
            let env = environment()?;
            let device_label = match backend {
                GameBackend::DirectMl => backend_label(backend, directml_device_name().as_deref()),
                GameBackend::Cpu => backend_label(backend, None),
            };
            Ok(Self {
                encoder: load_session_with_profile(env, &folder.join("encoder.onnx"), backend, profile)?,
                segmenter: load_session_with_profile(env, &folder.join("segmenter.onnx"), backend, profile)?,
                estimator: load_session_with_profile(env, &folder.join("estimator.onnx"), backend, profile)?,
                bd2dur: load_session_with_profile(env, &folder.join("bd2dur.onnx"), backend, profile)?,
                backend,
                device_label,
            })
        }

        pub fn name(&self) -> &'static str {
            backend_name(self.backend)
        }

        pub fn device_label(&self) -> &str {
            &self.device_label
        }

        fn has_input(session: &ort::session::Session, name: &str) -> bool {
            session.inputs().iter().any(|input| input.name() == name)
        }

        pub fn run(
            &mut self,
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

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn finds_the_runtime_library_next_to_the_executable() {
            let dir = tempfile::tempdir().unwrap();
            let expected = dir.path().join(library_file_names()[0]);
            std::fs::write(&expected, b"fake onnxruntime").unwrap();
            let found = runtime_library_path_from(dir.path(), None).unwrap();
            assert_eq!(found, expected);
        }

        #[test]
        fn environment_override_wins_and_must_exist() {
            let dir = tempfile::tempdir().unwrap();
            let beside = dir.path().join(library_file_names()[0]);
            let override_path = dir.path().join("custom-ort-library");
            std::fs::write(&beside, b"beside").unwrap();
            std::fs::write(&override_path, b"override").unwrap();
            assert_eq!(
                runtime_library_path_from(dir.path(), override_path.to_str()).unwrap(),
                override_path
            );
            let missing = dir.path().join("missing-library");
            let error = runtime_library_path_from(dir.path(), missing.to_str()).unwrap_err();
            assert!(error.contains("ORT_DYLIB_PATH"), "{error}");
            assert!(error.contains("does not exist"), "{error}");
        }

        #[test]
        fn missing_runtime_library_reports_a_clear_error_without_loading_it() {
            let dir = tempfile::tempdir().unwrap();
            let error = runtime_library_path_from(dir.path(), None).unwrap_err();
            assert!(error.contains(&format!("ONNX Runtime {ONNX_RUNTIME_VERSION}")), "{error}");
            assert!(error.contains(library_file_names()[0]), "{error}");
            assert!(error.contains("ORT_DYLIB_PATH"), "{error}");
            assert!(error.contains(&dir.path().display().to_string()), "{error}");
        }

        #[test]
        fn directml_session_plan_disables_memory_pattern_and_parallel_execution() {
            let gpu = session_plan(GameBackend::DirectMl);
            assert_eq!(gpu.backend, GameBackend::DirectMl);
            assert!(!gpu.memory_pattern, "DirectML requires memory pattern disabled");
            assert!(!gpu.parallel_execution, "DirectML requires sequential execution");
            assert!(gpu.directml_high_performance_gpu);
            assert!(gpu.disable_graph_fusion, "DirectML graph fusion must be disabled first");
            assert!(!gpu.disable_directml_memory_arena, "standard GPU session keeps the DirectML arena");
            assert!(!gpu.disable_cpu_memory_arena);
            assert!(!gpu.disable_prepacking);
            assert_eq!(backend_name(GameBackend::DirectMl), "onnxruntime-directml");
            assert_eq!(
                directml_config_entries(gpu),
                vec![("ep.dml.disable_graph_fusion", "1")]
            );

            let cpu = session_plan(GameBackend::Cpu);
            assert_eq!(cpu.backend, GameBackend::Cpu);
            assert!(cpu.memory_pattern);
            assert!(cpu.parallel_execution);
            assert!(!cpu.directml_high_performance_gpu);
            assert!(!cpu.disable_graph_fusion);
            assert!(!cpu.disable_directml_memory_arena);
            assert!(!cpu.disable_cpu_memory_arena);
            assert!(!cpu.disable_prepacking);
            assert!(directml_config_entries(cpu).is_empty());
            assert_eq!(backend_name(GameBackend::Cpu), "onnxruntime-cpu");
            assert!(cpu.intra_threads >= 1);
        }

        #[test]
        fn low_memory_directml_plan_turns_off_arenas_and_prepacking() {
            let low = session_plan_with_profile(GameBackend::DirectMl, MemoryProfile::LowMemory);
            assert_eq!(low.backend, GameBackend::DirectMl);
            assert!(!low.memory_pattern);
            assert!(!low.parallel_execution);
            assert!(low.directml_high_performance_gpu);
            assert!(low.disable_graph_fusion);
            assert!(low.disable_directml_memory_arena);
            assert!(low.disable_cpu_memory_arena);
            assert!(low.disable_prepacking);
            assert_eq!(
                directml_config_entries(low),
                vec![
                    ("ep.dml.disable_graph_fusion", "1"),
                    ("ep.dml.disable_memory_arena", "1"),
                ]
            );
            // The CPU path is not changed by the low-memory GPU retry profile.
            assert_eq!(
                session_plan_with_profile(GameBackend::Cpu, MemoryProfile::LowMemory),
                session_plan(GameBackend::Cpu)
            );
        }

        #[cfg(not(target_os = "windows"))]
        #[test]
        fn directml_preflight_is_windows_only_and_does_not_load_ort() {
            let error = directml_preflight().unwrap_err();
            assert!(error.contains("Windows"), "{error}");
            assert!(!directml_available());
        }

        // Fixed tiny Add model: y = x + w, shape [2, 3]. 115 bytes, no GAME model needed.
        const TINY_ADD_ONNX: &[u8] = &[
            8, 9, 58, 105, 10, 14, 10, 1, 120, 10, 1, 119, 18, 1, 121, 34, 3, 65, 100, 100, 18, 8,
            116, 105, 110, 121, 95, 97, 100, 100, 42, 35, 8, 2, 8, 3, 16, 1, 34, 24, 0, 0, 128, 63,
            0, 0, 0, 64, 0, 0, 64, 64, 0, 0, 128, 64, 0, 0, 160, 64, 0, 0, 192, 64, 66, 1, 119, 90,
            19, 10, 1, 120, 18, 14, 10, 12, 8, 1, 18, 8, 10, 2, 8, 2, 10, 2, 8, 3, 98, 19, 10, 1,
            121, 18, 14, 10, 12, 8, 1, 18, 8, 10, 2, 8, 2, 10, 2, 8, 3, 66, 4, 10, 0, 16, 13,
        ];

        fn run_tiny_add(session: &mut ort::session::Session) -> Vec<f32> {
            use ort::value::Tensor;
            let x = Tensor::from_array(([2usize, 3usize], vec![1.0_f32, 2.0, 3.0, 4.0, 5.0, 6.0].into_boxed_slice()))
                .unwrap();
            let w = Tensor::from_array(([2usize, 3usize], vec![10.0_f32, 20.0, 30.0, 40.0, 50.0, 60.0].into_boxed_slice()))
                .unwrap();
            let outputs = session.run(ort::inputs!["x" => x, "w" => w]).unwrap();
            let (_, output) = outputs["y"].try_extract_tensor::<f32>().unwrap();
            output.to_vec()
        }

        /// Fixed-input parity check for CPU and DirectML GPU execution. Runs when
        /// a DirectML runtime and DX12 adapter are present; otherwise it reports
        /// a skip (Linux, CI runners without a GPU).
        #[test]
        fn directml_gpu_matches_cpu_on_fixed_tiny_model() {
            if directml_preflight().is_err() {
                eprintln!("skipping DirectML parity test: DirectML GPU is not available here");
                return;
            }
            let dir = tempfile::tempdir().unwrap();
            let model = dir.path().join("tiny_add.onnx");
            std::fs::write(&model, TINY_ADD_ONNX).unwrap();
            let env = environment().unwrap();
            let mut cpu = load_session(env, &model, GameBackend::Cpu).expect("CPU session");
            let mut gpu = load_session(env, &model, GameBackend::DirectMl).expect("DirectML session");
            let cpu_out = run_tiny_add(&mut cpu);
            let gpu_out = run_tiny_add(&mut gpu);
            let expected = [11.0_f32, 22.0, 33.0, 44.0, 55.0, 66.0];
            assert_eq!(cpu_out.len(), expected.len());
            assert_eq!(gpu_out.len(), expected.len());
            for (index, expected) in expected.iter().enumerate() {
                assert!((cpu_out[index] - expected).abs() < 1e-4, "CPU output {index}: {}", cpu_out[index]);
                assert!((gpu_out[index] - expected).abs() < 1e-4, "GPU output {index}: {}", gpu_out[index]);
                assert!(
                    (cpu_out[index] - gpu_out[index]).abs() < 1e-3,
                    "CPU and DirectML differ at {index}: {} vs {}",
                    cpu_out[index],
                    gpu_out[index]
                );
            }
        }
    }
