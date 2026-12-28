//! GAME (openvpi/GAME, MIT) audio-to-note engine.
//!
//! Pure configuration, model-install, note-building and comparison logic is
//! always compiled and covered by unit tests. The ONNX Runtime inference path
//! sits behind the `game-onnx` cargo feature so builds without it still work.

use super::note_extract::{
    ExtractedNote, ExtractedScore, ExtractLanguage, ExtractUpdate,
    estimate_remaining,
};
use crate::synthesis::audio::{ChannelLayout, RenderedAudio};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

#[path = "game_install.rs"]
mod game_install;
pub use game_install::{DownloadJob, DownloadStage, start_download};
use game_install::*;

pub const GAME_RELEASE: &str = "v1.0.3";
pub const GAME_SAMPLE_RATE: u32 = 44_100;
pub const DEFAULT_TIMESTEP: f32 = 0.01;
pub const DEFAULT_BOUNDARY_THRESHOLD: f32 = 0.2;
pub const DEFAULT_BOUNDARY_RADIUS: i64 = 2;
pub const DEFAULT_PRESENCE_THRESHOLD: f32 = 0.2;
pub const DEFAULT_SAMPLING_STEPS: usize = 8;
pub const REQUIRED_FILES: [&str; 5] = [
    "config.json",
    "encoder.onnx",
    "segmenter.onnx",
    "estimator.onnx",
    "bd2dur.onnx",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractEngine {
    #[default]
    SynthV,
    Game,
}

impl ExtractEngine {
    pub const ALL: [Self; 2] = [Self::SynthV, Self::Game];

    pub fn label(self) -> &'static str {
        match self {
            Self::SynthV => "SynthV audio2score",
            Self::Game => "GAME",
        }
    }
}

/// Compute unit for the GAME ONNX Runtime engine. GPU uses DirectML on
/// Windows; CPU uses the ONNX Runtime CPU execution provider.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameDevice {
    #[default]
    Gpu,
    Cpu,
}

impl GameDevice {
    pub const ALL: [Self; 2] = [Self::Gpu, Self::Cpu];

    pub fn label(self) -> &'static str {
        match self {
            Self::Gpu => "GPU (DirectML)",
            Self::Cpu => "CPU",
        }
    }
}

/// Actual execution provider selected for a GAME run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameBackend {
    DirectMl,
    Cpu,
}

impl GameBackend {
    pub fn label(self) -> &'static str {
        match self {
            Self::DirectMl => "GPU · DirectML",
            Self::Cpu => "CPU",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameModelVariant {
    Small,
    #[default]
    Medium,
    Large,
}

impl GameModelVariant {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn key(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small (quick test, 44 MB)",
            Self::Medium => "Medium (balanced, 180 MB)",
            Self::Large => "Large (best quality, 345 MB)",
        }
    }

    pub fn asset(self) -> GameAsset {
        match self {
            Self::Small => GameAsset {
                file_name: "GAME-1.0.3-small-onnx.zip",
                url: "https://github.com/openvpi/GAME/releases/download/v1.0.3/GAME-1.0.3-small-onnx.zip",
                sha256: "00ba0c64115b6b874d9ea4afd3e6cf822abda2a04e52569233b0a044fd40e4e8",
                size: 45_676_364,
            },
            Self::Medium => GameAsset {
                file_name: "GAME-1.0.3-medium-onnx.zip",
                url: "https://github.com/openvpi/GAME/releases/download/v1.0.3/GAME-1.0.3-medium-onnx.zip",
                sha256: "5b7a21e64c6310efac399f5d12838fffa70565be162436b5a4a65f290721e7d8",
                size: 179_775_226,
            },
            Self::Large => GameAsset {
                file_name: "GAME-1.0.3-large-onnx.zip",
                url: "https://github.com/openvpi/GAME/releases/download/v1.0.3/GAME-1.0.3-large-onnx.zip",
                sha256: "8a5480539fe7d995800dc0efe149b83a1cd4f4e4a36aa2a1f7665f1765dcac08",
                size: 361_619_205,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameAsset {
    pub file_name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// Shared `Library/models/GAME/<variant>` folder inside VokalEdit's models root.
pub fn model_dir(variant: GameModelVariant) -> Result<PathBuf, String> {
    Ok(crate::synthesis::install::folders::models_root()?
        .join("GAME")
        .join(variant.key()))
}

pub fn model_installed(variant: GameModelVariant) -> bool {
    model_dir(variant).is_ok_and(|folder| REQUIRED_FILES.iter().all(|file| folder.join(file).is_file()))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameConfig {
    #[serde(default = "default_samplerate")]
    pub samplerate: u32,
    #[serde(default = "default_timestep")]
    pub timestep: f32,
    /// Language name to id map; id 0 is universal/unknown.
    #[serde(default)]
    pub languages: Option<BTreeMap<String, i64>>,
    #[serde(default = "default_loop", rename = "loop")]
    pub loop_sampling: bool,
    #[serde(default)]
    pub embedding_dim: usize,
}

fn default_samplerate() -> u32 { GAME_SAMPLE_RATE }
fn default_timestep() -> f32 { DEFAULT_TIMESTEP }
fn default_loop() -> bool { true }

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            samplerate: GAME_SAMPLE_RATE,
            timestep: DEFAULT_TIMESTEP,
            languages: None,
            loop_sampling: true,
            embedding_dim: 0,
        }
    }
}

impl GameConfig {
    pub fn parse(json: &str) -> Result<Self, String> {
        let config: Self = serde_json::from_str(json)
            .map_err(|error| format!("Invalid GAME config.json: {error}"))?;
        if config.samplerate == 0 || !config.timestep.is_finite() || config.timestep <= 0.0 {
            return Err("Invalid GAME config.json: samplerate or timestep is not valid".into());
        }
        Ok(config)
    }

    pub fn load(folder: &Path) -> Result<Self, String> {
        let path = folder.join("config.json");
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("Cannot read GAME config {}: {error}", path.display()))?;
        Self::parse(&text)
    }

    /// Boundary frame count to seconds. The explicit `timestep` is used so the
    /// conversion stays identical to `bd2dur.onnx` (`frames * timestep`).
    pub fn frames_to_seconds(&self, frames: usize) -> f64 {
        frames as f64 * f64::from(self.timestep)
    }

    pub fn seconds_to_frames(&self, seconds: f32) -> usize {
        (seconds / self.timestep).round().max(0.0) as usize
    }

    /// Language id for the project language; 0 (universal) when the model has
    /// no map or does not list the language.
    pub fn language_id(&self, language: ExtractLanguage) -> i64 {
        let Some(map) = &self.languages else {
            return 0;
        };
        let candidates: &[&str] = match language {
            ExtractLanguage::Auto => return 0,
            ExtractLanguage::Japanese => &["ja", "jp", "japanese"],
            ExtractLanguage::Mandarin => &["zh", "zh-cn", "cmn", "mandarin"],
            ExtractLanguage::English => &["en", "english"],
            ExtractLanguage::Cantonese => &["yue", "zh-yue", "cantonese"],
            ExtractLanguage::Spanish => &["es", "spanish"],
        };
        for (key, id) in map {
            if candidates.iter().any(|candidate| key.eq_ignore_ascii_case(candidate)) {
                return *id;
            }
        }
        0
    }
}

#[derive(Clone, Debug)]
pub struct GameOptions {
    pub model: GameModelVariant,
    pub language: ExtractLanguage,
    pub presence_threshold: f32,
    pub boundary_threshold: f32,
    pub boundary_radius: i64,
    pub sampling_steps: usize,
    pub transfer_pitch: bool,
    pub pitch_correction: bool,
    /// Requested compute unit. Unavailable requests fall back automatically.
    pub device: GameDevice,
}

impl Default for GameOptions {
    fn default() -> Self {
        Self {
            model: GameModelVariant::Medium,
            language: ExtractLanguage::Auto,
            presence_threshold: DEFAULT_PRESENCE_THRESHOLD,
            boundary_threshold: DEFAULT_BOUNDARY_THRESHOLD,
            boundary_radius: DEFAULT_BOUNDARY_RADIUS,
            sampling_steps: DEFAULT_SAMPLING_STEPS,
            transfer_pitch: false,
            pitch_correction: true,
            device: GameDevice::Gpu,
        }
    }
}

/// Rounds a continuous GAME pitch (MIDI semitones) to the nearest note and its
/// detune in cents. Ties round up like Rust's `f32::round`.
pub fn rounded_pitch(score: f32) -> (i32, i32) {
    if !score.is_finite() {
        return (60, 0);
    }
    let score = score.clamp(0.0, 127.0);
    let midi = score.round() as i32;
    let cents = ((score - midi as f32) * 100.0).round() as i32;
    (midi, cents.clamp(-100, 100))
}

/// Converts GAME output arrays (durations in seconds, presence flags, pitch in
/// MIDI semitones, maskN) into the shared [`ExtractedScore`] shape.
///
/// Notes are laid out back to back from 0 s. Unvoiced segments advance the
/// clock but produce no note, matching GAME's duration-based note sequence.
pub fn build_score(
    durations: &[f32],
    presence: &[bool],
    scores: &[f32],
    mask_n: &[bool],
    presence_threshold: f32,
    transfer_pitch: bool,
    language: ExtractLanguage,
) -> Result<ExtractedScore, String> {
    let count = durations.len().min(presence.len()).min(scores.len()).min(mask_n.len());
    let mut notes = Vec::new();
    let mut curve = Vec::new();
    let mut cursor = 0.0_f64;
    for index in 0..count {
        if !mask_n[index] {
            break;
        }
        let duration = f64::from(durations[index]);
        if !duration.is_finite() || duration <= 0.0 {
            continue;
        }
        let onset = cursor;
        cursor += duration;
        let score = scores[index];
        let _ = presence_threshold;
        let voiced = presence[index] && score.is_finite() && (0.0..=127.0).contains(&score);
        if !voiced {
            continue;
        }
        let (midi, detune) = rounded_pitch(score);
        notes.push(ExtractedNote {
            onset_seconds: onset,
            duration_seconds: duration,
            midi_pitch: midi,
            detune_cents: detune,
            lyric: String::new(),
            is_slur: false,
        });
        if transfer_pitch {
            let cents = (f64::from(score) - f64::from(midi)) * 100.0;
            let end = (onset + duration - 0.001).max(onset);
            if curve.last().is_none_or(|(last, _)| onset > *last) {
                curve.push((onset, cents));
            }
            if end > onset {
                curve.push((end, cents));
            }
        }
    }
    if notes.is_empty() {
        return Err("No valid notes could be extracted from the audio".into());
    }
    Ok(ExtractedScore {
        notes,
        pitch_curve_cents: curve,
        detected_language: language,
    })
}

#[derive(Clone, Debug)]
pub struct ComparisonReport {
    pub synthv: ExtractedScore,
    pub game: ExtractedScore,
    pub synthv_elapsed_ms: f64,
    pub game_elapsed_ms: f64,
    /// Compute unit label for the SynthV run, for example `CPU`.
    pub synthv_device_label: String,
    /// Compute unit label for the GAME run, for example `Radeon RX 580 · DirectML`.
    pub game_device_label: String,
    pub synthv_note_count: usize,
    pub game_note_count: usize,
    pub synthv_average_seconds: f64,
    pub game_average_seconds: f64,
    pub matched_notes: usize,
    /// Notes whose start has no counterpart within 50 ms (including extra notes).
    pub onset_mismatch_50ms: usize,
    /// Matched notes whose continuous pitch differs by more than 50 cents.
    pub pitch_mismatch_50cents: usize,
}

fn average_seconds(score: &ExtractedScore) -> f64 {
    if score.notes.is_empty() {
        return 0.0;
    }
    score.notes.iter().map(|note| note.duration_seconds).sum::<f64>() / score.notes.len() as f64
}

fn continuous_pitch(note: &ExtractedNote) -> f64 {
    f64::from(note.midi_pitch) + f64::from(note.detune_cents) / 100.0
}

/// Builds a read-only comparison report for the same audio. Notes are paired
/// greedily by nearest start time; an unpaired note within 50 ms still pairs,
/// farther notes count as start mismatches.
pub fn compare_scores(
    synthv: ExtractedScore,
    game: ExtractedScore,
    synthv_elapsed_ms: f64,
    game_elapsed_ms: f64,
) -> ComparisonReport {
    compare_scores_on(synthv, game, synthv_elapsed_ms, game_elapsed_ms, "CPU", "CPU")
}

/// Same comparison with explicit compute unit labels for the timing row.
pub fn compare_scores_on(
    synthv: ExtractedScore,
    game: ExtractedScore,
    synthv_elapsed_ms: f64,
    game_elapsed_ms: f64,
    synthv_device_label: &str,
    game_device_label: &str,
) -> ComparisonReport {
    let mut used = vec![false; game.notes.len()];
    let mut matched = 0usize;
    let mut onset_mismatch = 0usize;
    let mut pitch_mismatch = 0usize;
    for left in &synthv.notes {
        let mut best: Option<(usize, f64)> = None;
        for (index, right) in game.notes.iter().enumerate() {
            if used[index] {
                continue;
            }
            let distance = (right.onset_seconds - left.onset_seconds).abs();
            if best.is_none_or(|(_, current)| distance < current) {
                best = Some((index, distance));
            }
        }
        match best {
            Some((index, distance)) if distance <= 0.05 => {
                used[index] = true;
                matched += 1;
                if (continuous_pitch(left) - continuous_pitch(&game.notes[index])).abs() > 0.5 {
                    pitch_mismatch += 1;
                }
            }
            _ => onset_mismatch += 1,
        }
    }
    onset_mismatch += used.iter().filter(|used| !**used).count();
    let synthv_note_count = synthv.notes.len();
    let game_note_count = game.notes.len();
    ComparisonReport {
        synthv_note_count,
        game_note_count,
        synthv_average_seconds: average_seconds(&synthv),
        game_average_seconds: average_seconds(&game),
        synthv,
        game,
        synthv_elapsed_ms,
        game_elapsed_ms,
        synthv_device_label: synthv_device_label.to_string(),
        game_device_label: game_device_label.to_string(),
        matched_notes: matched,
        onset_mismatch_50ms: onset_mismatch,
        pitch_mismatch_50cents: pitch_mismatch,
    }
}

pub fn is_compiled() -> bool {
    cfg!(feature = "game-onnx")
}

pub fn missing_build_message() -> &'static str {
    "GAME engine is not included in this build (rebuild with --features game-onnx)."
}

/// Message shown when the CPU cannot run GAME in CPU mode. GPU (DirectML)
/// remains the preferred mode on Windows; otherwise note extraction uses SynthV.
pub const CPU_REQUIREMENT_MESSAGE: &str =
    "GAME CPU mode needs a CPU with AVX2, FMA and BMI2, which this CPU does not have. Use GPU (DirectML) on Windows, or note extraction uses the SynthV engine.";

/// Message shown when GPU (DirectML) cannot run and GAME falls back to CPU.
pub const GPU_FALLBACK_TO_CPU_MESSAGE: &str =
    "DirectML GPU is unavailable, so GAME runs on the CPU instead.";

/// Message shown when neither DirectML GPU nor the CPU can run GAME.
pub const DIRECTML_REQUIREMENT_MESSAGE: &str =
    "GAME GPU mode needs Windows with DirectML and a DirectX 12 graphics adapter. This system cannot run GAME on the GPU or CPU, so note extraction uses the SynthV engine.";

/// Short notice shown when a runtime GPU out-of-memory error makes GAME
/// finish the run on the CPU instead.
pub const GPU_OOM_FALLBACK_TO_CPU_MESSAGE: &str =
    "GPU ran out of memory, so GAME switched to the CPU for this run.";

/// Advisory shown in the model selector when the Large model can exceed an
/// 8 GB GPU's usable memory budget.
pub const GPU_LARGE_MODEL_VRAM_WARNING: &str =
    "On 8 GB GPUs the Large model may run out of memory; choose Medium if GPU extraction fails.";

const GPU_OOM_CPU_UNSUPPORTED_SUFFIX: &str =
    "This CPU cannot run GAME in CPU mode; use the SynthV audio2score engine instead.";

/// True when an ONNX Runtime / DirectML error text reports an out-of-memory
/// condition. DirectML surfaces HRESULT 0x8007000E (E_OUTOFMEMORY) and the
/// Windows message "Not enough memory resources are available...".
pub fn is_gpu_memory_error(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("8007000e")
        || lower.contains("e_outofmemory")
        || lower.contains("out of memory")
        || lower.contains("not enough memory resources")
}

fn gpu_oom_base_message(model: GameModelVariant) -> &'static str {
    match model {
        GameModelVariant::Large => {
            "GPU ran out of memory (0x8007000E) · Large model; try the Medium model or Compute = CPU"
        }
        GameModelVariant::Medium => {
            "GPU ran out of memory (0x8007000E) · Medium model; try the Small model or Compute = CPU"
        }
        GameModelVariant::Small => {
            "GPU ran out of memory (0x8007000E) · Small model; close other GPU apps or use Compute = CPU"
        }
    }
}

/// Clear user-facing GPU out-of-memory message with a next step for the model
/// size. When the CPU lacks AVX2/FMA/BMI2, it also points to SynthV.
pub fn gpu_oom_message(model: GameModelVariant, cpu_supported: bool) -> String {
    let base = gpu_oom_base_message(model);
    if cpu_supported {
        base.to_string()
    } else {
        format!("{base} {GPU_OOM_CPU_UNSUPPORTED_SUFFIX}")
    }
}

/// Next step after a DirectML out-of-memory error. Attempt 0 retries once on
/// the GPU with low-memory settings; attempt 1 retries on an AVX2 CPU or fails
/// with a clear message when the CPU cannot run GAME. Callers never loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuOomStep {
    RetryLowMemoryGpu,
    RetryCpu,
    FailNoCpu,
}

pub fn next_gpu_oom_step(attempt: u8, cpu_supported: bool) -> GpuOomStep {
    if attempt == 0 {
        GpuOomStep::RetryLowMemoryGpu
    } else if cpu_supported {
        GpuOomStep::RetryCpu
    } else {
        GpuOomStep::FailNoCpu
    }
}

/// Conservative heuristics for GPU peak memory from the model archive size.
/// DirectML graph fusion can reserve a multiple of the weights as one fused
/// workspace; disabling fusion makes the estimate scale with the weights.
/// These are planning estimates, not measurements from a real GPU.
pub const GPU_8GB_MEMORY_BUDGET_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const DIRECTML_RUNTIME_BASE_BYTES: u64 = 512 * 1024 * 1024;
const FUSED_GRAPH_WORKSPACE_FACTOR: u64 = 24;
const UNFUSED_GRAPH_WORKSPACE_FACTOR: u64 = 4;

pub fn estimated_gpu_peak_bytes(model: GameModelVariant, graph_fusion: bool) -> u64 {
    let factor = if graph_fusion {
        FUSED_GRAPH_WORKSPACE_FACTOR
    } else {
        UNFUSED_GRAPH_WORKSPACE_FACTOR
    };
    DIRECTML_RUNTIME_BASE_BYTES.saturating_add(model.asset().size.saturating_mul(factor))
}

/// Model-selector advice when the fused-graph peak estimate exceeds a typical
/// 8 GB GPU budget. GPU can stay selected; this is only a short warning.
pub fn gpu_memory_warning(model: GameModelVariant) -> Option<&'static str> {
    (estimated_gpu_peak_bytes(model, true) > GPU_8GB_MEMORY_BUDGET_BYTES)
        .then_some(GPU_LARGE_MODEL_VRAM_WARNING)
}

pub fn cpu_requirement_message() -> &'static str {
    CPU_REQUIREMENT_MESSAGE
}

/// Pure CPU feature gate (AVX2 + FMA + BMI2 is the x86-64-v3 set the CPU
/// execution provider is validated against). Kept pure so tests can cover an
/// Ivy Bridge CPU without changing the test machine.
pub fn game_cpu_supported(avx2: bool, fma: bool, bmi2: bool) -> bool {
    avx2 && fma && bmi2
}

/// True when this CPU can run GAME with the CPU execution provider.
pub fn runtime_cpu_supported() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        game_cpu_supported(
            std::arch::is_x86_feature_detected!("avx2"),
            std::arch::is_x86_feature_detected!("fma"),
            std::arch::is_x86_feature_detected!("bmi2"),
        )
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        true
    }
}

/// True on the platform whose release build ships DirectML (Windows only).
pub fn directml_platform_supported() -> bool {
    cfg!(target_os = "windows")
}

/// Fast check used by the UI: DirectML runtime files and a DX12 hardware
/// adapter are present. Does not load ONNX Runtime and is safe at startup.
pub fn directml_available() -> bool {
    #[cfg(all(feature = "game-onnx", target_os = "windows"))]
    {
        onnx_backend::directml_available()
    }
    #[cfg(not(all(feature = "game-onnx", target_os = "windows")))]
    {
        false
    }
}

/// Hardware adapter name used for the DirectML label, for example
/// `AMD Radeon RX 580`. `None` when no DX12 adapter is available.
pub fn directml_device_name() -> Option<String> {
    #[cfg(all(feature = "game-onnx", target_os = "windows"))]
    {
        onnx_backend::directml_device_name()
    }
    #[cfg(not(all(feature = "game-onnx", target_os = "windows")))]
    {
        None
    }
}

/// Full DirectML preflight: runtime files, ONNX Runtime library loading and
/// the DirectML execution provider API. Called only when GAME is started.
pub fn directml_preflight() -> Result<(), String> {
    #[cfg(all(feature = "game-onnx", target_os = "windows"))]
    {
        onnx_backend::directml_preflight()
    }
    #[cfg(not(all(feature = "game-onnx", target_os = "windows")))]
    {
        Err("DirectML GPU execution is available only in the Windows build of VokalEdit.".into())
    }
}

/// Human-readable compute unit label. Example: `Radeon RX 580 · DirectML`.
pub fn backend_label(backend: GameBackend, adapter_name: Option<&str>) -> String {
    match backend {
        GameBackend::DirectMl => match adapter_name.map(str::trim).filter(|name| !name.is_empty()) {
            Some(name) => format!("{name} · DirectML"),
            None => "DirectML GPU".to_string(),
        },
        GameBackend::Cpu => "CPU".to_string(),
    }
}

/// Pure device selection and fallback rule.
///
/// * GPU request + DirectML usable -> DirectML.
/// * GPU request + DirectML unusable + AVX2 CPU -> CPU with a notice.
/// * GPU request + neither usable -> `None` (caller falls back to SynthV).
/// * CPU request + AVX2 CPU -> CPU.
/// * CPU request + no AVX2 -> `None` (caller falls back to SynthV).
pub fn resolve_game_backend(
    requested: GameDevice,
    directml_available: bool,
    cpu_supported: bool,
) -> (Option<GameBackend>, Option<&'static str>) {
    match requested {
        GameDevice::Gpu if directml_available => (Some(GameBackend::DirectMl), None),
        GameDevice::Gpu if cpu_supported => (Some(GameBackend::Cpu), Some(GPU_FALLBACK_TO_CPU_MESSAGE)),
        GameDevice::Gpu => (None, Some(DIRECTML_REQUIREMENT_MESSAGE)),
        GameDevice::Cpu if cpu_supported => (Some(GameBackend::Cpu), None),
        GameDevice::Cpu => (None, Some(CPU_REQUIREMENT_MESSAGE)),
    }
}

/// Result of choosing an engine and execution provider for one run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtractionPlan {
    pub engine: ExtractEngine,
    pub backend: Option<GameBackend>,
    pub notice: Option<&'static str>,
}

/// Resolves the engine and compute unit for a note extraction run. A GAME
/// request that cannot use DirectML falls back to CPU when the CPU supports it;
/// otherwise it falls back to the SynthV engine with a clear notice.
pub fn plan_extraction(
    engine: ExtractEngine,
    device: GameDevice,
    compiled: bool,
    directml_available: bool,
    cpu_supported: bool,
) -> ExtractionPlan {
    if engine != ExtractEngine::Game || !compiled {
        return ExtractionPlan { engine, backend: None, notice: None };
    }
    let (backend, notice) = resolve_game_backend(device, directml_available, cpu_supported);
    ExtractionPlan {
        engine: if backend.is_some() { ExtractEngine::Game } else { ExtractEngine::SynthV },
        backend,
        notice,
    }
}

struct Reporter<'a> {
    cancel: Option<&'a AtomicBool>,
    on_update: Option<&'a (dyn Fn(ExtractUpdate) + Sync)>,
    started: Instant,
    language: ExtractLanguage,
    last_percent: f32,
    notice: Option<&'static str>,
}

impl<'a> Reporter<'a> {
    fn cancelled(&self) -> bool {
        self.cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
    }

    fn report(&mut self, percent: f32, stage: &'static str, notes: Option<Vec<ExtractedNote>>, force: bool) {
        let percent = percent.clamp(0.0, 100.0);
        if !force && percent - self.last_percent < 0.5 {
            return;
        }
        self.last_percent = percent;
        let Some(callback) = self.on_update else {
            return;
        };
        let elapsed = self.started.elapsed().as_secs_f64();
        callback(ExtractUpdate {
            percent,
            stage,
            note_count: notes.as_ref().map_or(0, Vec::len),
            eta_seconds: estimate_remaining(percent, elapsed),
            elapsed_seconds: elapsed,
            detected_language: self.language,
            notes,
            notice: self.notice,
        });
    }
}

fn log(tag: &str, message: &str) {
    crate::logging::log(tag, message);
}

/// Runs the GAME engine on `audio`. Returns the same [`ExtractedScore`] shape as
/// the SynthV engine so the editor does not need engine-specific code.
pub fn extract_notes(
    audio: &RenderedAudio,
    options: &GameOptions,
    cancel: Option<&AtomicBool>,
    on_update: Option<&(dyn Fn(ExtractUpdate) + Sync)>,
) -> Result<ExtractedScore, String> {
    #[cfg(not(feature = "game-onnx"))]
    {
        let _ = (audio, options, cancel, on_update);
        Err(missing_build_message().into())
    }
    #[cfg(feature = "game-onnx")]
    {
        let cpu_supported = runtime_cpu_supported();
        let directml_error = if options.device == GameDevice::Gpu {
            directml_preflight().err()
        } else {
            None
        };
        if let Some(error) = &directml_error {
            log("game-a2s", &format!("DirectML preflight unavailable: {error}"));
        }
        let (backend, notice) = resolve_game_backend(
            options.device,
            options.device == GameDevice::Gpu && directml_error.is_none(),
            cpu_supported,
        );
        let Some(backend) = backend else {
            return Err(notice.unwrap_or(CPU_REQUIREMENT_MESSAGE).into());
        };
        if let Some(notice) = notice {
            log("game-a2s", &format!("device fallback: {notice}"));
        }
        let mut reporter = Reporter {
            cancel,
            on_update,
            started: Instant::now(),
            language: options.language,
            last_percent: -1.0,
            notice: None,
        };
        reporter.report(0.5, "Loading model", None, true);
        let folder = model_dir(options.model)?;
        let config = GameConfig::load(&folder)?;
        if !REQUIRED_FILES.iter().all(|file| folder.join(file).is_file()) {
            return Err(format!(
                "GAME model is not installed in {}. Download the GAME model first.",
                folder.display()
            ));
        }
        let model_start = Instant::now();
        let mut notice = notice;
        let mut backend = match onnx_backend::Backend::load(&folder, &config, backend) {
            Ok(backend) => backend,
            Err(error) if backend == GameBackend::DirectMl => {
                log("game-a2s", &format!("DirectML session failed ({error}); retrying with low-memory DirectML settings"));
                match onnx_backend::Backend::load_with_profile(
                    &folder,
                    &config,
                    GameBackend::DirectMl,
                    onnx_backend::MemoryProfile::LowMemory,
                ) {
                    Ok(backend) => backend,
                    Err(low_error) => {
                        let out_of_memory = is_gpu_memory_error(&error) || is_gpu_memory_error(&low_error);
                        if cpu_supported {
                            let message = if out_of_memory {
                                GPU_OOM_FALLBACK_TO_CPU_MESSAGE
                            } else {
                                GPU_FALLBACK_TO_CPU_MESSAGE
                            };
                            log("game-a2s", &format!("DirectML low-memory session failed ({low_error}); retrying on CPU"));
                            notice = Some(message);
                            onnx_backend::Backend::load(&folder, &config, GameBackend::Cpu)?
                        } else if out_of_memory {
                            return Err(gpu_oom_message(options.model, false));
                        } else {
                            return Err(format!("GAME could not start on the DirectML GPU: {low_error}. Note extraction can use the SynthV engine instead."));
                        }
                    }
                }
            }
            Err(error) => return Err(error),
        };
        if let Some(message) = notice {
            reporter.notice = Some(message);
        }
        let mut backend_device_label = backend.device_label().to_string();
        log("game-a2s", &format!("stage model_load: {:.0} ms | model={} dir={} device={}", model_start.elapsed().as_secs_f64() * 1000.0, options.model.key(), folder.display(), backend_device_label));
        if reporter.cancelled() {
            return Err("Note extraction cancelled".into());
        }
        reporter.report(5.0, "Preparing audio", None, true);
        let prep_start = Instant::now();
        let mono = if audio.sample_rate() == config.samplerate && audio.layout() == ChannelLayout::Mono {
            audio.samples().to_vec()
        } else {
            let converted = crate::synthesis::audio::conversion::convert(audio, config.samplerate, ChannelLayout::Mono)
                .map_err(|error| format!("Cannot prepare audio for GAME: {error}"))?;
            converted.samples().to_vec()
        };
        if mono.is_empty() {
            return Err("The audio selection is empty".into());
        }
        log("game-a2s", &format!("stage prepare: {:.0} ms | samples={} rate={} language_id={}", prep_start.elapsed().as_secs_f64() * 1000.0, mono.len(), config.samplerate, config.language_id(options.language)));
        let output = match backend.run(&mono, &config, options, &mut reporter) {
            Ok(output) => output,
            Err(error) if backend.name() == onnx_backend::backend_name(GameBackend::DirectMl)
                && is_gpu_memory_error(&error) =>
            {
                log("game-a2s", &format!("DirectML GPU out of memory: {error}; retrying on the GPU with low-memory settings"));
                debug_assert_eq!(next_gpu_oom_step(0, cpu_supported), GpuOomStep::RetryLowMemoryGpu);
                drop(backend);
                reporter.last_percent = -1.0;
                let retry = onnx_backend::Backend::load_with_profile(
                    &folder,
                    &config,
                    GameBackend::DirectMl,
                    onnx_backend::MemoryProfile::LowMemory,
                )
                .and_then(|mut low_backend| {
                    let output = low_backend.run(&mono, &config, options, &mut reporter)?;
                    Ok((low_backend, output))
                });
                match retry {
                    Ok((low_backend, output)) => {
                        backend = low_backend;
                        output
                    }
                    Err(retry_error) if !is_gpu_memory_error(&retry_error) => {
                        log("game-a2s", &format!("DirectML low-memory retry failed: {retry_error}"));
                        return Err(retry_error);
                    }
                    Err(retry_error) => {
                        log("game-a2s", &format!("DirectML low-memory retry out of memory: {retry_error}"));
                        match next_gpu_oom_step(1, cpu_supported) {
                            GpuOomStep::RetryCpu => {
                                notice = Some(GPU_OOM_FALLBACK_TO_CPU_MESSAGE);
                                reporter.notice = notice;
                                reporter.last_percent = -1.0;
                                log("game-a2s", "DirectML low-memory retry still ran out of memory; retrying on CPU");
                                let mut cpu = onnx_backend::Backend::load(&folder, &config, GameBackend::Cpu)?;
                                let output = cpu.run(&mono, &config, options, &mut reporter)?;
                                backend = cpu;
                                output
                            }
                            GpuOomStep::FailNoCpu | GpuOomStep::RetryLowMemoryGpu => {
                                log("game-a2s", "DirectML low-memory retry still ran out of memory; this CPU cannot run GAME");
                                return Err(gpu_oom_message(options.model, false));
                            }
                        }
                    }
                }
            }
            Err(error) => return Err(error),
        };
        let backend_log_name = backend.name();
        backend_device_label = backend.device_label().to_string();
        if reporter.cancelled() {
            return Err("Note extraction cancelled".into());
        }
        let notes_start = Instant::now();
        reporter.report(97.0, "Building output", None, true);
        let score = build_score(
            &output.durations,
            &output.presence,
            &output.scores,
            &output.mask_n,
            options.presence_threshold,
            options.transfer_pitch,
            options.language,
        )?;
        log("game-a2s", &format!("stage build_output: {:.0} ms | notes={} pitch_curve_points={}", notes_start.elapsed().as_secs_f64() * 1000.0, score.notes.len(), score.pitch_curve_cents.len()));
        reporter.report(100.0, "Finished", Some(score.notes.clone()), true);
        log("game-a2s", &format!("done: total={:.0} ms notes={} model={} backend={} device={}", reporter.started.elapsed().as_secs_f64() * 1000.0, score.notes.len(), options.model.key(), backend_log_name, backend_device_label));
        Ok(score)
    }
}

#[cfg(feature = "game-onnx")]
#[path = "game_onnx.rs"]
mod onnx_backend;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_config_and_maps_languages_with_fallback() {
        let config = GameConfig::parse(
            r#"{"samplerate":44100,"timestep":0.01,"languages":{"en":1,"ja":2,"zh":3},"loop":true,"embedding_dim":256}"#,
        )
        .unwrap();
        assert_eq!(config.samplerate, 44100);
        assert_eq!(config.timestep, 0.01);
        assert!(config.loop_sampling);
        assert_eq!(config.embedding_dim, 256);
        assert_eq!(config.language_id(ExtractLanguage::English), 1);
        assert_eq!(config.language_id(ExtractLanguage::Japanese), 2);
        assert_eq!(config.language_id(ExtractLanguage::Mandarin), 3);
        assert_eq!(config.language_id(ExtractLanguage::Spanish), 0);
        assert_eq!(config.language_id(ExtractLanguage::Auto), 0);
        let no_languages: GameConfig = GameConfig::parse(r#"{"samplerate":44100,"timestep":0.01,"languages":null,"loop":false}"#).unwrap();
        assert!(!no_languages.loop_sampling);
        assert_eq!(no_languages.language_id(ExtractLanguage::English), 0);
        assert!(GameConfig::parse("not json").is_err());
        assert!(GameConfig::parse(r#"{"samplerate":0,"timestep":0.01}"#).is_err());
    }

    #[test]
    fn converts_boundary_frames_to_seconds() {
        let config = GameConfig::default();
        assert!((config.frames_to_seconds(0) - 0.0).abs() < 1e-12);
        assert!((config.frames_to_seconds(150) - 1.5).abs() < 1e-6);
        assert_eq!(config.seconds_to_frames(1.0), 100);
        let slower = GameConfig { timestep: 0.02, ..config };
        assert!((slower.frames_to_seconds(50) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn rounds_pitch_and_reports_detune_cents() {
        assert_eq!(rounded_pitch(60.0), (60, 0));
        assert_eq!(rounded_pitch(60.24), (60, 24));
        assert_eq!(rounded_pitch(60.5), (61, -50));
        assert_eq!(rounded_pitch(59.76), (60, -24));
        assert_eq!(rounded_pitch(f32::NAN), (60, 0));
        assert_eq!(rounded_pitch(200.0), (127, 0));
    }

    #[test]
    fn builds_notes_from_synthetic_game_output_with_rests() {
        let score = build_score(
            &[0.5, 0.25, 0.75, 9.0],
            &[true, false, true, true],
            &[60.2, 62.0, 64.51, 66.0],
            &[true, true, true, false],
            0.2,
            true,
            ExtractLanguage::English,
        )
        .unwrap();
        assert_eq!(score.notes.len(), 2);
        assert_eq!(score.detected_language, ExtractLanguage::English);
        assert!((score.notes[0].onset_seconds - 0.0).abs() < 1e-9);
        assert!((score.notes[0].duration_seconds - 0.5).abs() < 1e-9);
        assert_eq!(score.notes[0].midi_pitch, 60);
        assert_eq!(score.notes[0].detune_cents, 20);
        assert!((score.notes[1].onset_seconds - 0.75).abs() < 1e-9);
        assert_eq!(score.notes[1].midi_pitch, 65);
        assert_eq!(score.notes[1].detune_cents, -49);
        assert!(!score.pitch_curve_cents.is_empty());
        // Without transfer_pitch no curve is produced.
        let flat = build_score(&[1.0], &[true], &[60.0], &[true], 0.2, false, ExtractLanguage::Auto).unwrap();
        assert!(flat.pitch_curve_cents.is_empty());
    }

    #[test]
    fn handles_empty_and_mixed_results() {
        assert!(build_score(&[], &[], &[], &[], 0.2, false, ExtractLanguage::Auto).is_err());
        // All unvoiced or masked -> clear error, not an empty score.
        assert!(build_score(&[1.0, 1.0], &[false, false], &[60.0, 62.0], &[true, true], 0.2, false, ExtractLanguage::Auto).is_err());
        // Non-finite and negative durations are skipped while the clock still advances safely.
        let score = build_score(&[f32::NAN, 1.0], &[true, true], &[60.0, 62.0], &[true, true], 0.2, false, ExtractLanguage::Auto).unwrap();
        assert_eq!(score.notes.len(), 1);
        assert_eq!(score.notes[0].midi_pitch, 62);
    }

    #[test]
    fn compares_note_counts_lengths_onsets_and_pitch() {
        let make = |notes: Vec<(&str, f64, f64, i32, i32)>| ExtractedScore {
            notes: notes
                .into_iter()
                .map(|(_, onset, dur, midi, cents)| ExtractedNote {
                    onset_seconds: onset,
                    duration_seconds: dur,
                    midi_pitch: midi,
                    detune_cents: cents,
                    lyric: String::new(),
                    is_slur: false,
                })
                .collect(),
            pitch_curve_cents: Vec::new(),
            detected_language: ExtractLanguage::Auto,
        };
        let synthv = make(vec![
            ("a", 0.0, 1.0, 60, 0),
            ("b", 1.0, 0.5, 62, 0),
            ("c", 2.0, 1.0, 64, 0),
        ]);
        let game = make(vec![
            ("a", 0.02, 0.8, 60, 30),
            ("b", 1.03, 0.5, 62, 60),
            ("x", 3.0, 0.5, 67, 0),
        ]);
        let report = compare_scores(synthv, game, 100.0, 250.0);
        assert_eq!(report.synthv_note_count, 3);
        assert_eq!(report.game_note_count, 3);
        assert!((report.synthv_average_seconds - 2.5 / 3.0).abs() < 1e-9);
        assert!((report.game_average_seconds - 1.8 / 3.0).abs() < 1e-9);
        assert_eq!(report.synthv_elapsed_ms, 100.0);
        assert_eq!(report.game_elapsed_ms, 250.0);
        assert_eq!(report.matched_notes, 2);
        // The third SynthV note and the extra GAME note do not pair.
        assert_eq!(report.onset_mismatch_50ms, 2);
        // Pitch 60.00 vs 60.30 = 30 cents (ok); 62.00 vs 62.60 = 60 cents (mismatch).
        assert_eq!(report.pitch_mismatch_50cents, 1);
    }

    #[test]
    fn cpu_gate_rejects_ivy_bridge_and_accepts_haswell() {
        // Ivy Bridge has AVX but no AVX2, FMA or BMI2.
        assert!(!game_cpu_supported(true, false, false));
        assert!(!game_cpu_supported(false, false, false));
        // AVX2 alone is not enough; the ONNX Runtime build also needs FMA and BMI2.
        assert!(!game_cpu_supported(true, true, false));
        assert!(!game_cpu_supported(true, false, true));
        // Haswell and newer x86-64-v3 CPUs pass.
        assert!(game_cpu_supported(true, true, true));
    }

    #[test]
    fn gpu_request_uses_directml_when_available() {
        assert_eq!(
            resolve_game_backend(GameDevice::Gpu, true, true),
            (Some(GameBackend::DirectMl), None)
        );
        // Ivy Bridge without AVX2 can still use DirectML GPU.
        assert_eq!(
            resolve_game_backend(GameDevice::Gpu, true, false),
            (Some(GameBackend::DirectMl), None)
        );
    }

    #[test]
    fn gpu_request_without_directml_falls_back_to_cpu_when_supported() {
        assert_eq!(
            resolve_game_backend(GameDevice::Gpu, false, true),
            (Some(GameBackend::Cpu), Some(GPU_FALLBACK_TO_CPU_MESSAGE))
        );
        // No DirectML and no AVX2 CPU -> SynthV fallback with a clear message.
        assert_eq!(
            resolve_game_backend(GameDevice::Gpu, false, false),
            (None, Some(DIRECTML_REQUIREMENT_MESSAGE))
        );
    }

    #[test]
    fn cpu_request_requires_the_avx2_feature_set() {
        assert_eq!(
            resolve_game_backend(GameDevice::Cpu, true, true),
            (Some(GameBackend::Cpu), None)
        );
        assert_eq!(
            resolve_game_backend(GameDevice::Cpu, false, false),
            (None, Some(CPU_REQUIREMENT_MESSAGE))
        );
        assert_eq!(
            resolve_game_backend(GameDevice::Cpu, true, false),
            (None, Some(CPU_REQUIREMENT_MESSAGE))
        );
    }

    #[test]
    fn extraction_plan_maps_engines_and_fallbacks() {
        // GPU available -> GAME on DirectML.
        assert_eq!(
            plan_extraction(ExtractEngine::Game, GameDevice::Gpu, true, true, false),
            ExtractionPlan {
                engine: ExtractEngine::Game,
                backend: Some(GameBackend::DirectMl),
                notice: None,
            }
        );
        // No DirectML, AVX2 CPU -> GAME on CPU with a notice.
        assert_eq!(
            plan_extraction(ExtractEngine::Game, GameDevice::Gpu, true, false, true),
            ExtractionPlan {
                engine: ExtractEngine::Game,
                backend: Some(GameBackend::Cpu),
                notice: Some(GPU_FALLBACK_TO_CPU_MESSAGE),
            }
        );
        // No DirectML and no AVX2 -> SynthV with a notice.
        assert_eq!(
            plan_extraction(ExtractEngine::Game, GameDevice::Gpu, true, false, false),
            ExtractionPlan {
                engine: ExtractEngine::SynthV,
                backend: None,
                notice: Some(DIRECTML_REQUIREMENT_MESSAGE),
            }
        );
        // CPU requested on an Ivy Bridge CPU with DirectML present -> SynthV.
        assert_eq!(
            plan_extraction(ExtractEngine::Game, GameDevice::Cpu, true, true, false),
            ExtractionPlan {
                engine: ExtractEngine::SynthV,
                backend: None,
                notice: Some(CPU_REQUIREMENT_MESSAGE),
            }
        );
        assert_eq!(
            plan_extraction(ExtractEngine::SynthV, GameDevice::Gpu, true, false, false),
            ExtractionPlan { engine: ExtractEngine::SynthV, backend: None, notice: None }
        );
        // Feature-off builds keep their existing missing-build error path.
        assert_eq!(
            plan_extraction(ExtractEngine::Game, GameDevice::Gpu, false, false, false),
            ExtractionPlan { engine: ExtractEngine::Game, backend: None, notice: None }
        );
    }

    #[test]
    fn compute_unit_labels_include_adapter_name() {
        assert_eq!(
            backend_label(GameBackend::DirectMl, Some("Radeon RX 580")),
            "Radeon RX 580 · DirectML"
        );
        assert_eq!(backend_label(GameBackend::DirectMl, None), "DirectML GPU");
        assert_eq!(backend_label(GameBackend::Cpu, Some("ignored")), "CPU");
        assert_eq!(GameDevice::default(), GameDevice::Gpu);
        assert!(GameDevice::Gpu.label().contains("DirectML"));
    }

    #[test]
    fn ort_is_loaded_dynamically_and_never_statically_linked() {
        let manifest = include_str!("../../Cargo.toml");
        let ort = manifest
            .lines()
            .find(|line| line.trim_start().starts_with("ort = "))
            .expect("ort dependency line must exist in Cargo.toml");
        assert!(ort.contains("load-dynamic"), "ort must load its library on demand: {ort}");
        assert!(ort.contains("\"directml\""), "ort must enable the DirectML execution provider: {ort}");
        assert!(
            !ort.contains("download-binaries") && !ort.contains("copy-dylibs"),
            "ort must not pull the statically linked x86-64-v3 prebuilt binaries: {ort}"
        );
    }

    #[test]
    fn verifies_checksums_and_variant_assets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.bin");
        std::fs::write(&path, b"game model test").unwrap();
        use sha2::{Digest, Sha256};
        let mut expected = String::new();
        for byte in Sha256::digest(b"game model test") {
            use std::fmt::Write as _;
            let _ = write!(&mut expected, "{byte:02x}");
        }
        assert!(verify_sha256(&path, &expected).is_ok());
        assert!(verify_sha256(&path, "0000").is_err());
        let medium = GameModelVariant::Medium.asset();
        assert_eq!(medium.file_name, "GAME-1.0.3-medium-onnx.zip");
        assert_eq!(medium.sha256.len(), 64);
        assert!(medium.size > 100_000_000);
        let large = GameModelVariant::Large.asset();
        assert_eq!(large.file_name, "GAME-1.0.3-large-onnx.zip");
        assert!(large.size > medium.size);
        // No model bytes live in the repository; downloads come from the release URL only.
        for variant in GameModelVariant::ALL {
            let asset = variant.asset();
            assert!(asset.url.starts_with("https://github.com/openvpi/GAME/releases/download/v1.0.3/"));
        }
    }

    #[test]
    fn engine_and_model_choices_persist_in_preferences() {
        use crate::ui::settings::Preferences;
        let mut preferences = Preferences::default();
        assert_eq!(preferences.extract_engine, ExtractEngine::SynthV);
        assert_eq!(preferences.game_model, GameModelVariant::Medium);
        assert_eq!(preferences.game_device, GameDevice::Gpu);
        preferences.extract_engine = ExtractEngine::Game;
        preferences.game_model = GameModelVariant::Large;
        preferences.game_presence_threshold = 0.35;
        preferences.game_device = GameDevice::Cpu;
        let json = serde_json::to_string(&preferences).unwrap();
        let restored: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.extract_engine, ExtractEngine::Game);
        assert_eq!(restored.game_model, GameModelVariant::Large);
        assert!((restored.game_presence_threshold - 0.35).abs() < 1e-6);
        assert_eq!(restored.game_device, GameDevice::Cpu);
        // Old configs without the new keys keep SynthV and GPU as defaults.
        let mut value = serde_json::to_value(Preferences::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("extract_engine");
        object.remove("game_model");
        object.remove("game_presence_threshold");
        object.remove("game_device");
        let old: Preferences = serde_json::from_value(value).unwrap();
        assert_eq!(old.extract_engine, ExtractEngine::SynthV);
        assert_eq!(old.game_model, GameModelVariant::Medium);
        assert!((old.game_presence_threshold - DEFAULT_PRESENCE_THRESHOLD).abs() < 1e-6);
        assert_eq!(old.game_device, GameDevice::Gpu);
    }

    #[test]
    fn maps_directml_out_of_memory_errors() {
        for error in [
            "GAME encoder failed: Non-zero status code returned while running MatMul node. Name:'/encoder/layers.0/attn/attn/MatMul' Status Message: DmlExecutionProvider Exception(3) tid(24fc) 8007000E Not enough memory resources are available to complete this operation.",
            "E_OUTOFMEMORY",
            "Not enough memory resources are available to complete this operation.",
            "out of memory",
        ] {
            assert!(is_gpu_memory_error(error), "{error}");
        }
        for error in [
            "GAME encoder failed: invalid input shape",
            "0x80070057 The parameter is incorrect",
            "Note extraction cancelled",
        ] {
            assert!(!is_gpu_memory_error(error), "{error}");
        }
    }

    #[test]
    fn gpu_oom_message_names_model_and_next_step() {
        assert_eq!(
            gpu_oom_message(GameModelVariant::Large, true),
            "GPU ran out of memory (0x8007000E) · Large model; try the Medium model or Compute = CPU"
        );
        assert!(gpu_oom_message(GameModelVariant::Medium, true).contains("Small model"));
        assert!(gpu_oom_message(GameModelVariant::Small, true).contains("close other GPU apps"));
        let no_cpu = gpu_oom_message(GameModelVariant::Large, false);
        assert!(no_cpu.contains("Large model"));
        assert!(no_cpu.contains("SynthV audio2score"));
    }

    #[test]
    fn oom_fallback_retries_gpu_once_then_cpu_or_clear_error() {
        // First failure always retries once on the GPU with low-memory settings.
        assert_eq!(next_gpu_oom_step(0, false), GpuOomStep::RetryLowMemoryGpu);
        assert_eq!(next_gpu_oom_step(0, true), GpuOomStep::RetryLowMemoryGpu);
        // A second OOM uses the AVX2 CPU when possible, otherwise fails clearly.
        assert_eq!(next_gpu_oom_step(1, true), GpuOomStep::RetryCpu);
        assert_eq!(next_gpu_oom_step(1, false), GpuOomStep::FailNoCpu);
    }

    #[test]
    fn estimates_peak_gpu_memory_by_model_size() {
        let small = estimated_gpu_peak_bytes(GameModelVariant::Small, true);
        let medium = estimated_gpu_peak_bytes(GameModelVariant::Medium, true);
        let large = estimated_gpu_peak_bytes(GameModelVariant::Large, true);
        assert!(small < medium && medium < large);
        assert!(large > GPU_8GB_MEMORY_BUDGET_BYTES, "fused Large: {large}");
        assert!(medium < GPU_8GB_MEMORY_BUDGET_BYTES, "fused Medium: {medium}");
        for model in GameModelVariant::ALL {
            assert!(
                estimated_gpu_peak_bytes(model, false) < GPU_8GB_MEMORY_BUDGET_BYTES,
                "{model:?} with fusion disabled"
            );
        }
        assert_eq!(gpu_memory_warning(GameModelVariant::Small), None);
        assert_eq!(gpu_memory_warning(GameModelVariant::Medium), None);
        assert_eq!(
            gpu_memory_warning(GameModelVariant::Large),
            Some(GPU_LARGE_MODEL_VRAM_WARNING)
        );
    }
}
