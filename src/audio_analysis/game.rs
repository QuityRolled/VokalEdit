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

/// Message shown when the CPU cannot run the GAME ONNX Runtime build. The app
/// then continues with the SynthV engine instead of crashing at startup.
pub const CPU_REQUIREMENT_MESSAGE: &str =
    "GAME engine needs a CPU with AVX2, FMA and BMI2. This CPU does not support them, so note extraction uses the SynthV engine.";

pub fn cpu_requirement_message() -> &'static str {
    CPU_REQUIREMENT_MESSAGE
}

/// Pure CPU feature gate (AVX2 + FMA + BMI2 is the x86-64-v3 set the GAME
/// ONNX Runtime shared library needs). Kept pure so tests can cover an Ivy
/// Bridge CPU without changing the test machine.
pub fn game_cpu_supported(avx2: bool, fma: bool, bmi2: bool) -> bool {
    avx2 && fma && bmi2
}

/// True when this CPU can load and run the GAME ONNX Runtime shared library.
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

/// Resolves the engine for a note extraction run. A GAME request on a CPU
/// without the required instruction set falls back to SynthV with a notice.
pub fn resolve_extraction_engine(
    engine: ExtractEngine,
    compiled: bool,
    cpu_supported: bool,
) -> (ExtractEngine, Option<&'static str>) {
    if engine == ExtractEngine::Game && compiled && !cpu_supported {
        (ExtractEngine::SynthV, Some(CPU_REQUIREMENT_MESSAGE))
    } else {
        (engine, None)
    }
}

struct Reporter<'a> {
    cancel: Option<&'a AtomicBool>,
    on_update: Option<&'a (dyn Fn(ExtractUpdate) + Sync)>,
    started: Instant,
    language: ExtractLanguage,
    last_percent: f32,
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
        if !runtime_cpu_supported() {
            return Err(CPU_REQUIREMENT_MESSAGE.into());
        }
        let mut reporter = Reporter {
            cancel,
            on_update,
            started: Instant::now(),
            language: options.language,
            last_percent: -1.0,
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
        let backend = onnx_backend::Backend::load(&folder, &config)?;
        log("game-a2s", &format!("stage model_load: {:.0} ms | model={} dir={}", model_start.elapsed().as_secs_f64() * 1000.0, options.model.key(), folder.display()));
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
        let output = backend.run(&mono, &config, options, &mut reporter)?;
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
        log("game-a2s", &format!("done: total={:.0} ms notes={} model={} backend={}", reporter.started.elapsed().as_secs_f64() * 1000.0, score.notes.len(), options.model.key(), onnx_backend::BACKEND_NAME));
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
    fn game_falls_back_to_synthv_only_when_compiled_and_cpu_is_unsupported() {
        assert_eq!(
            resolve_extraction_engine(ExtractEngine::Game, true, false),
            (ExtractEngine::SynthV, Some(CPU_REQUIREMENT_MESSAGE))
        );
        assert_eq!(
            resolve_extraction_engine(ExtractEngine::Game, true, true),
            (ExtractEngine::Game, None)
        );
        assert_eq!(
            resolve_extraction_engine(ExtractEngine::SynthV, true, false),
            (ExtractEngine::SynthV, None)
        );
        // Feature-off builds keep their existing missing-build error path.
        assert_eq!(
            resolve_extraction_engine(ExtractEngine::Game, false, false),
            (ExtractEngine::Game, None)
        );
    }

    #[test]
    fn ort_is_loaded_dynamically_and_never_statically_linked() {
        let manifest = include_str!("../../Cargo.toml");
        let ort = manifest
            .lines()
            .find(|line| line.trim_start().starts_with("ort = "))
            .expect("ort dependency line must exist in Cargo.toml");
        assert!(ort.contains("load-dynamic"), "ort must load its library on demand: {ort}");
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
        preferences.extract_engine = ExtractEngine::Game;
        preferences.game_model = GameModelVariant::Large;
        preferences.game_presence_threshold = 0.35;
        let json = serde_json::to_string(&preferences).unwrap();
        let restored: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.extract_engine, ExtractEngine::Game);
        assert_eq!(restored.game_model, GameModelVariant::Large);
        assert!((restored.game_presence_threshold - 0.35).abs() < 1e-6);
        // Old configs without the new keys keep SynthV as default.
        let mut value = serde_json::to_value(Preferences::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("extract_engine");
        object.remove("game_model");
        object.remove("game_presence_threshold");
        let old: Preferences = serde_json::from_value(value).unwrap();
        assert_eq!(old.extract_engine, ExtractEngine::SynthV);
        assert_eq!(old.game_model, GameModelVariant::Medium);
        assert!((old.game_presence_threshold - DEFAULT_PRESENCE_THRESHOLD).abs() < 1e-6);
    }
}
