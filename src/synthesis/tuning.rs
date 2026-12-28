//! Engine tuning: power management, render mode, GPU tile profile, and the
//! Neural Engine Tuner benchmark that measures real synthesis stages.

use crate::synthesis::{
    disk_cache,
    gpu,
    inference::{
        affine::Affine,
        convolution::{Convolution, ConvolutionConfig},
        matrix::DenseMatrix,
        ops::{
            attention_relative::{AttentionOptions, RelativeAttention},
            normalization::LayerNorm,
            parameterized::LeakyRelu,
        },
        recurrent::{Gru, GruState},
    },
};
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Instant,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerMode {
    MaxPerformance,
    #[default]
    Balanced,
    PowerSave,
}

impl PowerMode {
    pub const ALL: [Self; 3] = [Self::MaxPerformance, Self::Balanced, Self::PowerSave];
    pub fn label(self) -> &'static str {
        match self {
            Self::MaxPerformance => "Max Performance",
            Self::Balanced => "Balanced",
            Self::PowerSave => "Power Save",
        }
    }
    fn code(self) -> u8 {
        match self {
            Self::MaxPerformance => 0,
            Self::Balanced => 1,
            Self::PowerSave => 2,
        }
    }
    fn from_code(code: u8) -> Self {
        match code {
            0 => Self::MaxPerformance,
            2 => Self::PowerSave,
            _ => Self::Balanced,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderMode {
    #[default]
    PreferSpeed,
    PreferQuality,
}

impl RenderMode {
    pub const ALL: [Self; 2] = [Self::PreferSpeed, Self::PreferQuality];
    pub fn label(self) -> &'static str {
        match self {
            Self::PreferSpeed => "Prefer Speed",
            Self::PreferQuality => "Prefer Quality",
        }
    }
    fn code(self) -> u8 {
        match self {
            Self::PreferSpeed => 0,
            Self::PreferQuality => 1,
        }
    }
    fn from_code(code: u8) -> Self {
        if code == 1 { Self::PreferQuality } else { Self::PreferSpeed }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuTileProfile {
    #[default]
    Tiled32,
    Basic16,
}

impl GpuTileProfile {
    pub const ALL: [Self; 2] = [Self::Tiled32, Self::Basic16];
    pub fn label(self) -> &'static str {
        match self {
            Self::Tiled32 => "32x32 tile (8x8 group, 4x4 per thread)",
            Self::Basic16 => "16x16 tile (16x16 group)",
        }
    }
    fn tiled(self) -> bool {
        self == Self::Tiled32
    }
}

static POWER_MODE: AtomicU8 = AtomicU8::new(1);
static RENDER_MODE: AtomicU8 = AtomicU8::new(0);

/// Applies global engine tuning choices. Called from Preferences::apply.
pub fn configure(power: PowerMode, render: RenderMode, tile: GpuTileProfile) {
    POWER_MODE.store(power.code(), Ordering::Release);
    RENDER_MODE.store(render.code(), Ordering::Release);
    gpu::set_tile_profile(tile.tiled());
}

pub fn power_mode() -> PowerMode {
    PowerMode::from_code(POWER_MODE.load(Ordering::Acquire))
}

pub fn render_mode() -> RenderMode {
    RenderMode::from_code(RENDER_MODE.load(Ordering::Acquire))
}

/// Layer offload thresholds use this multiplier. Prefer Speed keeps small
/// layers on the CPU to avoid GPU round-trip stalls; Prefer Quality offloads
/// more layers to the GPU.
pub fn threshold_scale() -> u64 {
    match render_mode() {
        RenderMode::PreferSpeed => 2,
        RenderMode::PreferQuality => 1,
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct HardwareInfo {
    pub os: String,
    pub cpu: String,
    pub cores: usize,
    pub adapters: Vec<String>,
    pub capabilities: Vec<String>,
    pub engine: String,
}

pub fn hardware_info() -> HardwareInfo {
    let caps = gpu::capabilities();
    HardwareInfo {
        os: crate::platform::os_name(),
        cpu: crate::platform::cpu_name(),
        cores: std::thread::available_parallelism().map_or(1, |n| n.get()),
        adapters: gpu::available_adapters(),
        capabilities: vec![
            format!("Adapter: {}", if caps.adapter.is_empty() { "none" } else { &caps.adapter }),
            format!("Math path: {}", caps.path),
            format!("FP16: {} (fast path: {})", if caps.fp16_supported { "supported" } else { "not supported" }, if caps.fp16_fast { "yes" } else { "no" }),
            format!("Subgroup size: {}", caps.subgroup_size),
            format!("Workgroup limit: {} invocations, max size {} per axis", caps.max_invocations, caps.max_workgroup),
        ],
        engine: gpu::engine_status(),
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct TunerResult {
    pub id: String,
    pub label: String,
    pub backend: String,
    pub threads: usize,
    pub profile: String,
    pub ms_per_audio_second: f64,
    pub realtime_factor: f64,
    pub total_ms: f64,
    pub ok: bool,
    pub note: String,
    #[serde(default)]
    pub stages: Vec<(String, f64)>,
}

#[derive(Clone, Debug)]
pub struct BestConfig {
    pub backend: String,
    pub threads: usize,
    pub profile: GpuTileProfile,
    pub power_mode: PowerMode,
    pub render_mode: RenderMode,
    pub cache: bool,
    pub playback_buffer_blocks: u32,
}

#[derive(Clone, Debug, Default)]
pub struct TunerProgress {
    pub hardware: HardwareInfo,
    pub stage: String,
    pub done: usize,
    pub total: usize,
    pub results: Vec<TunerResult>,
    pub best: Option<BestConfig>,
    pub finished: bool,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct Benchmark {
    pub progress: Arc<Mutex<TunerProgress>>,
    cancel: Arc<AtomicBool>,
}

impl Benchmark {
    pub fn snapshot(&self) -> TunerProgress {
        self.progress.lock().map(|p| p.clone()).unwrap_or_default()
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
}

const FRAME_SECONDS: f64 = 0.005;
const FRAMES: usize = 64;
const HIDDEN: usize = 128;
const INPUT_CHANNELS: usize = 96;
const CONV_CHANNELS: usize = 64;
const ATTENTION_HEADS: usize = 4;
const ATTENTION_CHANNELS: usize = 64;

fn pseudo(seed: usize, len: usize, scale: f32) -> Arc<[f32]> {
    (0..len)
        .map(|index| {
            let value = ((index * 37 + seed * 101) % 211) as f32 / 211.0 - 0.5;
            value * scale
        })
        .collect::<Vec<_>>()
        .into()
}

struct Workload {
    affine_in: Affine,
    affine_mid: Affine,
    norm: LayerNorm,
    leaky: LeakyRelu,
    gru: Gru,
    gru_state: GruState,
    conv: Convolution,
    attention: RelativeAttention,
    input: Vec<f32>,
    hidden: Vec<f32>,
    conv_input: Vec<f32>,
    query: Vec<f32>,
    key: Vec<f32>,
    value: Vec<f32>,
    gru_output: Vec<f32>,
    layer_output: Vec<f32>,
}

impl Workload {
    fn new() -> Result<Self, String> {
        let map = |error: String| error;
        let m = |seed: usize, rows: usize, cols: usize, scale: f32| -> Result<DenseMatrix, String> {
            DenseMatrix::from_float(rows, cols, pseudo(seed, rows * cols, scale)).map_err(|e| e.to_string())
        };
        let affine_in = Affine::new(m(1, HIDDEN, INPUT_CHANNELS, 0.12)?, Some(pseudo(2, HIDDEN, 0.1))).map_err(|e| e.to_string())?;
        let affine_mid = Affine::new(m(3, HIDDEN, HIDDEN, 0.08)?, Some(pseudo(4, HIDDEN, 0.1))).map_err(|e| e.to_string())?;
        let norm = LayerNorm::new(HIDDEN, 1e-5, Some(pseudo(5, HIDDEN, 1.0)), Some(pseudo(6, HIDDEN, 0.05))).map_err(|e| e.to_string())?;
        let leaky = LeakyRelu::new(0.1).map_err(|e| e.to_string())?;
        let gate = |seed: usize, rows: usize, cols: usize, bias: usize| -> Result<Affine, String> {
            Affine::new(m(seed, rows, cols, 0.07)?, Some(pseudo(bias, rows, 0.05))).map_err(|e| e.to_string())
        };
        let layers = [
            gate(10, HIDDEN, INPUT_CHANNELS, 11)?,
            gate(12, HIDDEN, INPUT_CHANNELS, 13)?,
            gate(14, HIDDEN, INPUT_CHANNELS, 15)?,
            gate(16, HIDDEN, HIDDEN, 17)?,
            gate(18, HIDDEN, HIDDEN, 19)?,
            gate(20, HIDDEN, HIDDEN, 21)?,
        ];
        let gru = Gru::new(layers).map_err(|e| e.to_string())?;
        let gru_state = gru.new_state();
        let taps = (0..3)
            .map(|tap| m(30 + tap, CONV_CHANNELS, CONV_CHANNELS, 0.06))
            .collect::<Result<Vec<_>, String>>()?;
        let conv = Convolution::new(
            ConvolutionConfig { kernel: 3, stride: 1, padding: 1, dilation: 1 },
            taps,
            Some(pseudo(40, CONV_CHANNELS, 0.05)),
        )
        .map_err(|e| e.to_string())?;
        let attention = RelativeAttention::new(None, None).map_err(|e| e.to_string())?;
        let input = pseudo(50, FRAMES * INPUT_CHANNELS, 1.0).to_vec();
        let hidden = pseudo(51, FRAMES * HIDDEN, 0.5).to_vec();
        let conv_input = pseudo(52, FRAMES * CONV_CHANNELS, 0.5).to_vec();
        let query = pseudo(53, FRAMES * ATTENTION_HEADS * ATTENTION_CHANNELS, 0.4).to_vec();
        let key = pseudo(54, FRAMES * ATTENTION_HEADS * ATTENTION_CHANNELS, 0.4).to_vec();
        let value = pseudo(55, FRAMES * ATTENTION_HEADS * ATTENTION_CHANNELS, 0.4).to_vec();
        let gru_output = vec![0.0; FRAMES * HIDDEN];
        let layer_output = vec![0.0; FRAMES * HIDDEN];
        let _ = map;
        Ok(Self {
            affine_in, affine_mid, norm, leaky, gru, gru_state, conv, attention,
            input, hidden, conv_input, query, key, value, gru_output, layer_output,
        })
    }

    fn run(&mut self) -> Result<(), String> {
        self.affine_in.execute_batch(&self.input, &mut self.hidden, FRAMES).map_err(|e| e.to_string())?;
        self.affine_mid.execute_batch(&self.hidden.clone(), &mut self.layer_output, FRAMES).map_err(|e| e.to_string())?;
        self.norm.execute_batch(&self.layer_output.clone(), &mut self.hidden, FRAMES).map_err(|e| e.to_string())?;
        self.leaky.execute(&self.hidden, &mut self.layer_output).map_err(|e| e.to_string())?;
        self.gru.execute_sequence(&self.input, &mut self.gru_output, FRAMES, &mut self.gru_state).map_err(|e| e.to_string())?;
        let conv = self.conv.execute(&self.conv_input).map_err(|e| e.to_string())?;
        let attn = self.attention
            .execute(&self.query, &self.key, &self.value, ATTENTION_HEADS, ATTENTION_CHANNELS, ATTENTION_CHANNELS, AttentionOptions::default())
            .map_err(|e| e.to_string())?;
        std::hint::black_box((conv.len(), attn.len()));
        Ok(())
    }

    fn run_duration(&mut self) -> Result<(), String> {
        self.affine_in.execute_batch(&self.input, &mut self.hidden, FRAMES).map_err(|e| e.to_string())
    }

    fn run_acoustic(&mut self) -> Result<(), String> {
        self.affine_mid.execute_batch(&self.hidden.clone(), &mut self.layer_output, FRAMES).map_err(|e| e.to_string())?;
        self.norm.execute_batch(&self.layer_output.clone(), &mut self.hidden, FRAMES).map_err(|e| e.to_string())?;
        self.leaky.execute(&self.hidden, &mut self.layer_output).map_err(|e| e.to_string())?;
        self.gru.execute_sequence(&self.input, &mut self.gru_output, FRAMES, &mut self.gru_state).map_err(|e| e.to_string())
    }

    fn run_f0(&mut self) -> Result<(), String> {
        let attn = self.attention
            .execute(&self.query, &self.key, &self.value, ATTENTION_HEADS, ATTENTION_CHANNELS, ATTENTION_CHANNELS, AttentionOptions::default())
            .map_err(|e| e.to_string())?;
        std::hint::black_box(attn.len());
        Ok(())
    }

    fn run_vocoder(&mut self) -> Result<(), String> {
        let conv = self.conv.execute(&self.conv_input).map_err(|e| e.to_string())?;
        std::hint::black_box(conv.len());
        Ok(())
    }

    /// Times each real synthesis stage separately (duration, acoustic, f0, vocoder).
    /// Each stage gets a warm-up run and the median of `runs` timed runs.
    fn measure_stages(&mut self, runs: usize) -> Result<Vec<(String, f64)>, String> {
        let runs = runs.max(1);
        let mut stages = Vec::with_capacity(4);
        for (name, run) in [
            ("duration", 0u8),
            ("acoustic", 1u8),
            ("f0", 2u8),
            ("vocoder", 3u8),
        ] {
            let execute = |workload: &mut Self| -> Result<(), String> {
                match run {
                    0 => workload.run_duration(),
                    1 => workload.run_acoustic(),
                    2 => workload.run_f0(),
                    _ => workload.run_vocoder(),
                }
            };
            execute(self)?;
            let mut samples = Vec::with_capacity(runs);
            for _ in 0..runs {
                let started = Instant::now();
                execute(self)?;
                samples.push(started.elapsed().as_secs_f64() * 1000.0 / audio_seconds());
            }
            stages.push((name.to_string(), median(&mut samples)));
        }
        Ok(stages)
    }
}

fn audio_seconds() -> f64 {
    FRAMES as f64 * FRAME_SECONDS
}

/// Middle value of the samples (mean of the two middle values for an even count).
fn median(samples: &mut [f64]) -> f64 {
    samples.sort_by(f64::total_cmp);
    let mid = samples.len() / 2;
    if samples.len() % 2 == 0 {
        (samples[mid - 1] + samples[mid]) / 2.0
    } else {
        samples[mid]
    }
}

fn run_config(mut workload: Workload, runs: usize) -> Result<(f64, f64, Vec<(String, f64)>), String> {
    let runs = runs.max(1);
    // Warm-up passes prime weight caches, pipelines and CPU clocks before timing.
    for _ in 0..2 {
        workload.run()?;
    }
    let mut samples = Vec::with_capacity(runs);
    for _ in 0..runs {
        let started = Instant::now();
        workload.run()?;
        samples.push(started.elapsed().as_secs_f64() * 1000.0 / audio_seconds());
    }
    let ms_per_audio_second = median(&mut samples);
    let realtime_factor = 1000.0 / ms_per_audio_second.max(0.001);
    let stages = workload.measure_stages(runs)?;
    Ok((ms_per_audio_second, realtime_factor, stages))
}

fn cpu_thread_candidates(cores: usize) -> Vec<usize> {
    // Never benchmark more threads than the CPU actually has.
    let limit = cores.clamp(1, 12);
    let mut candidates: Vec<usize> = [1, 2, 4, 6, 8, 12]
        .into_iter()
        .filter(|&threads| threads <= limit)
        .collect();
    if !candidates.contains(&limit) {
        candidates.push(limit);
    }
    candidates.sort_unstable();
    candidates.dedup();
    candidates
}

/// Starts the benchmark on a background thread. The UI polls `progress`.
pub fn spawn_benchmark(
    previous_device: crate::ui::settings::ComputeDevice,
    previous_threads: usize,
    previous_tile: GpuTileProfile,
    previous_power: PowerMode,
    previous_render: RenderMode,
    previous_buffer_blocks: u32,
) -> Benchmark {
    let progress = Arc::new(Mutex::new(TunerProgress {
        hardware: hardware_info(),
        stage: "Preparing benchmark".into(),
        ..Default::default()
    }));
    let cancel = Arc::new(AtomicBool::new(false));
    let handle = Benchmark { progress: Arc::clone(&progress), cancel: Arc::clone(&cancel) };
    let publish = Arc::clone(&progress);
    let stop = Arc::clone(&cancel);
    let _ = std::thread::Builder::new().name("neural-engine-tuner".into()).spawn(move || {
        let hardware = hardware_info();
        let cores = hardware.cores.max(1);
        let cpu_threads = cpu_thread_candidates(cores);
        let total = cpu_threads.len() + 2;
        if let Ok(mut p) = publish.lock() {
            p.hardware = hardware;
            p.total = total;
            p.done = 0;
        }
        let mut results: Vec<TunerResult> = Vec::new();
        // At least five timed runs per config, median of the runs wins.
        let runs = 5usize;
        let workload = match Workload::new() {
            Ok(w) => w,
            Err(error) => {
                if let Ok(mut p) = publish.lock() {
                    p.error = Some(crate::lformat!("Could not prepare benchmark workload: {}", error));
                    p.finished = true;
                }
                return;
            }
        };
        // CPU thread sweeps.
        for threads in cpu_threads {
            if stop.load(Ordering::Acquire) {
                return;
            }
            if let Ok(mut p) = publish.lock() {
                p.stage = crate::lformat!("CPU · {} threads", threads);
            }
            disk_cache::set_render_threads(threads);
            gpu::set_cpu_only(true);
            let label = crate::lformat!("CPU · {} threads", threads);
            let result = run_config(workload_for(&workload), runs).map(
                |(ms_per_s, realtime, stages)| TunerResult {
                    id: format!("cpu-{threads}"),
                    label: label.clone(),
                    backend: "cpu".into(),
                    threads,
                    profile: "cpu".into(),
                    ms_per_audio_second: ms_per_s,
                    realtime_factor: realtime,
                    total_ms: ms_per_s * audio_seconds(),
                    ok: true,
                    note: String::new(),
                    stages,
                },
            );
            results.push(result.unwrap_or_else(|error| TunerResult {
                id: format!("cpu-{threads}"), label, backend: "cpu".into(), threads, profile: "cpu".into(), ok: false, note: error, ..Default::default()
            }));
            if let Ok(mut p) = publish.lock() {
                p.done = results.len();
                p.results = results.clone();
            }
        }
        let best_cpu = results.iter().filter(|r| r.ok).min_by(|a, b| a.ms_per_audio_second.total_cmp(&b.ms_per_audio_second)).cloned();
        let best_cpu_threads = best_cpu.as_ref().map_or(cores.clamp(1, 12), |r| r.threads);
        disk_cache::set_render_threads(best_cpu_threads);
        // GPU tile/workgroup profiles. Software rasterizers (llvmpipe, WARP,
        // SwiftShader) are never benchmarked or selected.
        let hardware_gpu = gpu::hardware_adapter_available();
        for profile in GpuTileProfile::ALL {
            if stop.load(Ordering::Acquire) {
                return;
            }
            if let Ok(mut p) = publish.lock() {
                p.stage = crate::lformat!("GPU · {}", crate::i18n::t(profile.label()));
            }
            if !hardware_gpu {
                results.push(TunerResult {
                    id: format!("gpu-{}", if profile.tiled() { "tiled32" } else { "basic16" }),
                    label: crate::lformat!("GPU · {}", crate::i18n::t(profile.label())),
                    backend: "gpu".into(),
                    threads: best_cpu_threads,
                    profile: profile.label().into(),
                    ok: false,
                    note: crate::i18n::t("skipped: no hardware GPU adapter (software Vulkan is not benchmarked)").into(),
                    ..Default::default()
                });
                if let Ok(mut p) = publish.lock() {
                    p.done = results.len();
                    p.results = results.clone();
                }
                continue;
            }
            if !profile.tiled() {
                let caps = gpu::capabilities();
                if caps.max_invocations > 0 && caps.max_invocations < 256 {
                    let label = format!("GPU · {}", profile.label());
                    results.push(TunerResult {
                        id: "gpu-basic16".into(), label, backend: "gpu".into(), threads: best_cpu_threads,
                        profile: profile.label().into(), ok: false,
                        note: crate::lformat!("skipped: device allows {} workgroup invocations (needs 256)", caps.max_invocations),
                        ..Default::default()
                    });
                    if let Ok(mut p) = publish.lock() { p.done = results.len(); p.results = results.clone(); }
                    continue;
                }
            }
            gpu::set_cpu_only(false);
            gpu::set_profile_override(Some(profile.tiled()));
            // Warm up so the adapter and pipelines exist before gpu_active is checked.
            let mut probe = workload_for(&workload);
            let _ = probe.run();
            let gpu_used = gpu::gpu_active();
            let label = format!("GPU · {}", profile.label());
            let result = if gpu_used {
                run_config(workload_for(&workload), runs).map(|(ms_per_s, realtime, stages)| TunerResult {
                    id: format!("gpu-{}", if profile.tiled() { "tiled32" } else { "basic16" }),
                    label: label.clone(),
                    backend: "gpu".into(),
                    threads: best_cpu_threads,
                    profile: profile.label().into(),
                    ms_per_audio_second: ms_per_s,
                    realtime_factor: realtime,
                    total_ms: ms_per_s * audio_seconds(),
                    ok: true,
                    note: gpu::engine_status(),
                    stages,
                })
            } else {
                Err(format!("GPU compute was not used ({})", gpu::engine_status()))
            };
            results.push(result.unwrap_or_else(|error| TunerResult {
                id: format!("gpu-{}", if profile.tiled() { "tiled32" } else { "basic16" }),
                label,
                backend: "gpu".into(),
                threads: best_cpu_threads,
                profile: profile.label().into(),
                ok: false,
                note: error,
                ..Default::default()
            }));
            if let Ok(mut p) = publish.lock() {
                p.done = results.len();
                p.results = results.clone();
            }
        }
        gpu::set_profile_override(None);
        // Restore the caller's settings until the UI applies the result.
        disk_cache::set_render_threads(previous_threads);
        gpu::configure(previous_device.clone());
        tuning_configure_restore(previous_tile, previous_power, previous_render);
        let best = results
            .iter()
            .filter(|r| r.ok)
            .min_by(|a, b| {
                a.ms_per_audio_second
                    .total_cmp(&b.ms_per_audio_second)
                    .then_with(|| (b.backend == "gpu").cmp(&(a.backend == "gpu")))
            })
            .cloned();
        let best_config = best.as_ref().map(|r| {
            let profile = if r.backend == "gpu" {
                if r.id.ends_with("tiled32") { GpuTileProfile::Tiled32 } else { GpuTileProfile::Basic16 }
            } else {
                GpuTileProfile::Tiled32
            };
            BestConfig {
                backend: r.backend.clone(),
                threads: r.threads,
                profile,
                power_mode: PowerMode::MaxPerformance,
                render_mode: RenderMode::PreferSpeed,
                cache: true,
                playback_buffer_blocks: previous_buffer_blocks.clamp(2, 8),
            }
        });
        if let Ok(mut p) = publish.lock() {
            p.stage = "Finished".into();
            p.done = p.total;
            p.results = results;
            p.best = best_config;
            p.finished = true;
        }
    });
    handle
}

fn tuning_configure_restore(tile: GpuTileProfile, power: PowerMode, render: RenderMode) {
    configure(power, render, tile);
}

/// Builds a fresh runtime state (GRU hidden state) over the shared matrices.
fn workload_for(template: &Workload) -> Workload {
    Workload {
        affine_in: template.affine_in.clone(),
        affine_mid: template.affine_mid.clone(),
        norm: template.norm.clone(),
        leaky: template.leaky.clone(),
        gru: template.gru.clone(),
        gru_state: template.gru.new_state(),
        conv: template.conv.clone(),
        attention: template.attention.clone(),
        input: template.input.clone(),
        hidden: template.hidden.clone(),
        conv_input: template.conv_input.clone(),
        query: template.query.clone(),
        key: template.key.clone(),
        value: template.value.clone(),
        gru_output: vec![0.0; FRAMES * HIDDEN],
        layer_output: vec![0.0; FRAMES * HIDDEN],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workload_runs_on_cpu() {
        disk_cache::set_render_threads(1);
        gpu::set_cpu_only(true);
        let mut workload = Workload::new().unwrap();
        workload.run().unwrap();
        let (ms_per_s, realtime, stages) = run_config(workload, 1).unwrap();
        assert_eq!(stages.len(), 4);
        assert!(ms_per_s > 0.0);
        assert!(realtime > 0.0);
        gpu::set_cpu_only(false);
        disk_cache::set_render_threads(0);
    }

    #[test]
    fn candidates_never_exceed_cpu_threads() {
        let list = cpu_thread_candidates(4);
        assert!(list.contains(&1));
        assert!(list.contains(&4));
        assert!(list.iter().all(|&t| (1..=4).contains(&t)));
        assert_eq!(cpu_thread_candidates(1), vec![1]);
        assert!(cpu_thread_candidates(16).iter().all(|&t| t <= 12));
    }

    #[test]
    fn median_ignores_a_single_outlier() {
        let mut samples = [19.0, 5.0, 4.0, 32.0, 6.0];
        assert_eq!(median(&mut samples), 6.0);
        let mut even = [1.0, 3.0, 2.0, 4.0];
        assert_eq!(median(&mut even), 2.5);
    }
}
