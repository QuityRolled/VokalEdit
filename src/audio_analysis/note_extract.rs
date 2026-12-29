use rustfft::{FftPlanner, num_complex::Complex};
use rayon::prelude::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

use crate::synthesis::audio::{ChannelLayout, RenderedAudio, conversion};

use super::a2s_model::{Audio2ScoreModel, IntervalTrie};

const CANCELLED_MESSAGE: &str = "Note extraction cancelled";

const ANALYSIS_RATE: u32 = 48_000;
const PYIN_RATE: usize = 8_000;
const PYIN_HOP: usize = 40; // 5ms at 8 kHz
const PYIN_BINS: usize = 128;
const CHUNK_5MS_FRAMES: usize = 6000; // 30 seconds at 200 Hz (even for pool_factor=2)
const CHUNK_PAD_5MS_FRAMES: usize = 150; // 0.75 seconds overlap on each side (even)

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ExtractLanguage {
    Auto,
    Japanese,
    Mandarin,
    English,
    Cantonese,
    Spanish,
}

impl ExtractLanguage {
    pub const CHOICES: [Self; 6] = [
        Self::Auto,
        Self::Japanese,
        Self::Mandarin,
        Self::English,
        Self::Cantonese,
        Self::Spanish,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Japanese => "Japanese",
            Self::Mandarin => "Mandarin Chinese",
            Self::English => "English",
            Self::Cantonese => "Cantonese Chinese",
            Self::Spanish => "Spanish",
        }
    }

    pub fn model_index(self) -> Option<usize> {
        match self {
            Self::Auto => None,
            Self::Japanese => Some(0),
            Self::Mandarin => Some(1),
            Self::English => Some(2),
            Self::Cantonese => Some(3),
            Self::Spanish => Some(4),
        }
    }

    pub fn from_model_index(index: usize) -> Self {
        match index {
            0 => Self::Japanese,
            1 => Self::Mandarin,
            2 => Self::English,
            3 => Self::Cantonese,
            4 => Self::Spanish,
            _ => Self::Japanese,
        }
    }

    pub fn to_project_language(self) -> crate::model::Language {
        match self {
            Self::Auto | Self::Japanese => crate::model::Language::Japanese,
            Self::Mandarin => crate::model::Language::Mandarin,
            Self::English => crate::model::Language::English,
            Self::Cantonese => crate::model::Language::Cantonese,
            Self::Spanish => crate::model::Language::Spanish,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtractAccuracy {
    Fast,
    Balanced,
    Accurate,
}

impl ExtractAccuracy {
    pub const CHOICES: [Self; 3] = [Self::Fast, Self::Balanced, Self::Accurate];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast",
            Self::Balanced => "Balanced",
            Self::Accurate => "Accurate",
        }
    }
}

/// Default Detail ratio (0..=100). At 50 the note length and merge thresholds
/// are the same as before the Detail control existed.
pub const DEFAULT_DETAIL: i32 = 50;

#[derive(Clone, Debug)]
pub struct ExtractNotesOptions {
    pub onset_sensitivity: i32,
    /// Detail ratio 0..=100: 100 splits as much as the model and audio allow,
    /// lower values merge more, 50 is the balanced default.
    pub detail: i32,
    pub transfer_pitch: bool,
    pub pitch_correction: bool,
    pub enable_lyrics: bool,
    pub language: ExtractLanguage,
    pub accuracy: ExtractAccuracy,
}

impl Default for ExtractNotesOptions {
    fn default() -> Self {
        Self {
            onset_sensitivity: 80,
            detail: DEFAULT_DETAIL,
            transfer_pitch: false,
            pitch_correction: true,
            enable_lyrics: false,
            language: ExtractLanguage::Auto,
            accuracy: ExtractAccuracy::Balanced,
        }
    }
}

/// Progress of one extraction run, sent from the worker to the editor.
#[derive(Clone, Debug)]
pub struct ExtractUpdate {
    pub percent: f32,
    pub stage: &'static str,
    pub note_count: usize,
    pub eta_seconds: Option<f64>,
    pub elapsed_seconds: f64,
    pub detected_language: ExtractLanguage,
    /// Complete snapshot of the notes detected so far, when it changed.
    pub notes: Option<Vec<ExtractedNote>>,
    /// Non-fatal runtime notice, for example a GPU to CPU fallback.
    pub notice: Option<&'static str>,
}

impl Default for ExtractUpdate {
    fn default() -> Self {
        Self {
            percent: 0.0,
            stage: "Starting",
            note_count: 0,
            eta_seconds: None,
            elapsed_seconds: 0.0,
            detected_language: ExtractLanguage::Auto,
            notes: None,
            notice: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExtractedNote {
    pub onset_seconds: f64,
    pub duration_seconds: f64,
    pub midi_pitch: i32,
    pub detune_cents: i32,
    pub lyric: String,
    pub is_slur: bool,
}

#[derive(Clone, Debug)]
pub struct ExtractedScore {
    pub notes: Vec<ExtractedNote>,
    pub pitch_curve_cents: Vec<(f64, f64)>,
    pub detected_language: ExtractLanguage,
}

#[derive(Clone, Copy, Debug)]
struct RawSegment {
    kind: u8, // 0 = rest, 1 = note onset, 2 = slur/continuation, 3 = acoustic syllable onset
    start_5ms: usize,
    end_5ms: usize,
    midi_pitch: f64,
    /// Mean voicing probability over the segment, used to drop weak fragments.
    strength: f32,
}

struct ExtractRun<'a> {
    cancel: Option<&'a AtomicBool>,
    on_update: Option<&'a (dyn Fn(ExtractUpdate) + Sync)>,
    started: Instant,
    state: Mutex<ReportState>,
    language: Mutex<ExtractLanguage>,
}

struct ReportState {
    last_percent: f32,
    last_emit: Instant,
}

impl<'a> ExtractRun<'a> {
    fn new(cancel: Option<&'a AtomicBool>, on_update: Option<&'a (dyn Fn(ExtractUpdate) + Sync)>) -> Self {
        let now = Instant::now();
        Self {
            cancel,
            on_update,
            started: now,
            state: Mutex::new(ReportState {
                last_percent: -1.0,
                last_emit: now,
            }),
            language: Mutex::new(ExtractLanguage::Auto),
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }

    fn elapsed_seconds(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    fn set_language(&self, language: ExtractLanguage) {
        if let Ok(mut guard) = self.language.lock() {
            *guard = language;
        }
    }

    fn detect_language(&self) -> ExtractLanguage {
        self.language
            .lock()
            .map(|guard| *guard)
            .unwrap_or(ExtractLanguage::Auto)
    }

    /// Sends a throttled progress update. Notes snapshots are throttled by time.
    fn report(
        &self,
        percent: f32,
        stage: &'static str,
        note_count: usize,
        notes: Option<Vec<ExtractedNote>>,
        force: bool,
    ) {
        let percent = percent.clamp(0.0, 100.0);
        let Some(callback) = self.on_update else {
            return;
        };
        let now = Instant::now();
        let emit = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let due = percent - state.last_percent >= 0.5
                || (notes.is_some() && now.duration_since(state.last_emit).as_millis() >= 120);
            if force || due {
                state.last_percent = percent;
                state.last_emit = now;
                true
            } else {
                false
            }
        };
        if !emit {
            return;
        }
        let elapsed = self.elapsed_seconds();
        let eta_seconds = estimate_remaining(percent, elapsed);
        callback(ExtractUpdate {
            percent,
            stage,
            note_count,
            eta_seconds,
            elapsed_seconds: elapsed,
            detected_language: self.detect_language(),
            notes,
            notice: None,
        });
    }
}

/// Estimates the remaining seconds from the current progress percent and the real elapsed time.
/// The caller must pass the live elapsed time, so the estimate keeps moving while a stage runs
/// and is never frozen at the value of an earlier update.
pub fn estimate_remaining(percent: f32, elapsed_seconds: f64) -> Option<f64> {
    if !percent.is_finite() || !elapsed_seconds.is_finite() || !(1.0..100.0).contains(&percent) {
        return None;
    }
    Some((elapsed_seconds * f64::from(100.0 - percent) / f64::from(percent)).max(0.0))
}

/// Runs `audio2score` transcription on `audio`, returning extracted notes, optional pitch curve,
/// and detected singing language.
pub fn extract_notes_from_audio(
    audio: &RenderedAudio,
    options: &ExtractNotesOptions,
) -> Result<ExtractedScore, String> {
    extract_notes_from_audio_with_progress(audio, options, None, None)
}

pub fn extract_notes_from_audio_with_model_directory(
    audio: &RenderedAudio,
    options: &ExtractNotesOptions,
    model_directory: Option<&std::path::Path>,
) -> Result<ExtractedScore, String> {
    extract_notes_from_audio_with_progress_and_model_directory(
        audio, options, model_directory, None, None,
    )
}

/// Runs `audio2score` transcription with live progress updates and optional cancellation.
/// `on_update` is called from worker threads; `cancel` stops the run at the next checkpoint.
pub fn extract_notes_from_audio_with_progress(
    audio: &RenderedAudio,
    options: &ExtractNotesOptions,
    cancel: Option<&AtomicBool>,
    on_update: Option<&(dyn Fn(ExtractUpdate) + Sync)>,
) -> Result<ExtractedScore, String> {
    extract_notes_from_audio_with_progress_and_model_directory(
        audio, options, None, cancel, on_update,
    )
}

pub fn extract_notes_from_audio_with_progress_and_model_directory(
    audio: &RenderedAudio,
    options: &ExtractNotesOptions,
    model_directory: Option<&std::path::Path>,
    cancel: Option<&AtomicBool>,
    on_update: Option<&(dyn Fn(ExtractUpdate) + Sync)>,
) -> Result<ExtractedScore, String> {
    let run = ExtractRun::new(cancel, on_update);
    let result = extract_inner(audio, options, model_directory, &run);
    let elapsed_ms = run.elapsed_seconds() * 1000.0;
    match &result {
        Ok(score) => crate::logging::log(
            "audio2score",
            &format!(
                "done: total={elapsed_ms:.0} ms notes={} language={:?} preset={:?} backend={}",
                score.notes.len(),
                score.detected_language,
                options.accuracy,
                crate::synthesis::gpu::engine_status()
            ),
        ),
        Err(error) => crate::logging::log(
            "audio2score",
            &format!("failed after {elapsed_ms:.0} ms: {error}"),
        ),
    }
    result
}

struct ChunkSpec {
    win_start: usize,
    core_start: usize,
    core_end: usize,
    win_end: usize,
}

struct ChunkAcoustic {
    hidden: Vec<f32>,
    mean_mel: Vec<f32>,
    onset: Vec<f32>,
    slur: Vec<f32>,
    voicing: Vec<f32>,
    lang: Vec<f32>,
}

fn log_stage_start(stage: &str, detail: &str) {
    crate::logging::log(
        "audio2score",
        &format!(
            "stage {stage}: start{}",
            if detail.is_empty() {
                String::new()
            } else {
                format!(" | {detail}")
            }
        ),
    );
}

fn log_stage(stage: &str, started: Instant, detail: &str) {
    crate::logging::log(
        "audio2score",
        &format!(
            "stage {stage}: {:.0} ms{}",
            started.elapsed().as_secs_f64() * 1000.0,
            if detail.is_empty() {
                String::new()
            } else {
                format!(" | {detail}")
            }
        ),
    );
}

fn extract_inner(
    audio: &RenderedAudio,
    options: &ExtractNotesOptions,
    model_directory: Option<&std::path::Path>,
    run: &ExtractRun<'_>,
) -> Result<ExtractedScore, String> {
    run.report(0.5, "Loading model", 0, None, true);
    let model_start = Instant::now();
    let model = match Audio2ScoreModel::for_directory(model_directory) {
        Ok(model) => model,
        Err(error) => {
            crate::logging::log("audio2score", &format!("model load failed: {error}"));
            return Err(error);
        }
    };
    let model = model.as_ref();
    let threads = rayon::current_num_threads();
    let gpu_backend = crate::synthesis::gpu::engine_status();
    log_stage(
        "model_load",
        model_start,
        &format!("backend={gpu_backend} gpu_active={} cpu_threads={threads}", crate::synthesis::gpu::gpu_active()),
    );
    run.report(2.0, "Preparing audio", 0, None, true);

    let load_start = Instant::now();
    let source_rate = audio.sample_rate();
    let source_channels = audio.layout().channels();
    let mut mono_48k = if audio.sample_rate() == ANALYSIS_RATE && audio.layout() == ChannelLayout::Mono
    {
        audio.samples().to_vec()
    } else {
        conversion::convert(audio, ANALYSIS_RATE, ChannelLayout::Mono)
            .map_err(|e| format!("Resampling to 48 kHz failed: {e}"))?
            .samples()
            .to_vec()
    };
    let audio_seconds = mono_48k.len() as f64 / f64::from(ANALYSIS_RATE);

    let win = model.stft_window_weights()?;
    if mono_48k.len() < model.stft_fft_size.max(model.stft_hop_size.max(1) * 4) {
        return Err("Audio is too short to extract notes".into());
    }

    // Global full-audio peak normalization (0.1 / (peak + 0.005)).
    normalize_full_audio(&mut mono_48k);

    let hop = model.stft_hop_size.max(1);
    let total_5ms = mono_48k.len() / hop;
    if total_5ms < 4 {
        return Err("Not enough valid audio frames".into());
    }
    log_stage(
        "audio_load",
        load_start,
        &format!(
            "source_sr={source_rate} source_channels={source_channels} duration={audio_seconds:.2}s frames_5ms={total_5ms} offset={:.2}s",
            audio.start_seconds()
        ),
    );
    if run.cancelled() {
        return Err(CANCELLED_MESSAGE.into());
    }

    run.report(5.0, "Detecting pitch", 0, None, true);
    let pyin_start = Instant::now();
    let (full_f0_midi, full_voiced_flag) = estimate_f0_pyin_5ms_with(
        &mono_48k,
        total_5ms,
        run.cancel,
        Some(&|fraction: f32| {
            run.report(5.0 + fraction.clamp(0.0, 1.0) * 35.0, "Detecting pitch", 0, None, false);
        }),
    )?;
    let voiced_frames = full_voiced_flag.iter().filter(|&&v| v).count();
    log_stage(
        "pyin_f0",
        pyin_start,
        &format!("frames={total_5ms} voiced={voiced_frames} threads={threads}"),
    );
    if run.cancelled() {
        return Err(CANCELLED_MESSAGE.into());
    }

    let mut specs = Vec::new();
    let mut chunk_start_5ms = 0usize;
    while chunk_start_5ms < total_5ms {
        let win_start_5ms = chunk_start_5ms.saturating_sub(CHUNK_PAD_5MS_FRAMES);
        let core_end_5ms = (chunk_start_5ms + CHUNK_5MS_FRAMES).min(total_5ms);
        let win_end_5ms = (core_end_5ms + CHUNK_PAD_5MS_FRAMES).min(total_5ms);
        specs.push(ChunkSpec {
            win_start: win_start_5ms,
            core_start: chunk_start_5ms,
            core_end: core_end_5ms,
            win_end: win_end_5ms,
        });
        chunk_start_5ms = core_end_5ms;
    }

    run.report(40.0, "Transcribing audio", 0, None, true);
    log_stage_start("acoustic_model", &format!("chunks={} frames_5ms={total_5ms} backend={gpu_backend} threads={threads}", specs.len()));
    let acoustic_start = Instant::now();
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(model.stft_fft_size);
    let chunk_total = specs.len().max(1);
    let completed_chunks = std::sync::atomic::AtomicUsize::new(0);
    let chunk_errors: Mutex<Option<String>> = Mutex::new(None);
    let chunk_results: Vec<Option<ChunkAcoustic>> = specs
        .par_iter()
        .map(|spec| {
            if run.cancelled() {
                return None;
            }
            let chunk_started = Instant::now();
            let result = compute_chunk_acoustic(
                model,
                &fft,
                &win,
                &mono_48k,
                spec,
                &full_f0_midi,
            );
            match result {
                Ok(chunk) => {
                    let done = completed_chunks.fetch_add(1, Ordering::Relaxed) + 1;
                    crate::logging::log(
                        "audio2score",
                        &format!(
                            "stage acoustic_model: chunk {done}/{chunk_total} done in {:.0} ms | core_5ms={}..{}",
                            chunk_started.elapsed().as_secs_f64() * 1000.0,
                            spec.core_start,
                            spec.core_end
                        ),
                    );
                    run.report(
                        40.0 + 30.0 * done as f32 / chunk_total as f32,
                        "Transcribing audio",
                        0,
                        None,
                        false,
                    );
                    Some(chunk)
                }
                Err(error) => {
                    let mut guard = chunk_errors
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    if guard.is_none() {
                        *guard = Some(error);
                    }
                    None
                }
            }
        })
        .collect();
    if let Some(error) = chunk_errors
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
    {
        return Err(error);
    }
    if run.cancelled() {
        return Err(CANCELLED_MESSAGE.into());
    }

    let mut full_hidden = Vec::with_capacity(total_5ms * 256);
    let mut full_mean_mel = Vec::with_capacity(total_5ms);
    let mut full_onset = Vec::with_capacity(total_5ms);
    let mut full_slur = Vec::with_capacity(total_5ms);
    let mut full_voicing = Vec::with_capacity(total_5ms);
    let mut full_lang = Vec::with_capacity(total_5ms * 5);
    for chunk in chunk_results.into_iter().flatten() {
        full_hidden.extend_from_slice(&chunk.hidden);
        full_mean_mel.extend_from_slice(&chunk.mean_mel);
        full_onset.extend_from_slice(&chunk.onset);
        full_slur.extend_from_slice(&chunk.slur);
        full_voicing.extend_from_slice(&chunk.voicing);
        full_lang.extend_from_slice(&chunk.lang);
    }
    log_stage(
        "acoustic_model",
        acoustic_start,
        &format!(
            "chunks={} frames={} backend={} gpu_active={} threads={threads}",
            specs.len(),
            full_onset.len(),
            crate::synthesis::gpu::engine_status(),
            crate::synthesis::gpu::gpu_active()
        ),
    );

    let final_5ms = full_onset.len();
    let detect_start = Instant::now();
    let detected_lang_idx = options
        .language
        .model_index()
        .unwrap_or_else(|| detect_language_index(&full_lang, &full_voicing, final_5ms));
    let detected_language = ExtractLanguage::from_model_index(detected_lang_idx);
    run.set_language(detected_language);
    log_stage(
        "language",
        detect_start,
        &format!("detected={detected_language:?} index={detected_lang_idx}"),
    );

    run.report(71.0, "Segmenting notes", 0, None, true);
    let segment_start = Instant::now();
    let dt_5ms = model.frame_step_seconds;
    let params = post_params(options.accuracy, options.detail);
    let sensitivity = (options.onset_sensitivity as f64).clamp(0.0, 100.0);
    let onset_thresh = (1.0 - sensitivity / 100.0).clamp(0.01, 0.99);
    let voicing_thresh = 0.6;
    let mut segments = segment_notes(
        &full_onset,
        &full_slur,
        &full_voicing,
        onset_thresh,
        voicing_thresh,
    );
    if segments.is_empty() {
        return Err("No vocal notes were detected in the audio".into());
    }
    // Model onset heads can miss repeated-pitch syllables and leave one long
    // note. Split those using acoustic cues (energy dip, spectral change,
    // consonant burst) according to the Detail ratio.
    let syllable_scores = compute_syllable_split_scores(&mono_48k, total_5ms, hop);
    let min_split_frames =
        ((params.min_note_ms / (dt_5ms * 1000.0)).ceil() as usize).max(1);
    let syllable_splits = apply_syllable_splits(
        &mut segments,
        &syllable_scores,
        options.detail,
        min_split_frames,
    );
    let voiced_segments = segments.iter().filter(|seg| seg.kind != 0).count();
    let start_offset = audio.start_seconds();
    log_stage(
        "segmentation",
        segment_start,
        &format!(
            "segments={} voiced={voiced_segments} onset_thresh={:.2} detail={} syllable_splits={syllable_splits} min_note_ms={}",
            segments.len(),
            onset_thresh,
            options.detail,
            params.min_note_ms
        ),
    );
    let refine_start = Instant::now();
    log_stage_start("pitch_refinement", &format!("segments={} preset={:?}", segments.len(), options.accuracy));
    refine_segment_pitches_streaming(
        model,
        &mut segments,
        &full_f0_midi[..final_5ms],
        &full_voiced_flag[..final_5ms],
        &full_mean_mel[..final_5ms],
        params.robust_pitch,
        run,
        dt_5ms,
        start_offset,
        final_5ms,
        options,
    )?;
    log_stage(
        "pitch_refinement",
        refine_start,
        &format!("segments={}", segments.iter().filter(|seg| seg.kind != 0).count()),
    );
    if run.cancelled() {
        return Err(CANCELLED_MESSAGE.into());
    }

    let cleanup_start = Instant::now();
    let before_cleanup = segments.iter().filter(|seg| seg.kind != 0).count();
    log_stage_start("post_cleanup", &format!("segments={} preset={:?}", segments.len(), options.accuracy));
    post_process_segments(&mut segments, params, options.pitch_correction, dt_5ms);
    let after_cleanup = segments.iter().filter(|seg| seg.kind != 0).count();
    log_stage(
        "post_cleanup",
        cleanup_start,
        &format!(
            "preset={:?} notes {before_cleanup} -> {after_cleanup} min_note_ms={} merge_gap_ms={}",
            options.accuracy, params.min_note_ms, params.merge_gap_ms
        ),
    );
    if segments.is_empty() {
        return Err("No valid notes could be extracted from the audio".into());
    }

    if options.pitch_correction {
        let smooth_start = Instant::now();
        log_stage_start("pitch_quantize", &format!("segments={} beam_width={}", segments.len(), params.beam_width));
        smooth_pitch_intervals(
            &model.trie,
            &mut segments,
            params.beam_width,
            run,
            final_5ms,
            dt_5ms,
            start_offset,
            options,
        )?;
        log_stage(
            "pitch_quantize",
            smooth_start,
            &format!("beam_width={}", params.beam_width),
        );
    }

    let phone_lists = if options.enable_lyrics {
        let (live_notes, _) = segments_to_notes(
            &segments,
            final_5ms,
            dt_5ms,
            start_offset,
            options,
            None,
        );
        let live_count = live_notes.len();
        run.report(90.0, "Detecting lyrics", live_count, Some(live_notes.clone()), true);
        let lyrics_start = Instant::now();
        // Collapse consecutive slurs onto parent note interval before phoneme decoding.
        let mut collapsed_intervals: Vec<(usize, usize, bool)> = Vec::new();
        let mut orig_indices: Vec<usize> = Vec::new();
        for (idx, seg) in segments.iter().enumerate() {
            if seg.kind == 2 && !collapsed_intervals.is_empty() {
                collapsed_intervals.last_mut().unwrap().1 = seg.end_5ms;
            } else {
                collapsed_intervals.push((seg.start_5ms, seg.end_5ms, seg.kind != 0));
                orig_indices.push(idx);
            }
        }
        log_stage_start("lyrics", &format!("intervals={} notes={live_count}", collapsed_intervals.len()));
        let lyric_progress = |fraction: f32| {
            run.report(
                90.0 + fraction.clamp(0.0, 1.0) * 5.0,
                "Detecting lyrics",
                live_count,
                Some(live_notes.clone()),
                false,
            );
        };
        let decoded = model.decode_phonemes(
            &full_hidden,
            final_5ms,
            &collapsed_intervals,
            detected_lang_idx,
            run.cancel,
            Some(&lyric_progress),
        )?;
        let mut by_seg = vec![Vec::new(); segments.len()];
        for (iv_idx, phones) in decoded.into_iter().enumerate() {
            if let Some(&seg_idx) = orig_indices.get(iv_idx) {
                by_seg[seg_idx] = phones;
            }
        }
        reassign_boundary_phonemes(model, detected_lang_idx, &mut segments, &mut by_seg);
        log_stage(
            "lyrics",
            lyrics_start,
            &format!("intervals={} notes={live_count}", collapsed_intervals.len()),
        );
        Some(by_seg)
    } else {
        None
    };

    let notes_start = Instant::now();
    let (notes, note_segments) = segments_to_notes(
        &segments,
        final_5ms,
        dt_5ms,
        start_offset,
        options,
        phone_lists.as_deref(),
    );
    if notes.is_empty() {
        return Err("No valid notes could be extracted from the audio".into());
    }
    run.report(97.0, "Building output", notes.len(), Some(notes.clone()), true);

    let pitch_curve_cents = if options.transfer_pitch {
        build_pitch_curve_cents(
            &note_segments,
            &full_f0_midi[..final_5ms],
            &full_voiced_flag[..final_5ms],
            dt_5ms,
            start_offset,
        )
    } else {
        Vec::new()
    };
    log_stage(
        "build_output",
        notes_start,
        &format!("notes={} pitch_curve_points={}", notes.len(), pitch_curve_cents.len()),
    );

    let score = ExtractedScore {
        notes,
        pitch_curve_cents,
        detected_language,
    };
    run.report(
        100.0,
        "Finished",
        score.notes.len(),
        Some(score.notes.clone()),
        true,
    );
    Ok(score)
}

fn compute_chunk_acoustic(
    model: &Audio2ScoreModel,
    fft: &std::sync::Arc<dyn rustfft::Fft<f32>>,
    win: &[f32],
    pcm: &[f32],
    spec: &ChunkSpec,
    f0_midi: &[f32],
) -> Result<ChunkAcoustic, String> {
    let win_frames = spec.win_end - spec.win_start;
    let bins = model.stft_fft_size / 2 + 1;
    let mut powers = vec![0.0_f32; win_frames * bins];
    compute_power_spectra(model, fft, win, pcm, spec.win_start, &mut powers);
    let mut mel_raw = vec![0.0_f32; win_frames * 72];
    model.project_mel_batch(&powers, &mut mel_raw, win_frames)?;
    drop(powers);
    let mut feats = vec![0.0_f32; win_frames * 72];
    feats
        .par_chunks_mut(72)
        .enumerate()
        .for_each(|(idx, out)| {
            let mel = &mel_raw[idx * 72..(idx + 1) * 72];
            for b in 0..71 {
                out[b] = (mel[b].max(0.0) + 1.0e-5_f32).ln();
            }
            out[71] = f0_midi[spec.win_start + idx];
        });

    let ac = model.forward_acoustic(&feats)?;
    let trim_left = spec.core_start - spec.win_start;
    let keep_end = (trim_left + (spec.core_end - spec.core_start)).min(ac.frames_5ms);
    if keep_end <= trim_left {
        return Ok(ChunkAcoustic {
            hidden: Vec::new(),
            mean_mel: Vec::new(),
            onset: Vec::new(),
            slur: Vec::new(),
            voicing: Vec::new(),
            lang: Vec::new(),
        });
    }
    Ok(ChunkAcoustic {
        hidden: ac.hidden[trim_left * 256..keep_end * 256].to_vec(),
        mean_mel: ac.mean_mel_5ms[trim_left..keep_end].to_vec(),
        onset: ac.onset_prob[trim_left..keep_end].to_vec(),
        slur: ac.slur_prob[trim_left..keep_end].to_vec(),
        voicing: ac.voicing_prob[trim_left..keep_end].to_vec(),
        lang: ac.lang_logits[trim_left * 5..keep_end * 5].to_vec(),
    })
}

fn normalize_full_audio(pcm: &mut [f32]) {
    let peak = pcm.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
    let gain = 0.1_f32 / (peak + 0.005_f32);
    for s in pcm {
        *s *= gain;
    }
}

fn resample_to_8k_nuttall4(pcm_48k: &[f32]) -> Vec<f32> {
    const FACTOR: usize = 6;
    const HALF_TAPS: isize = 36;
    const NUTTALL: [f64; 4] = [0.338946, 0.481973, 0.161054, 0.018027];

    let mut kernel = Vec::with_capacity((HALF_TAPS * 2 + 1) as usize);
    let len_f = (HALF_TAPS * 2 + 1) as f64;
    let cutoff = 1.0_f64 / FACTOR as f64;
    let mut sum = 0.0_f64;
    for n in -HALF_TAPS..=HALF_TAPS {
        let nf = n as f64;
        let sinc = if n == 0 {
            cutoff
        } else {
            (std::f64::consts::PI * cutoff * nf).sin() / (std::f64::consts::PI * nf)
        };
        let u = (n + HALF_TAPS) as f64 / (len_f - 1.0);
        let win = NUTTALL[0]
            - NUTTALL[1] * (2.0 * std::f64::consts::PI * u).cos()
            + NUTTALL[2] * (4.0 * std::f64::consts::PI * u).cos()
            - NUTTALL[3] * (6.0 * std::f64::consts::PI * u).cos();
        let w = sinc * win;
        kernel.push(w as f32);
        sum += w;
    }
    let inv_sum = 1.0_f32 / sum as f32;
    for k in &mut kernel {
        *k *= inv_sum;
    }

    let out_len = pcm_48k.len().div_ceil(FACTOR);
    let n_in = pcm_48k.len() as isize;
    (0..out_len)
        .into_par_iter()
        .map(|i| {
            let center = (i * FACTOR) as isize;
            let mut acc = 0.0_f32;
            for (k_idx, &coef) in kernel.iter().enumerate() {
                let src = center + (k_idx as isize - HALF_TAPS);
                if src >= 0 && src < n_in {
                    acc += pcm_48k[src as usize] * coef;
                }
            }
            acc
        })
        .collect()
}

/// Estimates 5ms F0 in MIDI and raw voiced flags using `8000 Hz` / `hop = 40` / `128`-bin pYIN
/// (`40..1000 Hz`), followed by `< 10` frame island removal, `[60, 1000)` Hz clamping, and Hz gap-filling.
/// Per-frame pYIN observation probabilities (voiced pitch histogram and unvoiced probability).
struct PyinFrameObs {
    voiced: [f64; PYIN_BINS],
    hz_sum: [f64; PYIN_BINS],
    hz_w: [f64; PYIN_BINS],
    unvoiced: f64,
}

const PYIN_FMIN: f64 = 40.0;
const PYIN_FMAX: f64 = 1000.0;
const PYIN_MIN_LAG: usize = 8;
const PYIN_MAX_LAG: usize = 200;
const PYIN_YIN_WIN: usize = 256;
const PYIN_THRESH: usize = 36;

fn pyin_frame_obs(
    pcm_8k: &[f32],
    frame: usize,
    th_vals: &[f64; PYIN_THRESH],
    beta_w: &[f64; PYIN_THRESH],
    log_span: f64,
) -> PyinFrameObs {
    let mut obs = PyinFrameObs {
        voiced: [1.0e-12_f64; PYIN_BINS],
        hz_sum: [0.0_f64; PYIN_BINS],
        hz_w: [0.0_f64; PYIN_BINS],
        unvoiced: 1.0,
    };
    let center = (frame * PYIN_HOP + PYIN_HOP / 2) as isize;
    let win_start = center - ((PYIN_YIN_WIN + PYIN_MAX_LAG) / 2) as isize;
    let mut window = [0.0_f64; PYIN_YIN_WIN + PYIN_MAX_LAG];
    let n_in = pcm_8k.len() as isize;
    for (j, slot) in window.iter_mut().enumerate() {
        let idx = win_start + j as isize;
        if idx >= 0 && idx < n_in {
            *slot = pcm_8k[idx as usize] as f64;
        }
    }
    let mut energy = 0.0_f64;
    for &s in &window[..PYIN_YIN_WIN] {
        energy += s * s;
    }
    if energy < 1.0e-8 {
        obs.unvoiced = 1.0;
        return obs;
    }

    let mut diff = [0.0_f64; PYIN_MAX_LAG + 1];
    let mut running = 0.0_f64;
    let head = &window[..PYIN_YIN_WIN];
    for tau in 1..=PYIN_MAX_LAG {
        let mut d = 0.0_f64;
        for (x, y) in head.iter().zip(&window[tau..tau + PYIN_YIN_WIN]) {
            let delta = *x - *y;
            d += delta * delta;
        }
        running += d;
        diff[tau] = if running > 0.0 {
            d * tau as f64 / running
        } else {
            1.0
        };
    }

    let mut minima: Vec<(f64, f64)> = Vec::with_capacity(8);
    for tau in PYIN_MIN_LAG..PYIN_MAX_LAG {
        if diff[tau] < diff[tau - 1] && diff[tau] <= diff[tau + 1] {
            let y0 = diff[tau - 1];
            let y1 = diff[tau];
            let y2 = diff[tau + 1];
            let denom = 2.0 * (y0 - 2.0 * y1 + y2);
            let offset = if denom > 1.0e-9 {
                ((y0 - y2) / denom).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            let hz = PYIN_RATE as f64 / (tau as f64 + offset);
            if (PYIN_FMIN..=PYIN_FMAX).contains(&hz) {
                minima.push((diff[tau], hz));
            }
        }
    }
    if minima.is_empty() {
        return obs;
    }

    let mut unvoiced_p = 0.0_f64;
    for k in 0..PYIN_THRESH {
        let th = th_vals[k];
        let wk = beta_w[k];
        let n_pass = minima.iter().filter(|&&(val, _)| val < th).count();
        if n_pass == 0 {
            unvoiced_p += wk;
            continue;
        }
        let first_share = if n_pass == 1 { wk } else { 0.99 * wk };
        let rest_share = if n_pass > 1 {
            0.01 * wk / (n_pass - 1) as f64
        } else {
            0.0
        };
        let mut assigned_first = false;
        for &(val, hz) in &minima {
            if val >= th {
                continue;
            }
            let weight = if !assigned_first {
                assigned_first = true;
                first_share
            } else {
                rest_share
            };
            let b_float = (PYIN_BINS - 1) as f64 * (hz / PYIN_FMIN).ln() / log_span;
            let b_idx = b_float.round().clamp(0.0, (PYIN_BINS - 1) as f64) as usize;
            obs.voiced[b_idx] += weight;
            obs.hz_sum[b_idx] += weight * hz;
            obs.hz_w[b_idx] += weight;
        }
    }
    obs.unvoiced = unvoiced_p.max(1.0e-6);
    obs
}

/// Estimates 5ms F0 in MIDI and raw voiced flags using `8000 Hz` / `hop = 40` / `128`-bin pYIN
/// (`40..1000 Hz`), followed by `< 10` frame island removal, `[60, 1000)` Hz clamping, and Hz gap-filling.
#[cfg(test)]
fn estimate_f0_pyin_5ms(pcm_48k: &[f32], frames: usize) -> (Vec<f32>, Vec<bool>) {
    estimate_f0_pyin_5ms_with(pcm_48k, frames, None, None)
        .unwrap_or_else(|_| (vec![60.0; frames], vec![false; frames]))
}

fn estimate_f0_pyin_5ms_with(
    pcm_48k: &[f32],
    frames: usize,
    cancel: Option<&AtomicBool>,
    progress: Option<&(dyn Fn(f32) + Sync)>,
) -> Result<(Vec<f32>, Vec<bool>), String> {
    if frames == 0 {
        return Ok((Vec::new(), Vec::new()));
    }
    let pcm_8k = resample_to_8k_nuttall4(pcm_48k);
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(CANCELLED_MESSAGE.into());
    }
    let mut beta_w = [0.0_f64; PYIN_THRESH];
    let mut th_vals = [0.0_f64; PYIN_THRESH];
    let mut b_sum = 0.0_f64;
    for k in 0..PYIN_THRESH {
        let th = (k + 1) as f64 * (0.9 / PYIN_THRESH as f64);
        let w = th * (1.0 - th).powi(17);
        th_vals[k] = th;
        beta_w[k] = w;
        b_sum += w;
    }
    for w in &mut beta_w {
        *w /= b_sum;
    }
    let log_span = (PYIN_FMAX / PYIN_FMIN).ln();

    let done_frames = std::sync::atomic::AtomicUsize::new(0);
    let observed: Vec<Option<PyinFrameObs>> = (0..frames)
        .into_par_iter()
        .map(|f| {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return None;
            }
            let obs = pyin_frame_obs(&pcm_8k, f, &th_vals, &beta_w, log_span);
            let done = done_frames.fetch_add(1, Ordering::Relaxed) + 1;
            if (done % 128 == 0 || done == frames)
                && let Some(callback) = progress
            {
                callback(0.85 * done as f32 / frames as f32);
            }
            Some(obs)
        })
        .collect();
    let obs: Vec<PyinFrameObs> = observed
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| CANCELLED_MESSAGE.to_string())?;

    const STATES: usize = PYIN_BINS * 2;
    const SIGMA_BINS: f64 = 2.0;
    const MAX_STEP: isize = 12;
    let stay_log = 0.99_f64.ln();
    let switch_log = 0.01_f64.ln();
    let unvoiced_self = 0.99_f64.ln();
    let unvoiced_to_voiced = 0.01_f64.ln();
    let mut gauss_log = [0.0_f64; (MAX_STEP * 2 + 1) as usize];
    let mut g_vals = [0.0_f64; (MAX_STEP * 2 + 1) as usize];
    let mut g_sum = 0.0_f64;
    for d in -MAX_STEP..=MAX_STEP {
        let v = (-0.5 * (d as f64 / SIGMA_BINS).powi(2)).exp();
        g_vals[(d + MAX_STEP) as usize] = v;
        g_sum += v;
    }
    for (dst, &v) in gauss_log.iter_mut().zip(g_vals.iter()) {
        *dst = (v / g_sum).ln();
    }

    let mut back = vec![vec![0u16; STATES]; frames];
    let mut prev = vec![0.0_f64; STATES];
    let mut curr = vec![f64::NEG_INFINITY; STATES];

    let init_log = (0.5 / PYIN_BINS as f64).ln();
    for b in 0..PYIN_BINS {
        prev[b] = init_log + obs[0].voiced[b].ln();
        prev[PYIN_BINS + b] = init_log + (obs[0].unvoiced / PYIN_BINS as f64).ln();
    }

    for f in 1..frames {
        if f % 512 == 0 {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return Err(CANCELLED_MESSAGE.into());
            }
            if let Some(callback) = progress {
                callback(0.85 + 0.15 * f as f32 / frames as f32);
            }
        }
        curr.fill(f64::NEG_INFINITY);
        let u_emit = (obs[f].unvoiced / PYIN_BINS as f64).ln();
        for b in 0..PYIN_BINS {
            let v_emit = obs[f].voiced[b].ln();
            let lo = (b as isize - MAX_STEP).max(0) as usize;
            let hi = (b as isize + MAX_STEP).min(PYIN_BINS as isize - 1) as usize;
            let mut best_v = f64::NEG_INFINITY;
            let mut best_vp = 0usize;
            let mut best_u = f64::NEG_INFINITY;
            let mut best_up = PYIN_BINS;

            for pb in lo..=hi {
                let gl = gauss_log[(b as isize - pb as isize + MAX_STEP) as usize];
                let cand_vv = prev[pb] + stay_log + gl;
                if cand_vv > best_v {
                    best_v = cand_vv;
                    best_vp = pb;
                }
                let cand_uv = prev[PYIN_BINS + pb] + unvoiced_to_voiced + gl;
                if cand_uv > best_v {
                    best_v = cand_uv;
                    best_vp = PYIN_BINS + pb;
                }
                let cand_uu = prev[PYIN_BINS + pb] + unvoiced_self + gl;
                if cand_uu > best_u {
                    best_u = cand_uu;
                    best_up = PYIN_BINS + pb;
                }
                let cand_vu = prev[pb] + switch_log + gl;
                if cand_vu > best_u {
                    best_u = cand_vu;
                    best_up = pb;
                }
            }
            curr[b] = best_v + v_emit;
            back[f][b] = best_vp as u16;
            curr[PYIN_BINS + b] = best_u + u_emit;
            back[f][PYIN_BINS + b] = best_up as u16;
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    let mut path = vec![0usize; frames];
    path[frames - 1] = prev
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(PYIN_BINS);
    for f in (1..frames).rev() {
        path[f - 1] = back[f][path[f]] as usize;
    }

    let mut raw_hz = vec![0.0_f32; frames];
    for (f, &state) in path.iter().enumerate() {
        if state < PYIN_BINS {
            let hz = if obs[f].hz_w[state] > 0.0 {
                obs[f].hz_sum[state] / obs[f].hz_w[state]
            } else {
                PYIN_FMIN * (state as f64 / (PYIN_BINS - 1) as f64 * log_span).exp()
            };
            if (60.0..1000.0).contains(&hz) {
                raw_hz[f] = hz as f32;
            }
        }
    }

    let mut i = 0usize;
    while i < frames {
        if raw_hz[i] > 0.0 {
            let start = i;
            while i < frames && raw_hz[i] > 0.0 {
                i += 1;
            }
            if i - start < 10 {
                raw_hz[start..i].fill(0.0);
            }
        } else {
            i += 1;
        }
    }

    let voiced_flag: Vec<bool> = raw_hz.iter().map(|&h| h > 0.0).collect();
    let (v_sum, v_cnt) = raw_hz
        .iter()
        .filter(|&&h| h > 0.0)
        .fold((0.0_f64, 0usize), |(s, c), &h| (s + h as f64, c + 1));
    let mean_voiced_hz = if v_cnt > 0 {
        (v_sum / v_cnt as f64) as f32
    } else {
        262.0_f32
    };

    let mut hz = vec![mean_voiced_hz; frames];
    let mut next_voiced = mean_voiced_hz;
    for f in (0..frames).rev() {
        if voiced_flag[f] {
            next_voiced = raw_hz[f];
            hz[f] = raw_hz[f];
        } else {
            hz[f] = next_voiced;
        }
    }
    for _ in 0..5 {
        for f in 1..frames {
            if !voiced_flag[f] {
                hz[f] = (0.05 * hz[f] as f64 + 0.95 * hz[f - 1] as f64) as f32;
            }
        }
        for f in (0..frames.saturating_sub(1)).rev() {
            if !voiced_flag[f] {
                hz[f] = (0.05 * hz[f] as f64 + 0.95 * hz[f + 1] as f64) as f32;
            }
        }
    }

    let midi = hz
        .into_iter()
        .map(|h| 69.0_f32 + 12.0 * (h / 440.0).log2())
        .collect();
    Ok((midi, voiced_flag))
}

/// Computes the 513-bin power spectra of all frames in a chunk on all CPU cores.
fn compute_power_spectra(
    model: &Audio2ScoreModel,
    fft: &std::sync::Arc<dyn rustfft::Fft<f32>>,
    win: &[f32],
    pcm: &[f32],
    start_frame_5ms: usize,
    out_power: &mut [f32],
) {
    let n = model.stft_fft_size;
    let win_len = win.len();
    let fft_offset = n.saturating_sub(win_len) / 2;
    let pad_left = model.stft_pad_left as isize;
    let bins = n / 2 + 1; // 513
    let hop = model.stft_hop_size;
    let n_pcm = pcm.len() as isize;
    out_power
        .par_chunks_mut(bins)
        .enumerate()
        .for_each_init(
            || vec![Complex::new(0.0_f32, 0.0); n],
            |buf, (f_idx, dst)| {
                let base = ((start_frame_5ms + f_idx) * hop) as isize - pad_left;
                buf.fill(Complex::new(0.0_f32, 0.0));
                for (i, &w) in win.iter().enumerate() {
                    let src = base + i as isize;
                    if src >= 0 && src < n_pcm {
                        buf[fft_offset + i] = Complex::new(pcm[src as usize] * w, 0.0);
                    }
                }
                fft.process(buf);
                for (k, out) in dst.iter_mut().enumerate() {
                    *out = buf[k].re * buf[k].re + buf[k].im * buf[k].im;
                }
            },
        );
}

fn detect_language_index(lang_probs: &[f32], voicing: &[f32], frames: usize) -> usize {
    let mut accum = [0.0_f64; 5];
    let mut weight_sum = 0.0_f64;
    for (f, &v) in voicing.iter().enumerate().take(frames) {
        let w = v as f64;
        for l in 0..5 {
            accum[l] += lang_probs[f * 5 + l] as f64 * w;
        }
        weight_sum += w;
    }
    if weight_sum <= 0.0 {
        return 0;
    }
    accum
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn segment_notes(
    onset: &[f32],
    slur: &[f32],
    voicing: &[f32],
    onset_thresh: f64,
    voicing_thresh: f64,
) -> Vec<RawSegment> {
    let n = onset.len();
    if n < 3 {
        return Vec::new();
    }
    let r = 20usize; // Default local-maximum peak radius (20 * 5ms = 100ms).
    let mut peaks = Vec::new();
    for t in 1..(n - 1) {
        let v = onset[t];
        if (v as f64) >= onset_thresh && onset[t - 1] <= v && onset[t + 1] <= v {
            let lo = t.saturating_sub(r);
            let hi = (t + r + 1).min(n - 1);
            if (lo..=hi).all(|k| onset[k] <= v) {
                peaks.push(t);
            }
        }
    }

    let make_voiced = |s: usize, e: usize| -> RawSegment {
        let lo = s.saturating_sub(4);
        let hi = (s + 4).min(n - 1);
        let mut s_onset = 0.0_f64;
        let mut s_slur = 0.0_f64;
        for k in lo..=hi {
            s_onset += onset[k] as f64;
            s_slur += slur[k] as f64;
        }
        let kind = if s_slur > s_onset * 0.5 { 2 } else { 1 };
        let lo_v = s.min(n);
        let hi_v = e.min(n);
        let strength = if hi_v > lo_v {
            (voicing[lo_v..hi_v].iter().map(|&v| v as f64).sum::<f64>() / (hi_v - lo_v) as f64) as f32
        } else {
            0.0_f32
        };
        RawSegment {
            kind,
            start_5ms: s,
            end_5ms: e,
            midi_pitch: 60.0,
            strength,
        }
    };

    let mut out = Vec::new();
    let mut active = false;
    let mut silence_start = 0usize;
    let mut note_start = 0usize;
    let mut peak_idx = 0usize;

    for frame in 0..n {
        while peak_idx < peaks.len() && peaks[peak_idx] < frame {
            peak_idx += 1;
        }
        let is_peak = peak_idx < peaks.len() && peaks[peak_idx] == frame;
        if !active {
            if is_peak {
                out.push(RawSegment {
                    kind: 0,
                    start_5ms: silence_start,
                    end_5ms: frame,
                    midi_pitch: 60.0,
                    strength: 0.0,
                });
                active = true;
                note_start = frame;
            } else if frame > silence_start + 2 * r {
                let start = frame - r;
                if (start..frame).all(|k| (voicing[k] as f64) >= voicing_thresh) {
                    out.push(RawSegment {
                        kind: 0,
                        start_5ms: silence_start,
                        end_5ms: start,
                        midi_pitch: 60.0,
                        strength: 0.0,
                    });
                    active = true;
                    note_start = start;
                }
            }
        } else if is_peak {
            out.push(make_voiced(note_start, frame));
            note_start = frame;
        } else if frame > note_start + 2 * r {
            let end = frame - r;
            if (end..frame).all(|k| (voicing[k] as f64) <= voicing_thresh) {
                out.push(make_voiced(note_start, end));
                active = false;
                silence_start = end;
            }
        }
    }
    if active && n > note_start {
        out.push(make_voiced(note_start, n));
    }
    out
}

fn is_onset_kind(kind: u8) -> bool {
    matches!(kind, 1 | 3)
}

/// Detail ratio 0..=100 to the acoustic syllable-split threshold. Values at or
/// below 20 never split on acoustic cues; 100 uses the smallest evidence.
fn syllable_split_threshold(detail: i32) -> f32 {
    let d = detail.clamp(0, 100) as f32 / 100.0;
    if d <= 0.20 {
        return 2.0;
    }
    let t = (d - 0.20) / 0.80;
    0.95 - 0.70 * t
}

/// Per-5ms-frame syllable boundary evidence from the audio itself, in `0..=1`.
/// Combines an energy dip (closure/breath between syllables), a spectral shape
/// change (vowel-to-vowel or vowel-to-consonant transition) and a high-band
/// consonant burst. This catches repeated-pitch syllables that the model onset
/// head misses.
fn compute_syllable_split_scores(pcm: &[f32], frames: usize, hop: usize) -> Vec<f32> {
    if frames == 0 || hop == 0 {
        return Vec::new();
    }
    const WIN: usize = 512;
    const BANDS: usize = 16;
    let hop = hop.max(1);
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(WIN);
    let mut hann = vec![0.0_f32; WIN];
    for (i, w) in hann.iter_mut().enumerate() {
        *w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (WIN - 1) as f32).cos();
    }
    // 16 log-spaced bands from 100 Hz to 6 kHz.
    let mut bin_band = vec![usize::MAX; WIN / 2];
    for b in 0..BANDS {
        let lo_hz = 100.0 * 60.0_f32.powf(b as f32 / BANDS as f32);
        let hi_hz = 100.0 * 60.0_f32.powf((b + 1) as f32 / BANDS as f32);
        let lo = ((lo_hz * WIN as f32 / 48_000.0).ceil() as usize).max(1);
        let hi = ((hi_hz * WIN as f32 / 48_000.0).ceil() as usize).min(WIN / 2);
        for slot in &mut bin_band[lo..hi] {
            *slot = b;
        }
    }
    let mut energy = vec![0.0_f32; frames];
    let mut hf_ratio = vec![0.0_f32; frames];
    let mut shapes = vec![[0.0_f32; BANDS]; frames];
    let mut buf = vec![Complex::new(0.0_f32, 0.0); WIN];
    let n_in = pcm.len() as isize;
    for f in 0..frames {
        buf.fill(Complex::new(0.0, 0.0));
        let center = (f * hop + hop / 2) as isize;
        let start = center - (WIN / 2) as isize;
        let mut frame_energy = 0.0_f32;
        for i in 0..WIN {
            let idx = start + i as isize;
            let s = if idx >= 0 && idx < n_in {
                pcm[idx as usize]
            } else {
                0.0
            };
            // Hann-weighted energy: taper makes the level independent of
            // where the window cuts the pitch period (no ~50 ms ripple).
            let w = hann[i];
            frame_energy += s * s * w * w;
            buf[i] = Complex::new(s * w, 0.0);
        }
        energy[f] = (frame_energy / WIN as f32 + 1.0e-9).ln();
        fft.process(&mut buf);
        let mut band_power = [0.0_f32; BANDS];
        let mut total = 0.0_f32;
        let mut high = 0.0_f32;
        for k in 1..WIN / 2 {
            let p = buf[k].re * buf[k].re + buf[k].im * buf[k].im;
            let hz = k as f32 * 48_000.0 / WIN as f32;
            if hz < 80.0 {
                continue;
            }
            total += p;
            if hz >= 2500.0 {
                high += p;
            }
            let b = bin_band[k];
            if b < BANDS {
                band_power[b] += p;
            }
        }
        hf_ratio[f] = high / (total + 1.0e-9);
        let inv = 1.0 / (total + 1.0e-9);
        for b in 0..BANDS {
            shapes[f][b] = band_power[b] * inv;
        }
    }
    // Smooth spectral shape across adjacent bands to reject FFT scalloping.
    let raw_shapes = shapes;
    let mut shapes = vec![[0.0_f32; BANDS]; frames];
    for f in 0..frames {
        for b in 0..BANDS {
            let lo = b.saturating_sub(1);
            let hi = (b + 1).min(BANDS - 1);
            let mut sum = 0.0_f32;
            for v in &raw_shapes[f][lo..=hi] {
                sum += *v;
            }
            shapes[f][b] = sum / (hi - lo + 1) as f32;
        }
    }
    let raw_hf = hf_ratio;
    let mut hf_ratio = vec![0.0_f32; frames];
    for f in 0..frames {
        let lo = f.saturating_sub(1);
        let hi = (f + 1).min(frames - 1);
        hf_ratio[f] = raw_hf[lo..=hi].iter().sum::<f32>() / (hi - lo + 1) as f32;
    }
    // Smooth energy over 45 ms: removes the residual ~50 ms window-alignment
    // ripple of steady tones while keeping real closures (>= 40 ms) deep.
    let raw_energy = energy;
    let mut energy = vec![0.0_f32; frames];
    for f in 0..frames {
        let lo = f.saturating_sub(4);
        let hi = (f + 4).min(frames - 1);
        energy[f] = raw_energy[lo..=hi].iter().sum::<f32>() / (hi - lo + 1) as f32;
    }
    let mut scores = vec![0.0_f32; frames];
    let energy_radius = 10usize; // 50 ms each side
    // 50 ms each side averages out periodic window-alignment wobble (~1 pitch period group).
    let shape_radius = 10usize;
    let hf_radius = 12usize;
    for t in 0..frames {
        // 1. Energy dip: frame energy below the local peaks on both sides.
        let lo_l = t.saturating_sub(energy_radius);
        let hi_l = t.saturating_sub(1);
        let lo_r = (t + 1).min(frames - 1);
        let hi_r = (t + energy_radius).min(frames - 1);
        let left_max = if t > 0 {
            energy[lo_l..=hi_l].iter().copied().fold(f32::NEG_INFINITY, f32::max)
        } else {
            energy[t]
        };
        let right_max = if t + 1 < frames {
            energy[lo_r..=hi_r].iter().copied().fold(f32::NEG_INFINITY, f32::max)
        } else {
            energy[t]
        };
        let valley = left_max.min(right_max) - energy[t];
        let dip = (valley / 0.8).clamp(0.0, 1.0);

        // 2. Spectral shape change across the boundary (0..1 L1 distance),
        // used only when both sides are audible (vowel-to-vowel / consonant).
        let mut flux = 0.0_f32;
        if t >= shape_radius && t + shape_radius < frames {
            let mut left = [0.0_f32; BANDS];
            let mut right = [0.0_f32; BANDS];
            let mut left_e = 0.0_f32;
            let mut right_e = 0.0_f32;
            for j in (t - shape_radius)..t {
                left_e += energy[j];
                for b in 0..BANDS {
                    left[b] += shapes[j][b];
                }
            }
            for j in (t + 1)..=(t + shape_radius) {
                right_e += energy[j];
                for b in 0..BANDS {
                    right[b] += shapes[j][b];
                }
            }
            let inv = 1.0 / shape_radius as f32;
            let level_diff = ((left_e - right_e) * inv).abs();
            if level_diff < 1.5 {
                let mut l1 = 0.0_f32;
                for b in 0..BANDS {
                    l1 += (left[b] * inv - right[b] * inv).abs();
                }
                flux = (0.5 * l1).clamp(0.0, 1.0);
            }
        }
        let flux_score = (flux / 0.75).clamp(0.0, 1.0);

        // 3. High-band consonant burst around the boundary: a short peak
        // relative to both surrounding 60 ms edges.
        let mut burst = 0.0_f32;
        let center_lo = t.saturating_sub(2);
        let center_hi = (t + 2).min(frames - 1);
        let local_hf = hf_ratio[center_lo..=center_hi]
            .iter()
            .copied()
            .fold(0.0_f32, f32::max);
        let edge_lo = t.saturating_sub(hf_radius);
        let left_end = t.saturating_sub(3).min(frames - 1);
        let right_start = (t + 3).min(frames - 1);
        let edge_hi = (t + hf_radius).min(frames - 1);
        let left_avg = if left_end >= edge_lo && t >= 3 {
            Some(hf_ratio[edge_lo..=left_end].iter().sum::<f32>() / (left_end - edge_lo + 1) as f32)
        } else {
            None
        };
        let right_avg = if right_start <= edge_hi && t + 3 < frames {
            Some(hf_ratio[right_start..=edge_hi].iter().sum::<f32>() / (edge_hi - right_start + 1) as f32)
        } else {
            None
        };
        let baseline = match (left_avg, right_avg) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        if let Some(base) = baseline {
            burst = ((local_hf - base) / 0.25).clamp(0.0, 1.0);
        }

        scores[t] = dip.max(flux_score).max(burst * 0.8);
    }
    scores
}

/// Splits voiced segments at acoustic syllable boundaries allowed by `detail`.
/// Each new right-hand piece gets kind 3 so later cleanup cannot merge it back.
/// Returns the number of added notes.
fn apply_syllable_splits(
    segments: &mut Vec<RawSegment>,
    scores: &[f32],
    detail: i32,
    min_note_frames: usize,
) -> usize {
    let threshold = syllable_split_threshold(detail);
    if threshold > 1.0 || scores.len() < 3 {
        return 0;
    }
    let min_note_frames = min_note_frames.max(1);
    let min_sep = min_note_frames.max(6);
    let right_limit = scores.len();
    let mut out = Vec::with_capacity(segments.len());
    let mut added = 0usize;
    for seg in segments.iter().copied() {
        if seg.kind == 0 || seg.end_5ms <= seg.start_5ms {
            out.push(seg);
            continue;
        }
        let s = seg.start_5ms;
        let e = seg.end_5ms.min(right_limit);
        if e <= s + 2 * min_note_frames {
            out.push(seg);
            continue;
        }
        let lo = s + min_note_frames;
        let hi = e.saturating_sub(min_note_frames);
        let mut cuts: Vec<(usize, f32)> = Vec::new();
        let mut t = lo;
        while t < hi {
            let v = scores[t];
            if v < threshold {
                t += 1;
                continue;
            }
            // Find the top of the plateau/peak and keep a strict local maximum.
            let mut end = t;
            while end + 1 < hi && scores[end + 1] == v {
                end += 1;
            }
            let left_ok = t > 0 && scores[t - 1] < v;
            let right_ok = end + 1 < right_limit && scores[end + 1] < v;
            if left_ok && right_ok {
                cuts.push(((t + end) / 2, v));
            }
            t = end + 1;
        }
        if cuts.is_empty() {
            out.push(seg);
            continue;
        }
        cuts.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut chosen: Vec<usize> = Vec::new();
        for (cut, _) in cuts {
            if chosen.iter().all(|&c| c.abs_diff(cut) >= min_sep) {
                chosen.push(cut);
            }
        }
        chosen.sort_unstable();
        if chosen.is_empty() {
            out.push(seg);
            continue;
        }
        let mut bounds = Vec::with_capacity(chosen.len() + 2);
        bounds.push(s);
        bounds.extend(chosen);
        bounds.push(e);
        for (i, pair) in bounds.windows(2).enumerate() {
            let mut piece = seg;
            piece.start_5ms = pair[0];
            piece.end_5ms = pair[1];
            if i > 0 {
                piece.kind = 3;
                added += 1;
            }
            out.push(piece);
        }
    }
    *segments = out;
    added
}

fn refine_segment_pitches_streaming(
    model: &Audio2ScoreModel,
    segments: &mut [RawSegment],
    f0_midi_5ms: &[f32],
    voiced_flag: &[bool],
    mean_mel_5ms: &[f32],
    robust: bool,
    run: &ExtractRun<'_>,
    dt_5ms: f64,
    start_offset: f64,
    final_5ms: usize,
    options: &ExtractNotesOptions,
) -> Result<(), String> {
    let norm = model.note_std_normalizer()?;
    let n5 = f0_midi_5ms.len();
    let mut f0_norm_5ms = vec![0.0_f32; n5];
    let mut global_sum = 0.0_f64;
    let mut global_cnt = 0usize;
    for f in 0..n5 {
        let fn_v = norm
            .normalize_scalar(2, f0_midi_5ms[f])
            .map_err(|e| format!("F0 normalization failed: {e}"))?;
        f0_norm_5ms[f] = fn_v;
        if voiced_flag[f] {
            global_sum += fn_v as f64;
            global_cnt += 1;
        }
    }
    let global_mean_norm = if global_cnt > 0 {
        (global_sum / global_cnt as f64) as f32
    } else {
        0.0_f32
    };
    let total = segments.len();
    if total == 0 {
        return Ok(());
    }
    let chunk_size = (rayon::current_num_threads() * 4).max(8);
    let mut done = 0usize;
    while done < total {
        if run.cancelled() {
            return Err(CANCELLED_MESSAGE.into());
        }
        let end = (done + chunk_size).min(total);
        segments[done..end].par_iter_mut().try_for_each(|seg| {
            refine_one_segment(
                model,
                norm,
                seg,
                &f0_norm_5ms,
                voiced_flag,
                mean_mel_5ms,
                global_mean_norm,
                robust,
            )
        })?;
        done = end;
        let (partial, _) = segments_to_notes(
            &segments[..done],
            final_5ms,
            dt_5ms,
            start_offset,
            options,
            None,
        );
        run.report(
            72.0 + 14.0 * done as f32 / total as f32,
            "Refining notes",
            partial.len(),
            Some(partial),
            false,
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn refine_one_segment(
    model: &Audio2ScoreModel,
    norm: &crate::synthesis::inference::ops::standard_normalizer::StandardNormalizer,
    seg: &mut RawSegment,
    f0_norm_5ms: &[f32],
    voiced_flag: &[bool],
    mean_mel_5ms: &[f32],
    global_mean_norm: f32,
    robust: bool,
) -> Result<(), String> {
    let n5 = f0_norm_5ms.len();
    let s5 = seg.start_5ms.min(n5);
    let e5 = seg.end_5ms.min(n5);
    if e5 <= s5 {
        return Ok(());
    }
    let len5 = e5 - s5;
    let dur_sec = len5 as f64 * 0.005;
    let raw_ctx = [
        if seg.kind == 0 { 1.0_f32 } else { 0.0_f32 },
        if seg.kind == 2 { 1.0_f32 } else { 0.0_f32 },
        0.0_f32,
        (dur_sec.max(0.0) + 0.001).ln() as f32,
    ];
    let mut norm_ctx = [0.0_f32; 4];
    norm.normalize(&raw_ctx, &mut norm_ctx)
        .map_err(|e| format!("Note feature normalization failed: {e}"))?;

    let mut feat10 = vec![0.0_f32; len5 * 10];
    let mut feat2 = vec![0.0_f32; len5 * 2];

    for idx in 0..len5 {
        let f = s5 + idx;
        let rel = if len5 == 1 {
            0.5_f32
        } else {
            idx as f32 / (len5 - 1) as f32
        };
        let centered = f0_norm_5ms[f] - global_mean_norm;
        let mel_m = mean_mel_5ms[f];
        let row10 = &mut feat10[idx * 10..(idx + 1) * 10];
        row10[0] = mel_m;
        row10[1] = norm_ctx[0];
        row10[2] = norm_ctx[1];
        row10[3] = norm_ctx[3];
        row10[4] = if voiced_flag[f] { 1.0_f32 } else { 0.0_f32 };
        row10[5] = centered;
        for b in 0..4 {
            let phase = (rel - (b as f32 - 1.0) / 4.0) * 2.0 * std::f32::consts::PI;
            row10[6 + b] = 0.5 * phase.cos() + 0.5;
        }
        feat2[idx * 2] = centered;
        feat2[idx * 2 + 1] = mel_m;
    }

    let (weights, offsets) = model.forward_pitch_refinement(&feat10, &feat2)?;
    let fallback_midi = norm
        .denormalize_scalar(2, global_mean_norm)
        .map_err(|e| format!("Pitch denormalization failed: {e}"))? as f64;
    let frames: Vec<(f64, f64)> = (0..len5)
        .map(|idx| -> Result<(f64, f64), String> {
            let w = weights[idx] as f64;
            let corrected = ((f0_norm_5ms[s5 + idx] - global_mean_norm) + offsets[idx]) as f64;
            let midi = norm
                .denormalize_scalar(2, (global_mean_norm as f64 + corrected) as f32)
                .map_err(|e| format!("Pitch denormalization failed: {e}"))? as f64;
            Ok((midi, w))
        })
        .collect::<Result<Vec<_>, String>>()?;
    seg.midi_pitch = if robust {
        robust_weighted_pitch(&frames)
    } else {
        let mut w_sum = 0.0_f64;
        let mut p_sum = 0.0_f64;
        for &(midi, w) in &frames {
            w_sum += w;
            p_sum += w * midi;
        }
        if w_sum > 0.0 {
            p_sum / w_sum
        } else {
            fallback_midi
        }
    };
    Ok(())
}

/// Robust note pitch: weighted mean, then a weighted mean of the frames within
/// 1.25 semitones of the estimate. Vibrato within that band stays unbiased
/// (symmetric vibrato averages to the note pitch); portamento glides and gross
/// outliers are dropped before quantization.
fn robust_weighted_pitch(frames: &[(f64, f64)]) -> f64 {
    if frames.is_empty() {
        return 60.0;
    }
    let mut w_sum = 0.0_f64;
    let mut p_sum = 0.0_f64;
    for &(midi, w) in frames {
        let w = w.max(0.0);
        w_sum += w;
        p_sum += w * midi;
    }
    let mut estimate = if w_sum > 0.0 {
        p_sum / w_sum
    } else {
        frames.iter().map(|&(midi, _)| midi).sum::<f64>() / frames.len() as f64
    };
    for _ in 0..2 {
        let mut w_sum = 0.0_f64;
        let mut p_sum = 0.0_f64;
        for &(midi, w) in frames {
            let w = w.max(0.0);
            if w > 0.0 && (midi - estimate).abs() <= 1.25 {
                w_sum += w;
                p_sum += w * midi;
            }
        }
        if w_sum <= 0.0 {
            break;
        }
        estimate = p_sum / w_sum;
    }
    estimate
}

#[derive(Clone, Copy)]
struct PostProcessParams {
    min_note_ms: f64,
    merge_gap_ms: f64,
    min_strength: f32,
    robust_pitch: bool,
    beam_width: usize,
    /// At high Detail, keep same-pitch model onset splits instead of merging them.
    keep_onset_splits: bool,
}

/// Scales a base threshold by Detail: `low` at 0, `mid` at 50 (old behaviour),
/// `high` at 100.
fn detail_scale(detail: i32, low: f64, mid: f64, high: f64) -> f64 {
    let d = detail.clamp(0, 100) as f64 / 100.0;
    if d <= 0.5 {
        low + (mid - low) * (d / 0.5)
    } else {
        mid + (high - mid) * ((d - 0.5) / 0.5)
    }
}

fn post_params(accuracy: ExtractAccuracy, detail: i32) -> PostProcessParams {
    let (min_note, merge_gap, strength, robust_pitch, beam_width) = match accuracy {
        ExtractAccuracy::Fast => (30.0, 20.0, 0.0, false, 10),
        ExtractAccuracy::Balanced => (45.0, 40.0, 0.30, true, 20),
        ExtractAccuracy::Accurate => (60.0, 60.0, 0.40, true, 40),
    };
    PostProcessParams {
        min_note_ms: min_note * detail_scale(detail, 2.0, 1.0, 0.4),
        merge_gap_ms: merge_gap * detail_scale(detail, 2.5, 1.0, 0.3),
        min_strength: (strength * detail_scale(detail, 1.3, 1.0, 0.5)) as f32,
        robust_pitch,
        beam_width,
        keep_onset_splits: detail >= 60,
    }
}

/// Cleans raw segments before quantization: drops weak blips, merges tiny fragments
/// into a same-pitch neighbour, and joins same-pitch notes across short gaps and
/// slur splits. Modified model weights are never involved.
fn post_process_segments(
    segments: &mut Vec<RawSegment>,
    params: PostProcessParams,
    quantized: bool,
    dt_5ms: f64,
) {
    if segments.is_empty() {
        return;
    }
    let dt_ms = dt_5ms * 1000.0;
    let mut units: Vec<RawSegment> = segments
        .iter()
        .copied()
        .filter(|seg| seg.kind != 0 && seg.end_5ms > seg.start_5ms)
        .collect();
    if units.is_empty() {
        segments.clear();
        return;
    }
    let same_pitch = |a: f64, b: f64| -> bool {
        if quantized {
            a.round() == b.round() || (a - b).abs() < 0.01
        } else {
            (a - b).abs() < 0.35
        }
    };
    let gap_ms = |a: &RawSegment, b: &RawSegment| -> f64 {
        b.start_5ms.saturating_sub(a.end_5ms) as f64 * dt_ms
    };

    // Pass 1: remove tiny fragments and weak blips, merging them into a neighbour
    // when it has the same pitch and the gap is short.
    let mut i = 0usize;
    while i < units.len() {
        let duration_ms = (units[i].end_5ms - units[i].start_5ms) as f64 * dt_ms;
        let weak = units[i].strength < params.min_strength
            && duration_ms < params.min_note_ms * 3.0;
        if duration_ms < params.min_note_ms || weak {
            if i > 0
                && gap_ms(&units[i - 1], &units[i]) <= params.merge_gap_ms
                && same_pitch(units[i - 1].midi_pitch, units[i].midi_pitch)
            {
                let end = units[i].end_5ms;
                let strength = units[i - 1].strength.max(units[i].strength);
                let prev = &mut units[i - 1];
                prev.end_5ms = prev.end_5ms.max(end);
                prev.strength = strength;
                units.remove(i);
                continue;
            }
            if i + 1 < units.len()
                && gap_ms(&units[i], &units[i + 1]) <= params.merge_gap_ms
                && same_pitch(units[i].midi_pitch, units[i + 1].midi_pitch)
            {
                let start = units[i].start_5ms;
                let strength = units[i + 1].strength.max(units[i].strength);
                let next = &mut units[i + 1];
                next.start_5ms = next.start_5ms.min(start);
                next.strength = strength;
                units.remove(i);
                continue;
            }
            units.remove(i);
            continue;
        }
        i += 1;
    }
    if units.is_empty() {
        segments.clear();
        return;
    }

    // Pass 2: join same-pitch notes across short pitch dips, breaths and slur splits.
    // Never join across a detected syllable split (kind 3). At high Detail, keep
    // same-pitch model onset notes apart as well; lower Detail merges them.
    let mut i = 1usize;
    while i < units.len() {
        let prev = &units[i - 1];
        let next = &units[i];
        let protected = next.kind == 3
            || (params.keep_onset_splits && prev.kind == 1 && next.kind == 1);
        if !protected
            && same_pitch(prev.midi_pitch, next.midi_pitch)
            && gap_ms(prev, next) <= params.merge_gap_ms
        {
            let end = units[i].end_5ms;
            let strength = units[i - 1].strength.max(units[i].strength);
            let prev = &mut units[i - 1];
            prev.end_5ms = prev.end_5ms.max(end);
            prev.strength = strength;
            units.remove(i);
        } else {
            i += 1;
        }
    }

    // Rebuild the segment list, keeping rest gaps for lyric boundary moves.
    let mut rebuilt = Vec::with_capacity(units.len() * 2);
    let mut cursor: Option<usize> = None;
    for unit in &units {
        if let Some(end) = cursor
            && unit.start_5ms > end
        {
            rebuilt.push(RawSegment {
                kind: 0,
                start_5ms: end,
                end_5ms: unit.start_5ms,
                midi_pitch: 60.0,
                strength: 0.0,
            });
        }
        rebuilt.push(*unit);
        cursor = Some(unit.end_5ms);
    }
    *segments = rebuilt;
}

fn segments_to_notes(
    segments: &[RawSegment],
    final_5ms: usize,
    dt_5ms: f64,
    start_offset: f64,
    options: &ExtractNotesOptions,
    phone_lists: Option<&[Vec<String>]>,
) -> (Vec<ExtractedNote>, Vec<(usize, usize, f64)>) {
    let mut notes = Vec::new();
    let mut note_segments = Vec::new();
    for (idx, seg) in segments.iter().enumerate() {
        if seg.kind == 0 || seg.end_5ms <= seg.start_5ms {
            continue;
        }
        let duration = (seg.end_5ms - seg.start_5ms) as f64 * dt_5ms;
        let onset = start_offset + seg.start_5ms as f64 * dt_5ms;
        let raw_midi = seg.midi_pitch.clamp(24.0, 108.0);
        let midi = raw_midi.floor() as i32;
        let detune_cents = if options.pitch_correction {
            0
        } else {
            let detune_raw = ((raw_midi - midi as f64) * 100.0).trunc() as i32;
            ((detune_raw as f64 / 25.0).floor() as i32) * 25
        };
        let is_slur = seg.kind == 2;
        let lyric = if is_slur {
            "-".into()
        } else if let Some(list) = phone_lists {
            let syms: Vec<&str> = list
                .get(idx)
                .map(|phones| {
                    phones
                        .iter()
                        .map(|phone| phone.as_str())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
                .into_iter()
                .filter(|s| !matches!(*s, "silence" | "breath" | "sil" | "br" | "pau"))
                .collect();
            if syms.is_empty() {
                "la".into()
            } else {
                format!(".{}", syms.join(" "))
            }
        } else {
            "la".into()
        };
        let effective_midi = midi as f64 + detune_cents as f64 / 100.0;
        notes.push(ExtractedNote {
            onset_seconds: onset,
            duration_seconds: duration,
            midi_pitch: midi,
            detune_cents,
            lyric,
            is_slur,
        });
        note_segments.push((seg.start_5ms, seg.end_5ms.min(final_5ms), effective_midi));
    }
    (notes, note_segments)
}

fn pitch_candidates_for_est(est: f64) -> Vec<(u8, f64)> {
    let lo = (est - 1.0).floor() as i32;
    let hi = (est + 1.0).ceil() as i32;
    let mut base_pitches = Vec::new();
    let mut base_probs = Vec::new();
    let mut sum_w = 0.0_f64;
    for c in lo..=hi {
        let w = (-4.0 * (c as f64 - est).powi(2)).exp();
        base_pitches.push(c);
        base_probs.push(w);
        sum_w += w;
    }
    if sum_w <= 0.0 {
        return vec![(est.round().clamp(1.0, 127.0) as u8, 0.0)];
    }
    for p in &mut base_probs {
        *p /= sum_w;
    }
    let octave_mass = 0.5 * base_probs[0];
    let mut out = Vec::with_capacity(base_pitches.len() * 3);
    for (&c, &p) in base_pitches.iter().zip(base_probs.iter()) {
        let main_w = p * (1.0 - octave_mass);
        let main_c = c.clamp(1, 127) as u8;
        out.push((main_c, (main_w + 1.0e-10).ln()));
        let oct_w = octave_mass * p * 0.5;
        let oct_lp = (oct_w + 1.0e-10).ln();
        out.push(((c + 12).clamp(1, 127) as u8, oct_lp));
        out.push(((c - 12).clamp(1, 127) as u8, oct_lp));
    }
    out
}

fn score_pitch_transition(trie: &IntervalTrie, history: &[u8]) -> f64 {
    let len = history.len();
    if len <= 1 || history[len - 1] == 0 {
        return 0.0;
    }
    let start = len.saturating_sub(4).max(1);
    let mut keys = Vec::with_capacity(4);
    for i in start..len {
        let prev = history[i - 1];
        let curr = history[i];
        if prev == 0 || curr == 0 {
            keys.clear();
        } else {
            let key = (curr as i32 - prev as i32 + 24).clamp(0, 47) as u8;
            keys.push(key);
        }
    }
    if keys.is_empty() {
        0.0
    } else {
        trie.query_interval_log_prob(&keys)
    }
}

fn smooth_pitch_intervals(
    trie: &IntervalTrie,
    segments: &mut [RawSegment],
    beam_width: usize,
    run: &ExtractRun<'_>,
    final_5ms: usize,
    dt_5ms: f64,
    start_offset: f64,
    options: &ExtractNotesOptions,
) -> Result<(), String> {
    #[derive(Clone)]
    struct PitchBeam {
        pitches: Vec<u8>,
        score: f64,
    }

    let beam_width = beam_width.max(1);
    let total = segments.len().max(1);
    let mut beams = vec![PitchBeam {
        pitches: Vec::with_capacity(segments.len()),
        score: 0.0,
    }];

    let mut quantized_pitches = vec![0u8; segments.len()];
    for (idx, seg) in segments.iter().enumerate() {
        if run.cancelled() {
            return Err(CANCELLED_MESSAGE.into());
        }
        if seg.kind == 0 {
            for b in &mut beams {
                b.pitches.push(0);
            }
        } else {
            let cands = pitch_candidates_for_est(seg.midi_pitch);
            let mut next_beams = Vec::with_capacity(beams.len() * cands.len());
            for beam in &beams {
                for &(cand_pitch, cand_lp) in &cands {
                    let mut next = beam.clone();
                    next.pitches.push(cand_pitch);
                    next.score += score_pitch_transition(trie, &next.pitches) + cand_lp;
                    next_beams.push(next);
                }
            }
            next_beams.sort_by(|a, b| b.score.total_cmp(&a.score));
            next_beams.truncate(beam_width);
            beams = next_beams;
        }
        if let Some(best) = beams.first()
            && let Some(&pitch) = best.pitches.last()
        {
            quantized_pitches[idx] = pitch;
        }
        if idx % 4 == 0 || idx + 1 == total {
            let mut partial = segments.to_vec();
            for (segment, &pitch) in partial.iter_mut().zip(&quantized_pitches) {
                if segment.kind != 0 && pitch > 0 {
                    segment.midi_pitch = f64::from(pitch);
                }
            }
            let (notes, _) = segments_to_notes(
                &partial,
                final_5ms,
                dt_5ms,
                start_offset,
                options,
                None,
            );
            run.report(
                87.0 + 3.0 * (idx + 1) as f32 / total as f32,
                "Quantizing pitch",
                notes.len(),
                Some(notes),
                false,
            );
        }
    }

    if let Some(best) = beams.first() {
        for (segment, &pitch) in segments.iter_mut().zip(&best.pitches) {
            if segment.kind != 0 && pitch > 0 {
                segment.midi_pitch = f64::from(pitch);
            }
        }
    }
    Ok(())
}

fn phone_class<'a>(
    lang_set: Option<&'a crate::synthesis::voice::PhoneSet>,
    phone: &str,
) -> Option<&'a str> {
    let ls = lang_set?;
    let info = ls.lookup(phone)?;
    ls.classes_by_symbol.get(info.stored_index).map(String::as_str)
}

fn is_silence_phone(lang_set: Option<&crate::synthesis::voice::PhoneSet>, phone: &str) -> bool {
    matches!(phone, "silence" | "breath" | "sil" | "br" | "pau")
        || matches!(phone_class(lang_set, phone), Some("silence" | "breath"))
}

fn is_vowel_or_diphthong(
    lang_set: Option<&crate::synthesis::voice::PhoneSet>,
    phone: &str,
) -> bool {
    matches!(phone_class(lang_set, phone), Some("vowel" | "diphthong"))
}

fn find_next_voiced_segment(segments: &[RawSegment], start: usize) -> Option<usize> {
    let mut idx = start;
    while idx < segments.len() {
        if is_onset_kind(segments[idx].kind) {
            return Some(idx);
        }
        if segments.get(idx + 1).is_some_and(|s| s.kind == 0) {
            return None;
        }
        idx += 1;
    }
    None
}

/// Boundary consonant reassignment across rests and voiced notes:
/// moves rest-initial coda phones back to the preceding note, rest-trailing onset phones forward
/// to the following note, and voiced-note trailing non-vowel consonants onto the following vowel-initial note.
fn reassign_boundary_phonemes(
    model: &Audio2ScoreModel,
    lang_index: usize,
    segments: &mut [RawSegment],
    seg_phones: &mut [Vec<String>],
) {
    let lang_set = model.language_phone_set(lang_index);

    // Pass A: voiced segments whose decoded phones contain "sil" or "br" become rests.
    for i in 0..segments.len() {
        if is_onset_kind(segments[i].kind)
            && seg_phones[i]
                .iter()
                .any(|p| p == "sil" || p == "br")
        {
            segments[i].kind = 0;
        }
    }

    // Passes B/C/D: rebalance boundary consonants across rests and consecutive voiced notes.
    for i in 0..segments.len() {
        if segments[i].kind == 0 {
            let mut prev_voiced = None;
            let mut j = i;
            while j > 0 {
                j -= 1;
                if is_onset_kind(segments[j].kind) {
                    prev_voiced = Some(j);
                    break;
                }
            }
            if let Some(prev_idx) = prev_voiced {
                while seg_phones[i]
                    .first()
                    .is_some_and(|p| !is_silence_phone(lang_set, p))
                {
                    let moved = seg_phones[i].remove(0);
                    seg_phones[prev_idx].push(moved);
                }
            }
            if let Some(next_idx) = find_next_voiced_segment(segments, i) {
                while seg_phones[i]
                    .last()
                    .is_some_and(|p| !is_silence_phone(lang_set, p))
                {
                    let moved = seg_phones[i].pop().unwrap();
                    seg_phones[next_idx].insert(0, moved);
                }
            }
        } else if is_onset_kind(segments[i].kind)
            && !seg_phones[i].is_empty()
            && !matches!(seg_phones[i][0].as_str(), "silence" | "sil")
            && seg_phones[i]
                .last()
                .is_some_and(|p| !is_vowel_or_diphthong(lang_set, p))
            && let Some(next_idx) = find_next_voiced_segment(segments, i + 1)
                && seg_phones[next_idx]
                    .first()
                    .is_some_and(|p| is_vowel_or_diphthong(lang_set, p))
                {
                    let moved = seg_phones[i].pop().unwrap();
                    seg_phones[next_idx].insert(0, moved);
                }
    }
}

/// Maximum pitch bend stored in the extracted automation, in cents per second.
/// It is above normal vibrato (about 1700 cents/s at 5.5 Hz, +/-50 cents) so
/// vibrato is kept, but stops single-frame octave or glitch jumps.
const MAX_PITCH_BEND_CENTS_PER_SECOND: f64 = 2400.0;
/// Frames further than this from the note pitch are treated as octave or
/// tracking errors, not as part of the note.
const MAX_NOTE_DEVIATION_SEMITONES: f64 = 2.0;
/// Zero-phase smoothing width in 5 ms frames. Keeps 5-7 Hz vibrato and
/// removes frame-to-frame pYIN jitter.
const PITCH_SMOOTH_SIGMA_FRAMES: f64 = 1.5;
/// Anchor tolerance for the stored curve, in cents.
const PITCH_ANCHOR_TOLERANCE_CENTS: f64 = 4.0;

/// Stabilised pitch automation for extracted notes.
///
/// The raw pYIN trace is a frame-by-frame estimate at 5 ms hops. It contains
/// short jitter spikes, octave errors at note edges and steep bends. Feeding it
/// straight into the renderer as `pitchDelta` automation produces audible
/// crackle, so each note contour is cleaned first:
/// 1. drop unvoiced frames and fold octave errors back toward the note pitch;
/// 2. interpolate over gaps and median-filter remaining spikes/outliers;
/// 3. zero-phase Gaussian low-pass that keeps vibrato but removes frame jitter;
/// 4. limit the pitch bend rate;
/// 5. store a compact set of smooth anchors (4 cent tolerance).
fn build_pitch_curve_cents(
    note_segments: &[(usize, usize, f64)],
    f0_midi_5ms: &[f32],
    voiced: &[bool],
    dt_5ms: f64,
    start_offset: f64,
) -> Vec<(f64, f64)> {
    let n5 = f0_midi_5ms.len();
    let mut curve = Vec::new();
    for &(s5, e5, base_midi) in note_segments {
        if e5 <= s5 || s5 >= n5 {
            continue;
        }
        let hi_f = e5.min(n5);
        let Some(cents) = stabilize_note_pitch(f0_midi_5ms, voiced, s5, hi_f, base_midi, dt_5ms)
        else {
            continue;
        };
        let pts: Vec<(f64, f64)> = cents
            .into_iter()
            .enumerate()
            .map(|(i, c)| (start_offset + (s5 + i) as f64 * dt_5ms, c))
            .collect();
        simplify_vertical_rdp(&pts, PITCH_ANCHOR_TOLERANCE_CENTS, &mut curve);
    }
    curve
}

fn fold_octave_to_base(mut midi: f64, base: f64) -> f64 {
    while midi - base > 6.0 {
        midi -= 12.0;
    }
    while base - midi > 6.0 {
        midi += 12.0;
    }
    midi
}

/// Returns one smoothed pitch value in cents (relative to `base_midi`) for
/// every 5 ms frame in `lo_f..hi_f`, or `None` when the note has no voiced f0.
fn stabilize_note_pitch(
    f0_midi: &[f32],
    voiced: &[bool],
    lo_f: usize,
    hi_f: usize,
    base_midi: f64,
    dt_5ms: f64,
) -> Option<Vec<f64>> {
    let n = hi_f.saturating_sub(lo_f);
    if n == 0 {
        return None;
    }
    let limit = MAX_NOTE_DEVIATION_SEMITONES * 100.0;
    // 1. Keep only voiced, finite frames near the note pitch. Octave errors
    //    are folded back first, other outliers are left as gaps.
    let mut values: Vec<Option<f64>> = Vec::with_capacity(n);
    for f in lo_f..hi_f {
        let value = if voiced.get(f).copied().unwrap_or(true) {
            let raw = f0_midi[f] as f64;
            if raw.is_finite() {
                let cents = (fold_octave_to_base(raw, base_midi) - base_midi) * 100.0;
                (cents.abs() <= limit).then_some(cents)
            } else {
                None
            }
        } else {
            None
        };
        values.push(value);
    }
    if values.iter().all(Option::is_none) {
        return None;
    }
    // 2. Interpolate over unvoiced gaps; hold the first/last valid value at edges.
    let first = values.iter().position(Option::is_some)?;
    let last = values.iter().rposition(Option::is_some)?;
    let first_value = values[first];
    let last_value = values[last];
    for slot in &mut values[..first] {
        *slot = first_value;
    }
    for slot in &mut values[last + 1..] {
        *slot = last_value;
    }
    let mut idx = first;
    while idx < last {
        if values[idx].is_none() {
            let next = (idx + 1..=last)
                .find(|&j| values[j].is_some())
                .unwrap_or(last);
            let a = values[idx - 1].unwrap();
            let b = values[next].unwrap();
            let span = (next - idx + 1) as f64;
            for (k, slot) in values[idx..next].iter_mut().enumerate() {
                *slot = Some(a + (b - a) * (k + 1) as f64 / span);
            }
            idx = next;
        } else {
            idx += 1;
        }
    }
    let mut cents: Vec<f64> = values.into_iter().map(|v| v.unwrap_or(0.0)).collect();

    // 3. Five-frame median removes remaining single-frame spikes and glitches.
    let median_src = cents.clone();
    let mut window = Vec::with_capacity(5);
    for i in 0..n {
        window.clear();
        for k in i.saturating_sub(2)..=(i + 2).min(n - 1) {
            window.push(median_src[k]);
        }
        window.sort_by(f64::total_cmp);
        cents[i] = window[window.len() / 2];
    }

    // 3b. Remove the note's average tracking bias so the quantised note pitch
    // stays in tune. Symmetric vibrato has a zero mean and is kept.
    let mean = cents.iter().sum::<f64>() / n as f64;
    for c in &mut cents {
        *c -= mean;
    }

    // 3c. Compensate the fixed analysis delay. The YIN window reports pitch
    // about 10 ms after its hop stamp; when the analysis has a lead-in before
    // the note, advance two frames so the contour stays in time with the audio.
    let delay = (0.010 / dt_5ms.max(1.0e-6)).round() as usize;
    if delay > 0 && lo_f >= delay && n > delay + 1 {
        let analysis = cents.clone();
        for i in 0..n - delay {
            cents[i] = analysis[i + delay];
        }
        let tail = cents[n - delay - 1];
        for c in &mut cents[n - delay..] {
            *c = tail;
        }
    }


    // 4. Zero-phase Gaussian low-pass: symmetric kernel, no time shift.
    let radius = (PITCH_SMOOTH_SIGMA_FRAMES * 2.5).ceil() as usize;
    let denom = 2.0 * PITCH_SMOOTH_SIGMA_FRAMES * PITCH_SMOOTH_SIGMA_FRAMES;
    let kernel: Vec<f64> = (0..=2 * radius)
        .map(|k| {
            let d = k as f64 - radius as f64;
            (-(d * d) / denom).exp()
        })
        .collect();
    let smooth_src = cents.clone();
    for i in 0..n {
        let mut sum = 0.0_f64;
        let mut weight_sum = 0.0_f64;
        for (k, &w) in kernel.iter().enumerate() {
            let j = (i as isize + k as isize - radius as isize).clamp(0, n as isize - 1) as usize;
            sum += smooth_src[j] * w;
            weight_sum += w;
        }
        cents[i] = sum / weight_sum;
    }
    for c in &mut cents {
        *c = c.clamp(-300.0, 300.0);
    }

    // 5. Limit the bend rate with symmetric forward/backward passes so the
    //    contour cannot jump and keeps its timing.
    let max_step = MAX_PITCH_BEND_CENTS_PER_SECOND * dt_5ms.max(1.0e-6);
    for _ in 0..3 {
        for i in 1..n {
            cents[i] = cents[i].clamp(cents[i - 1] - max_step, cents[i - 1] + max_step);
        }
        for i in (0..n.saturating_sub(1)).rev() {
            cents[i] = cents[i].clamp(cents[i + 1] - max_step, cents[i + 1] + max_step);
        }
    }
    Some(cents)
}

fn simplify_vertical_rdp(pts: &[(f64, f64)], tol_cents: f64, out: &mut Vec<(f64, f64)>) {
    let n = pts.len();
    if n <= 2 {
        out.extend_from_slice(pts);
        return;
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((i0, i1)) = stack.pop() {
        if i1 <= i0 + 1 {
            continue;
        }
        let (t0, y0) = pts[i0];
        let (t1, y1) = pts[i1];
        let dt = t1 - t0;
        let mut max_err = 0.0_f64;
        let mut max_idx = i0;
        for (i, point) in pts.iter().enumerate().take(i1).skip(i0 + 1) {
            let (t, y) = *point;
            let interp = if dt.abs() > 1.0e-12 {
                y0 + (y1 - y0) * ((t - t0) / dt)
            } else {
                y0
            };
            let err = (y - interp).abs();
            if err > max_err {
                max_err = err;
                max_idx = i;
            }
        }
        if max_err > tol_cents {
            keep[max_idx] = true;
            stack.push((i0, max_idx));
            stack.push((max_idx, i1));
        }
    }
    for (idx, &k) in keep.iter().enumerate() {
        if k {
            out.push(pts[idx]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_analysis::{detect_tempo, track_beats_for_bpm};

    #[test]
    fn post_process_merges_fragments_and_drops_blips() {
        let params = post_params(ExtractAccuracy::Balanced, DEFAULT_DETAIL);
        let mut segments = vec![
            RawSegment { kind: 1, start_5ms: 100, end_5ms: 160, midi_pitch: 60.1, strength: 0.9 },
            RawSegment { kind: 2, start_5ms: 160, end_5ms: 190, midi_pitch: 60.0, strength: 0.8 },
            RawSegment { kind: 0, start_5ms: 190, end_5ms: 194, midi_pitch: 60.0, strength: 0.0 },
            RawSegment { kind: 1, start_5ms: 194, end_5ms: 240, midi_pitch: 60.2, strength: 0.85 },
            RawSegment { kind: 1, start_5ms: 242, end_5ms: 246, midi_pitch: 67.0, strength: 0.05 },
            RawSegment { kind: 1, start_5ms: 300, end_5ms: 400, midi_pitch: 64.0, strength: 0.9 },
        ];
        post_process_segments(&mut segments, params, true, 0.005);
        let voiced: Vec<RawSegment> = segments
            .iter()
            .copied()
            .filter(|seg| seg.kind != 0)
            .collect();
        assert_eq!(voiced.len(), 2);
        assert_eq!(voiced[0].start_5ms, 100);
        assert_eq!(voiced[0].end_5ms, 240);
        assert_eq!(voiced[0].midi_pitch.round() as i32, 60);
        assert_eq!(voiced[1].start_5ms, 300);
        assert_eq!(voiced[1].midi_pitch.round() as i32, 64);
        assert_eq!(voiced[1].end_5ms, 400);
        let accurate = post_params(ExtractAccuracy::Accurate, DEFAULT_DETAIL);
        let fast = post_params(ExtractAccuracy::Fast, DEFAULT_DETAIL);
        assert!(accurate.merge_gap_ms > params.merge_gap_ms);
        assert!(params.merge_gap_ms > fast.merge_gap_ms);
        assert!(accurate.beam_width > params.beam_width);
        assert!(params.beam_width > fast.beam_width);
        assert!(!fast.robust_pitch);
        assert!(params.robust_pitch);
    }

    #[test]
    fn estimate_remaining_moves_with_real_elapsed_time() {
        // Same percent, later real time: the estimate must grow, not stay frozen.
        let early = estimate_remaining(40.0, 2.0).unwrap();
        let late = estimate_remaining(40.0, 60.0).unwrap();
        assert!((early - 3.0).abs() < 1e-9);
        assert!((late - 90.0).abs() < 1e-9);
        assert!(late > early);
        assert!(estimate_remaining(0.0, 1.0).is_none());
        assert!(estimate_remaining(100.0, 10.0).is_none());
    }

    #[test]
    fn accurate_preset_completes_and_reports_live_progress() {
        // Needs the external audio2score.dnni / audio2score-b.bin model files.
        if Audio2ScoreModel::global().is_err() {
            return;
        }
        let sr = 48_000_u32;
        let len = sr as usize * 3;
        let mut samples = Vec::with_capacity(len);
        for i in 0..len {
            let t = i as f32 / sr as f32;
            let s = if t > 0.3 && t < 1.3 {
                let f = 261.63;
                (1..=12).map(|k| (2.0 * std::f32::consts::PI * f * k as f32 * t).sin() / (k as f32).powf(1.2)).sum::<f32>() * 0.25
            } else if t > 1.6 && t < 2.6 {
                let f = 329.63;
                (1..=12).map(|k| (2.0 * std::f32::consts::PI * f * k as f32 * t).sin() / (k as f32).powf(1.2)).sum::<f32>() * 0.25
            } else {
                0.0
            };
            samples.push(s);
        }
        let audio = RenderedAudio::new(sr, 0.0, ChannelLayout::Mono, samples).unwrap();
        let opts = ExtractNotesOptions {
            accuracy: ExtractAccuracy::Accurate,
            enable_lyrics: true,
            ..Default::default()
        };
        let updates = Mutex::new(Vec::<ExtractUpdate>::new());
        let on_update = |update: ExtractUpdate| {
            updates.lock().unwrap().push(update);
        };
        let score = extract_notes_from_audio_with_progress(&audio, &opts, None, Some(&on_update))
            .expect("accuracy preset must finish on synthetic audio");
        assert!(!score.notes.is_empty());
        let updates = updates.into_inner().unwrap();
        let last = updates.last().expect("progress updates must be sent");
        assert_eq!(last.stage, "Finished");
        assert!((last.percent - 100.0).abs() < 1e-6);
        assert_eq!(last.note_count, score.notes.len());
        // Notes appear live before the run ends, with a real snapshot for the preview.
        assert!(updates.iter().any(|u| u.percent < 100.0 && u.note_count > 0 && u.notes.is_some()));
        assert!(updates.iter().any(|u| u.stage == "Detecting lyrics" && u.note_count == score.notes.len()));
        assert!(updates.windows(2).all(|w| w[1].percent >= w[0].percent));
    }

    #[test]
    fn robust_weighted_pitch_drops_glide_frames() {
        let mut frames: Vec<(f64, f64)> = Vec::new();
        for _ in 0..5 {
            frames.push((58.0, 0.2));
        }
        for _ in 0..15 {
            frames.push((60.0, 1.0));
        }
        let pitch = robust_weighted_pitch(&frames);
        assert!((pitch - 60.0).abs() < 0.05, "pitch was {pitch}");

        // Symmetric vibrato around 60 must average back to 60.
        let mut vibrato = Vec::new();
        for i in 0..20 {
            let offset = if i % 2 == 0 { -0.8 } else { 0.8 };
            vibrato.push((60.0 + offset, 1.0));
        }
        let pitch = robust_weighted_pitch(&vibrato);
        assert!((pitch - 60.0).abs() < 0.05, "pitch was {pitch}");
    }

    #[test]
    fn post_process_drops_isolated_weak_notes() {
        let params = post_params(ExtractAccuracy::Accurate, DEFAULT_DETAIL);
        let mut segments = vec![
            RawSegment { kind: 1, start_5ms: 10, end_5ms: 90, midi_pitch: 62.0, strength: 0.8 },
            RawSegment { kind: 1, start_5ms: 100, end_5ms: 122, midi_pitch: 65.0, strength: 0.1 },
            RawSegment { kind: 1, start_5ms: 130, end_5ms: 210, midi_pitch: 67.0, strength: 0.8 },
        ];
        post_process_segments(&mut segments, params, true, 0.005);
        let pitches: Vec<i32> = segments
            .iter()
            .filter(|seg| seg.kind != 0)
            .map(|seg| seg.midi_pitch.round() as i32)
            .collect();
        assert_eq!(pitches, vec![62, 67]);
    }

    #[test]
    fn audio_analysis_runtime_smoke() {
        // Needs the external audio2score.dnni / audio2score-b.bin model files.
        // CI has no SynthV installation that ships them, so skip when the model is absent.
        if Audio2ScoreModel::global().is_err() {
            return;
        }
        let sr = 48_000_u32;
        let len = sr as usize * 3;
        let mut samples = Vec::with_capacity(len);
        for i in 0..len {
            let t = i as f32 / sr as f32;
            let s = if t > 0.3 && t < 1.3 {
                let f = 261.63;
                (1..=12).map(|k| (2.0 * std::f32::consts::PI * f * k as f32 * t).sin() / (k as f32).powf(1.2)).sum::<f32>() * 0.25
            } else if t > 1.6 && t < 2.6 {
                let f = 329.63;
                (1..=12).map(|k| (2.0 * std::f32::consts::PI * f * k as f32 * t).sin() / (k as f32).powf(1.2)).sum::<f32>() * 0.25
            } else {
                0.0
            };
            samples.push(s);
        }
        let audio = RenderedAudio::new(sr, 0.0, ChannelLayout::Mono, samples).unwrap();

        let tempo = detect_tempo(&audio, 0.0);
        assert!(tempo.bpm.is_finite() && tempo.bpm > 40.0);
        let (refined, beats) = track_beats_for_bpm(&audio, tempo.bpm, 0.0);
        assert!(refined.is_finite() && !beats.is_empty());

        let opts = ExtractNotesOptions {
            transfer_pitch: true,
            enable_lyrics: true,
            ..Default::default()
        };
        let mut mono = audio.samples().to_vec();
        normalize_full_audio(&mut mono);
        let (f0_midi, v_flag) = estimate_f0_pyin_5ms(&mono, mono.len() / 240);
        assert!(v_flag[160] && (f0_midi[160] - 60.0).abs() < 0.15);
        assert!(v_flag[420] && (f0_midi[420] - 64.0).abs() < 0.15);

        let score = extract_notes_from_audio(&audio, &opts).unwrap();
        assert_eq!(score.notes.len(), 2);
        assert_eq!(score.notes[0].midi_pitch, 60);
        assert!((0.25..=0.35).contains(&score.notes[0].onset_seconds));
        assert_eq!(score.notes[1].midi_pitch, 64);
        assert!((1.55..=1.65).contains(&score.notes[1].onset_seconds));
        assert!(!score.pitch_curve_cents.is_empty());
        for note in &score.notes {
            assert!(!note.lyric.contains("ARP_") && !note.lyric.contains("ROM_"));
        }
    }

    fn sample_extracted_curve(points: &[(f64, f64)], seconds: f64) -> Option<f64> {
        let first = points.first()?;
        let last = points.last()?;
        if seconds < first.0 || seconds > last.0 {
            return None;
        }
        let idx = points.partition_point(|p| p.0 < seconds);
        if idx == 0 {
            return Some(first.1);
        }
        let right = points.get(idx).unwrap_or(last);
        let left = points[idx - 1];
        let width = right.0 - left.0;
        if width <= 0.0 {
            return Some(right.1);
        }
        let frac = ((seconds - left.0) / width).clamp(0.0, 1.0);
        Some(left.1 + (right.1 - left.1) * frac)
    }

    /// Synthetic harmonic sung tone with sinusoid vibrato in cents.
    fn synthetic_vibrato_tone(
        base_midi: f64,
        depth_cents: f64,
        rate_hz: f64,
        seconds: f64,
    ) -> Vec<f32> {
        let sr = 48_000.0_f64;
        let len = (sr * seconds) as usize;
        let f0 = 440.0 * 2.0_f64.powf((base_midi - 69.0) / 12.0);
        let mut phase = 0.0_f64;
        let mut out = Vec::with_capacity(len);
        for i in 0..len {
            let t = i as f64 / sr;
            let cents = depth_cents * (2.0 * std::f64::consts::PI * rate_hz * t).sin();
            let freq = f0 * 2.0_f64.powf(cents / 1200.0);
            phase += 2.0 * std::f64::consts::PI * freq / sr;
            let mut sample = 0.0_f64;
            for k in 1..=10 {
                sample += (k as f64 * phase).sin() / (k as f64).powf(1.2);
            }
            let fade = (t / 0.03).min((seconds - t) / 0.03).clamp(0.0, 1.0);
            out.push((sample * 0.2 * fade) as f32);
        }
        out
    }

    #[test]
    fn extracted_pitch_curve_follows_vibrato_without_jumps() {
        let mut mono = synthetic_vibrato_tone(60.0, 40.0, 5.5, 2.0);
        normalize_full_audio(&mut mono);
        let frames = mono.len() / 240;
        let (f0, voiced) = estimate_f0_pyin_5ms(&mono, frames);
        let note_segments = [(40usize, 360usize, 60.0_f64)];
        let curve = build_pitch_curve_cents(&note_segments, &f0, &voiced, 0.005, 0.0);
        assert!(curve.len() >= 3, "expected a stored pitch curve, got {}", curve.len());
        assert!(
            curve.len() < 200,
            "smooth anchors expected, got {} points",
            curve.len()
        );
        let mut max_err = 0.0_f64;
        let mut max_step = 0.0_f64;
        let mut prev: Option<f64> = None;
        for f in 60..340 {
            let t = f as f64 * 0.005;
            let target = 40.0 * (2.0 * std::f64::consts::PI * 5.5 * t).sin();
            let got = sample_extracted_curve(&curve, t).expect("curve must cover the note interior");
            max_err = max_err.max((got - target).abs());
            if let Some(p) = prev {
                max_step = max_step.max((got - p).abs());
            }
            prev = Some(got);
        }
        assert!(
            max_err <= 8.0,
            "smoothed pitch curve must stay near the vibrato target, max error {max_err:.2} cents"
        );
        assert!(
            max_step <= 12.5,
            "pitch curve must not jump, max step {max_step:.2} cents per 5 ms"
        );
    }

    #[test]
    fn stabilized_pitch_curve_removes_octave_errors_and_gaps() {
        let n = 240usize;
        let target = |i: usize| 35.0 * (2.0 * std::f64::consts::PI * 5.0 * i as f64 * 0.005).sin();
        let mut f0 = vec![0.0_f32; n];
        let mut voiced = vec![true; n];
        for (i, slot) in f0.iter_mut().enumerate() {
            *slot = (62.0 + target(i) / 100.0) as f32;
        }
        // An octave-error block, a single spike and an unvoiced gap with garbage f0.
        for i in 80..84 {
            f0[i] = (74.0 + target(i) / 100.0) as f32;
        }
        f0[140] = 74.5;
        for i in 160..166 {
            voiced[i] = false;
            f0[i] = 41.0;
        }
        let curve = stabilize_note_pitch(&f0, &voiced, 0, n, 62.0, 0.005).unwrap();
        assert_eq!(curve.len(), n);
        let mut max_err = 0.0_f64;
        let mut max_step = 0.0_f64;
        for i in 0..n {
            let expected = target(i);
            max_err = max_err.max((curve[i] - expected).abs());
            if i > 0 {
                max_step = max_step.max((curve[i] - curve[i - 1]).abs());
            }
        }
        assert!(
            max_err <= 10.0,
            "octave errors, spikes and gaps must not move the curve: max error {max_err:.2} cents"
        );
        assert!(
            max_step <= 12.1,
            "bend-rate limit must stop jumps: max step {max_step:.2} cents per 5 ms"
        );
    }

    /// Four sung syllables at the same pitch with short closures between them
    /// and different vowel formants.
    fn synthetic_same_pitch_syllables() -> (Vec<f32>, Vec<(usize, usize)>) {
        let sr = 48_000.0_f64;
        let f0 = 220.0_f64;
        let syll_sec = 0.32_f64;
        let gap_sec = 0.05_f64;
        let lead_sec = 0.15_f64;
        let count = 4usize;
        let total_sec = lead_sec + count as f64 * syll_sec + (count - 1) as f64 * gap_sec + 0.20;
        let mut out = vec![0.0_f32; (sr * total_sec) as usize];
        let formants = [(800.0, 1200.0), (500.0, 1800.0), (300.0, 2300.0), (500.0, 900.0)];
        let mut ranges = Vec::new();
        for (idx, &(f1, f2)) in formants.iter().enumerate() {
            let start_sec = lead_sec + idx as f64 * (syll_sec + gap_sec);
            let start = (start_sec * sr) as usize;
            let n = (syll_sec * sr) as usize;
            ranges.push((start / 240, (start + n) / 240));
            let mut phase = 0.0_f64;
            for i in 0..n {
                let t = i as f64 / sr;
                let fade = (t / 0.012).min((syll_sec - t) / 0.012).clamp(0.0, 1.0);
                phase += 2.0 * std::f64::consts::PI * f0 / sr;
                let mut s = 0.0_f64;
                for k in 1..=24 {
                    let fk = f0 * k as f64;
                    if fk > 5000.0 {
                        break;
                    }
                    let a = 1.0 / (1.0 + ((fk - f1) / 170.0).powi(2))
                        + 0.55 / (1.0 + ((fk - f2) / 240.0).powi(2))
                        + 0.15 / k as f64;
                    s += a * (k as f64 * phase).sin();
                }
                if start + i < out.len() {
                    out[start + i] = (s * 0.15 * fade) as f32;
                }
            }
        }
        normalize_full_audio(&mut out);
        (out, ranges)
    }

    #[test]
    fn detail_splits_same_pitch_syllables_and_low_detail_merges_them() {
        let (mono, ranges) = synthetic_same_pitch_syllables();
        let hop = 240usize; // 5 ms at 48 kHz
        let frames = mono.len() / hop;
        let scores = compute_syllable_split_scores(&mono, frames, hop);
        let mut voicing = vec![0.0_f32; frames];
        for &(s, e) in &ranges {
            for v in &mut voicing[s..e.min(frames)] {
                *v = 1.0;
            }
        }
        let onset = vec![0.0_f32; frames];
        let slur = vec![0.0_f32; frames];
        let run = |detail: i32| -> Vec<RawSegment> {
            let params = post_params(ExtractAccuracy::Balanced, detail);
            let min_frames = ((params.min_note_ms / 5.0).ceil() as usize).max(1);
            let mut segs = segment_notes(&onset, &slur, &voicing, 0.2, 0.6);
            let voiced_before = segs.iter().filter(|s| s.kind != 0).count();
            assert_eq!(voiced_before, 1, "model pass starts with one long note");
            apply_syllable_splits(&mut segs, &scores, detail, min_frames);
            post_process_segments(&mut segs, params, true, 0.005);
            segs.into_iter().filter(|s| s.kind != 0).collect()
        };
        let high = run(100);
        assert_eq!(
            high.len(),
            4,
            "100% Detail must give one note per syllable, got {high:?}"
        );
        for (note, &(s, _e)) in high.iter().zip(&ranges) {
            assert!(
                note.start_5ms >= s.saturating_sub(15) && note.start_5ms <= s + 38,
                "note should start near its syllable, got {note:?} for syllable start {s}"
            );
            assert!(note.end_5ms - note.start_5ms >= 40);
        }
        let low = run(20);
        assert_eq!(
            low.len(),
            1,
            "20% Detail must merge the same-pitch syllables into one note, got {low:?}"
        );
        let params_low = post_params(ExtractAccuracy::Balanced, 20);
        let params_high = post_params(ExtractAccuracy::Balanced, 100);
        assert!(params_low.min_note_ms > params_high.min_note_ms);
        assert!(params_low.merge_gap_ms > params_high.merge_gap_ms);
    }

    fn load_test_wav_mono(path: &std::path::Path) -> Option<RenderedAudio> {
        if !path.is_file() {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let mut pos = 12usize;
        let mut sr = 48_000_u32;
        let mut ch = 1u16;
        let mut fmt_tag = 1u16;
        let mut bits = 16u16;
        let mut data_slice: &[u8] = &[];
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let sz = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
            let body = &bytes[pos + 8..(pos + 8 + sz).min(bytes.len())];
            if id == b"fmt " && body.len() >= 16 {
                fmt_tag = u16::from_le_bytes([body[0], body[1]]);
                ch = u16::from_le_bytes([body[2], body[3]]);
                sr = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
                bits = u16::from_le_bytes([body[14], body[15]]);
            } else if id == b"data" {
                data_slice = body;
                break;
            }
            pos += 8 + ((sz + 1) & !1);
        }
        let samples: Vec<f32> = if fmt_tag == 3 && bits == 32 {
            data_slice
                .chunks_exact(4 * ch as usize)
                .map(|f| f32::from_le_bytes([f[0], f[1], f[2], f[3]]))
                .collect()
        } else {
            data_slice
                .chunks_exact(2 * ch as usize)
                .map(|f| i16::from_le_bytes([f[0], f[1]]) as f32 / 32768.0)
                .collect()
        };
        RenderedAudio::new(sr, 0.0, ChannelLayout::Mono, samples).ok()
    }

    #[test]
    fn verify_reference_wavs_and_dnni_frontend() {
        // Needs the external audio2score.dnni / audio2score-b.bin model files.
        let Ok(model) = Audio2ScoreModel::global() else {
            return;
        };
        assert_eq!(model.stft_fft_size, 1024);
        assert_eq!(model.stft_win_size, 1024);
        assert_eq!(model.stft_pad_left, 512);
        assert_eq!(model.stft_pad_right, 512);
        assert_eq!(model.pool_factor, 2);
        assert!((model.frame_step_seconds - 0.005).abs() < 1e-6);

        let multiphone = model.multiphone_set().unwrap();
        let jp = model.language_phone_set(0).unwrap();
        assert_eq!(multiphone.symbols.len(), 107);
        assert_eq!(jp.symbols.len(), 42);
        assert!(jp.mapped_symbols.iter().all(|m| multiphone.lookup(m).is_some()));

        let opts = ExtractNotesOptions {
            onset_sensitivity: 80,
            detail: DEFAULT_DETAIL,
            transfer_pitch: true,
            pitch_correction: true,
            enable_lyrics: true,
            language: ExtractLanguage::Auto,
            accuracy: ExtractAccuracy::Balanced,
        };

        let Some(fixture_root) = std::env::var_os("RYNTHV_AUDIO_EXTRACT_FIXTURES").map(std::path::PathBuf::from) else {
            return;
        };

        if let Some(audio) = load_test_wav_mono(&fixture_root.join("teto-lyrics-offline.wav")) {
            let score = extract_notes_from_audio(&audio, &opts).unwrap();
            assert_eq!(score.detected_language, ExtractLanguage::Japanese);
            assert_eq!(score.notes.len(), 5);
            let pitches: Vec<i32> = score.notes.iter().map(|n| n.midi_pitch).collect();
            assert_eq!(pitches, vec![62, 64, 69, 65, 69]);
            for note in &score.notes {
                assert!(!note.lyric.contains("ARP_") && !note.lyric.contains("ROM_"));
            }
        }

        if let Some(audio) = load_test_wav_mono(
            &fixture_root.join("sao-controlled-verified-audio").join("sao-controlled-011-0.wav"),
        ) {
            let score = extract_notes_from_audio(&audio, &opts).unwrap();
            assert_eq!(score.detected_language, ExtractLanguage::Japanese);
            assert_eq!(score.notes.len(), 28);
            let pitches: Vec<i32> = score.notes.iter().map(|n| n.midi_pitch).collect();
            assert_eq!(
                pitches,
                vec![
                    69, 70, 69, 67, 72, 72, 69, 67, 69, 69, 67, 69, 69, 67,
                    69, 69, 67, 72, 70, 69, 74, 67, 65, 67, 65, 72, 69, 69
                ]
            );
            let lyrics: Vec<&str> = score.notes.iter().map(|n| n.lyric.as_str()).collect();
            assert_eq!(
                lyrics,
                vec![
                    ".k i", ".r o", ".g a", ".r i", ".d a", ".sh i", ".t e",
                    ".k i", ".z u", ".k u", ".y o", ".w a", ".i", ".w a",
                    ".t a", ".sh i", ".k i", ".m i", ".g a", ".i", ".r e",
                    ".b a", ".k u", ".r a", ".i", ".s e", ".k a", ".i"
                ]
            );
        }

        if let Some(audio) = load_test_wav_mono(
            &fixture_root.join("sao-controlled-verified-audio").join("sao-controlled-019-0.wav"),
        ) {
            let score = extract_notes_from_audio(&audio, &opts).unwrap();
            assert_eq!(score.detected_language, ExtractLanguage::Japanese);
            assert_eq!(score.notes.len(), 13);
            let pitches: Vec<i32> = score.notes.iter().map(|n| n.midi_pitch).collect();
            assert_eq!(pitches, vec![67, 65, 67, 69, 69, 70, 67, 65, 67, 65, 67, 72, 70]);
            let lyrics: Vec<&str> = score.notes.iter().map(|n| n.lyric.as_str()).collect();
            assert_eq!(
                lyrics,
                vec![
                    ".s o", ".r e", ".h a", ".i", ".ts u", ".m o", ".a",
                    ".t a", ".t a", ".k a", ".i", ".n o", ".n i"
                ]
            );
        }
    }
}
