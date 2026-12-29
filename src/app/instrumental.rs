use super::App;
use crate::model::{AudioClip, EntityId};
use eframe::egui::Context;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, mpsc,
    atomic::{AtomicBool, Ordering},
};

pub(super) const EXTENSIONS: &[&str] = &["wav", "mp3", "flac", "ogg", "aif", "aiff"];

pub(super) fn supports(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        EXTENSIONS.iter().any(|candidate| extension.eq_ignore_ascii_case(candidate))
    })
}

pub struct AudioImport {
    pub track: EntityId,
    path: PathBuf,
    onset: f64,
}

pub(super) struct DropAudioImport {
    items: Vec<DropAudioItem>,
}

struct DropAudioItem {
    path: PathBuf,
    onset: f64,
}

pub struct TempoDetection {
    instance: EntityId,
    track: EntityId,
    path: PathBuf,
    source_range: (f64, f64),
    rx: mpsc::Receiver<Result<rynthvx::audio_analysis::TempoAnalysis, String>>,
}

impl App {
    pub fn import_audio(&mut self, target: Option<EntityId>, ctx: &Context) {
        let Some(path) = crate::platform::dialogs::FileDialog::new()
            .set_title(crate::i18n::t("Import Instrumental"))
            .add_filter(crate::i18n::t("Audio File"), EXTENSIONS)
            .pick_file()
        else {
            return;
        };
        self.import_audio_path(target, path, ctx);
    }

    pub(super) fn import_audio_path(&mut self, target: Option<EntityId>, path: PathBuf, ctx: &Context) {
        if !supports(&path) {
            self.error = Some("PROJECT_UNSUPPORTED_FORMAT".into());
            return;
        }
        self.commit_lyric();
        self.editor.finish();
        let track = target.unwrap_or_else(|| self.editor.add_instrumental_track());
        self.begin_audio_import(track, path, ctx);
    }

    pub fn reload_audio(&mut self, track: EntityId, ctx: &Context) {
        if let Some(path) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == track)
            .and_then(|t| t.audio_clip())
            .map(|c| c.path.clone())
        {
            self.begin_audio_import(track, path, ctx);
        }
    }

    fn begin_audio_import(&mut self, track: EntityId, path: PathBuf, ctx: &Context) {
        let onset = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == track)
            .and_then(|t| t.audio_clip())
            .map_or(0.0, |c| c.onset_seconds);
        self.synthesis.instrumentals.begin_import(path.clone(), ctx);
        self.audio_import = Some(AudioImport { track, path, onset });
        self.status = crate::i18n::t("Importing instrumental audio...").into();
    }

    /// Starts decoding dropped audio files through the same AudioLibrary used
    /// by File > Import Audio. Tracks are created only after every file decodes,
    /// in one history entry, in the caller's file-name order.
    pub(super) fn start_audio_drop(&mut self, items: Vec<(PathBuf, f64)>, ctx: &Context) {
        if items.is_empty() {
            return;
        }
        self.commit_lyric();
        self.editor.finish();
        let items: Vec<_> = items
            .into_iter()
            .map(|(path, onset)| DropAudioItem { path, onset })
            .collect();
        for item in &items {
            self.synthesis.instrumentals.begin_import(item.path.clone(), ctx);
        }
        self.drop_audio_import = Some(DropAudioImport { items });
        self.status = crate::i18n::t("Importing instrumental audio...").into();
    }

    /// Waits for all files in a multi-file drop. Any failure cancels the whole
    /// batch before the project changes; success adds all tracks at once.
    pub(super) fn poll_drop_audio_import(&mut self, ctx: &Context) {
        let Some(batch) = &self.drop_audio_import else {
            return;
        };
        let error = batch
            .items
            .iter()
            .find_map(|item| self.synthesis.instrumentals.error(&item.path))
            .map(str::to_owned);
        if let Some(error) = error {
            let paths: Vec<_> = batch.items.iter().map(|item| item.path.clone()).collect();
            for path in paths {
                self.synthesis.instrumentals.finish_import_path(&path);
            }
            self.drop_audio_import = None;
            self.error = Some(error);
            self.status = crate::i18n::t("Failed to import instrumental audio").into();
            return;
        }
        if self.editor.is_editing() {
            return;
        }
        let mut clips = Vec::new();
        for item in &batch.items {
            let Some(asset) = self.synthesis.instrumentals.asset(&item.path) else {
                return;
            };
            let duration = asset.audio.duration_seconds();
            clips.push((
                AudioClip {
                    path: item.path.clone(),
                    onset_seconds: item.onset,
                    duration_seconds: duration,
                    trim_begin_seconds: None,
                    trim_end_seconds: None,
                    bpm: 0.0,
                    alternative_bpms: Vec::new(),
                    beat_locations: Vec::new(),
                },
                None,
            ));
        }
        let clip_count = clips.len();
        let batch = self.drop_audio_import.take().unwrap();
        for item in &batch.items {
            self.synthesis.instrumentals.finish_import_path(&item.path);
        }
        let ids = self.editor.add_audio_tracks(clips);
        debug_assert_eq!(ids.len(), clip_count);
        self.status = crate::i18n::t("Instrumental audio imported; drag the clip to move it").into();
        ctx.request_repaint();
    }

    pub(super) fn poll_audio_import(&mut self, ctx: &Context) {
        let Some(import) = &self.audio_import else {
            return;
        };
        if !self
            .editor
            .project
            .tracks
            .iter()
            .any(|t| t.id == import.track && t.is_instrumental())
        {
            self.audio_import = None;
            self.synthesis.instrumentals.finish_import();
            self.status.clear();
            return;
        }
        if let Some(error) = self.synthesis.instrumentals.error(&import.path) {
            self.error = Some(error.to_owned());
            self.audio_import = None;
            self.synthesis.instrumentals.finish_import();
            self.status = crate::i18n::t("Failed to import instrumental audio").into();
            return;
        }
        let Some(asset) = self.synthesis.instrumentals.asset(&import.path) else {
            return;
        };

        if self.editor.is_editing() {
            return;
        }
        let duration = asset.audio.duration_seconds();
        let import = self.audio_import.take().unwrap();
        let track_id = import.track;
        self.editor.set_audio_clip(
            track_id,
            Some(AudioClip {
                path: import.path,
                onset_seconds: import.onset,
                duration_seconds: duration,
                trim_begin_seconds: None,
                trim_end_seconds: None,
                bpm: 0.0,
                alternative_bpms: Vec::new(),
                beat_locations: Vec::new(),
            }),
        );
        self.synthesis.instrumentals.finish_import();
        self.status = crate::i18n::t("Instrumental audio imported; drag the clip to move it").into();
        if self.preferences.auto_detect_tempo {
            self.detect_track_tempo(track_id, ctx);
        }
    }

    pub fn target_audio_track(&self) -> Option<EntityId> {
        let current = self.editor.current_track();
        if current.is_instrumental()
            && current
                .instrumental
                .as_ref()
                .and_then(|i| i.clip.as_ref())
                .is_some()
        {
            return Some(current.id);
        }
        self.editor
            .project
            .tracks
            .iter()
            .find(|t| {
                t.is_instrumental()
                    && t.instrumental
                        .as_ref()
                        .and_then(|i| i.clip.as_ref())
                        .is_some()
            })
            .map(|t| t.id)
    }

    pub fn detect_track_tempo(&mut self, track_id: EntityId, ctx: &Context) {
        let Some(clip) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == track_id)
            .and_then(|t| t.instrumental.as_ref())
            .and_then(|i| i.clip.as_ref())
            .cloned()
        else {
            return;
        };
        let Some(asset) = self.synthesis.instrumentals.asset(&clip.path) else {
            self.synthesis.instrumentals.reconcile(&self.editor.project, ctx);
            self.status = crate::i18n::t("Audio is still loading, please try again shortly.").into();
            return;
        };
        let audio = asset.audio.clone();
        let (begin, end) = clip.window();
        let source_range = (begin - clip.onset_seconds, end - clip.onset_seconds);
        let wake = ctx.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let analysis = rynthvx::audio_analysis::tempo_file::analyze_audio(&audio, Some(source_range));
            let _ = tx.send(analysis);
            wake.request_repaint();
        });
        self.tempo_detection = Some(TempoDetection {
            instance: self.editor.instance,
            track: track_id,
            path: clip.path,
            source_range,
            rx,
        });
        self.status = crate::i18n::t("Detecting Tempo...").into();
    }

    pub fn poll_tempo_detection(&mut self) {
        if self.editor.is_editing() { return; }
        let Some(job) = &self.tempo_detection else {
            return;
        };
        let Ok(analysis) = job.rx.try_recv() else {
            return;
        };
        let track_id = job.track;
        let current = self.editor.project.tracks.iter().find(|track| track.id == track_id)
            .and_then(|track| track.audio_clip());
        let matches = self.editor.instance == job.instance && current.is_some_and(|clip| {
            let (begin, end) = clip.window();
            clip.path == job.path
                && (begin - clip.onset_seconds, end - clip.onset_seconds) == job.source_range
        });
        self.tempo_detection = None;
        if !matches { return; }
        let analysis = match analysis {
            Ok(analysis) => analysis,
            Err(error) => { self.error = Some(error); return; }
        };
        let bpm = analysis.bpm;
        if let Err(error) = self.editor.apply_audio_tempo(&[(track_id, analysis)]) {
            self.error = Some(error);
            return;
        }
        self.status = format!("{}: {:.2} BPM", crate::i18n::t("Detected tempo"), bpm);
    }

    pub fn select_detected_tempo(&mut self, track_id: EntityId, bpm_hint: f64) {
        if self.editor.is_editing() {
            return;
        }
        let Some(clip) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == track_id)
            .and_then(|t| t.instrumental.as_ref())
            .and_then(|i| i.clip.as_ref())
            .cloned()
        else {
            return;
        };
        let (refined_bpm, beat_locations) =
            if let Some(asset) = self.synthesis.instrumentals.asset(&clip.path) {
                rynthvx::audio_analysis::track_beats_for_bpm(
                    &asset.audio,
                    bpm_hint,
                    0.0,
                )
            } else {
                (bpm_hint, clip.beat_locations)
            };
        self.editor.begin(crate::i18n::t("Select Tempo"));
        if let Some(target_clip) = self
            .editor
            .project
            .tracks
            .iter_mut()
            .find(|t| t.id == track_id)
            .and_then(|t| t.instrumental.as_mut())
            .and_then(|i| i.clip.as_mut())
        {
            target_clip.bpm = refined_bpm;
            target_clip.beat_locations = beat_locations;
        }
        self.editor.finish();
        self.status = format!("{}: {:.2} BPM", crate::i18n::t("Selected tempo"), refined_bpm);
    }

    pub fn apply_tempo_to_project(&mut self, bpm: f64) {
        match self.editor.set_tempo(0, bpm) {
            Ok(()) => {
                self.status = format!("{}: {:.2} BPM", crate::i18n::t("Applied tempo to project"), bpm);
            }
            Err(error) => {
                self.error = Some(error);
            }
        }
    }

    pub fn open_extract_notes(&mut self, track_id: EntityId, ctx: &Context) {
        let Some(track) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == track_id)
        else {
            return;
        };
        let Some(_clip) = track.instrumental.as_ref().and_then(|i| i.clip.as_ref()) else {
            return;
        };
        self.synthesis.instrumentals.reconcile(&self.editor.project, ctx);
        self.extract_notes = Some(ExtractNotesState {
            track_id,
            track_name: track.name.clone(),
            options: rynthvx::audio_analysis::ExtractNotesOptions::default(),
            engine: self.preferences.extract_engine,
            game_model: self.preferences.game_model,
            game_device: self.preferences.game_device,
            game_presence_threshold: self.preferences.game_presence_threshold,
            comparison: None,
            compare: false,
            phase: ExtractNotesPhase::Ready,
            error: None,
            notice: None,
            external: self.preferences.alignment.enabled
                && self.synthesis.library.settings.experiments.enabled,
            lyrics: String::new(),
            snap: true,
            cancel: Arc::default(),
            progress: rynthvx::audio_analysis::ExtractUpdate::default(),
            started: None,
            preview: None,
        });
    }

    pub fn begin_extract_notes(&mut self, ctx: &Context) {
        let Some(mut state) = self.extract_notes.take() else {
            return;
        };
        let Some(clip) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == state.track_id)
            .and_then(|t| t.instrumental.as_ref())
            .and_then(|i| i.clip.as_ref())
            .cloned()
        else {
            return;
        };
        let Some(asset) = self.synthesis.instrumentals.asset(&clip.path) else {
            self.synthesis.instrumentals.reconcile(&self.editor.project, ctx);
            state.error = Some("Audio is still loading, please try again shortly.".into());
            self.extract_notes = Some(state);
            return;
        };
        let mut audio = (*asset.audio).clone();
        // Honor track clip timing so extracted notes align to project timeline
        if let Ok(shifted) = crate::synthesis::audio::RenderedAudio::new(
            audio.sample_rate(),
            clip.onset_seconds,
            audio.layout(),
            audio.samples().to_vec(),
        ) {
            audio = shifted;
        }
        let settings = self.preferences.alignment.clone();
        if state.external
            && !(settings.enabled && self.synthesis.library.settings.experiments.enabled)
        {
            state.error = Some("Enable TIFA + GAME in experimental settings.".into());
            self.extract_notes = Some(state);
            return;
        }
        let options = state.options.clone();
        let model_directory = self.preferences.audio2score_model_directory.clone();
        let external = state.external.then(|| (state.lyrics.clone(), state.snap));
        let time = self.editor.project.time.clone();
        let origin = clip.onset_seconds;
        // A fresh flag per run, so a cancelled run cannot stop the next one.
        state.cancel = Arc::default();
        state.error = None;
        state.notice = None;
        state.progress = rynthvx::audio_analysis::ExtractUpdate::default();
        state.started = Some(std::time::Instant::now());
        let cancel = Arc::clone(&state.cancel);
        let wake = ctx.clone();
        let (tx, rx) = mpsc::channel::<ExtractJobEvent>();
        if external.is_some() {
            let (lyrics, snap) = external.unwrap();
            state.preview = None;
            std::thread::spawn(move || {
                let result = rynthvx::audio_analysis::alignment::extract(
                    &settings,
                    &audio,
                    origin,
                    options.language,
                    &lyrics,
                    &time,
                    snap,
                    &cancel,
                );
                let _ = tx.send(ExtractJobEvent::Done(result));
                wake.request_repaint();
            });
        } else {
            // The preview track exists for the whole run so detected notes
            // appear in the piano roll as soon as each batch is ready.
            state.preview = self.editor.begin_extracted_preview(options.language);
            state.compare = false;
            let tx = Arc::new(std::sync::Mutex::new(tx));
            let update_tx = Arc::clone(&tx);
            let repaint = ctx.clone();
            let on_update = move |update: rynthvx::audio_analysis::ExtractUpdate| {
                if let Ok(sender) = update_tx.lock() {
                    let _ = sender.send(ExtractJobEvent::Update(update));
                }
                repaint.request_repaint();
            };
            let done_tx = Arc::clone(&tx);
            // Choose DirectML GPU, CPU, or the SynthV fallback. ONNX Runtime and
            // DirectML load only here, when GAME is first used, so startup stays
            // safe on pre-AVX2 CPUs such as Ivy Bridge.
            let directml_error = if state.engine == rynthvx::audio_analysis::ExtractEngine::Game
                && state.game_device == rynthvx::audio_analysis::game::GameDevice::Gpu
            {
                rynthvx::audio_analysis::game::directml_preflight().err()
            } else {
                None
            };
            if let Some(error) = &directml_error {
                crate::logging::log("audio2score", &format!("DirectML preflight unavailable: {error}"));
            }
            let directml_ok = state.engine == rynthvx::audio_analysis::ExtractEngine::Game
                && state.game_device == rynthvx::audio_analysis::game::GameDevice::Gpu
                && directml_error.is_none();
            let plan = rynthvx::audio_analysis::game::plan_extraction(
                state.engine,
                state.game_device,
                rynthvx::audio_analysis::game::is_compiled(),
                directml_ok,
                rynthvx::audio_analysis::game::runtime_cpu_supported(),
            );
            if let Some(message) = plan.notice {
                crate::logging::log("audio2score", &format!("GAME device selection: {message}"));
                state.notice = Some(message.to_owned());
            }
            state.engine = plan.engine;
            if plan.engine == rynthvx::audio_analysis::ExtractEngine::Game {
                let device = match plan.backend {
                    Some(rynthvx::audio_analysis::game::GameBackend::Cpu) => {
                        rynthvx::audio_analysis::game::GameDevice::Cpu
                    }
                    _ => state.game_device,
                };
                let game_options = rynthvx::audio_analysis::game::GameOptions {
                    model: state.game_model,
                    language: options.language,
                    presence_threshold: state.game_presence_threshold.clamp(0.0, 1.0),
                    transfer_pitch: options.transfer_pitch,
                    pitch_correction: options.pitch_correction,
                    device,
                    ..Default::default()
                };
                std::thread::spawn(move || {
                    let result = rynthvx::audio_analysis::game::extract_notes(
                        &audio,
                        &game_options,
                        Some(cancel.as_ref()),
                        Some(&on_update),
                    );
                    if let Ok(sender) = done_tx.lock() {
                        let _ = sender.send(ExtractJobEvent::Done(result));
                    }
                    wake.request_repaint();
                });
            } else {
                std::thread::spawn(move || {
                    let result = rynthvx::audio_analysis::extract_notes_from_audio_with_progress_and_model_directory(
                        &audio,
                        &options,
                        model_directory.as_deref(),
                        Some(cancel.as_ref()),
                        Some(&on_update),
                    );
                    if let Ok(sender) = done_tx.lock() {
                        let _ = sender.send(ExtractJobEvent::Done(result));
                    }
                    wake.request_repaint();
                });
            }
        }
        state.phase = ExtractNotesPhase::Running(rx);
        self.extract_notes = Some(state);
        self.status = crate::i18n::t("Extracting notes from audio...").into();
    }

    pub fn poll_extract_notes(&mut self) {
        let Some(mut state) = self.extract_notes.take() else {
            return;
        };
        let mut events = Vec::new();
        if let ExtractNotesPhase::Running(rx) = &state.phase {
            loop {
                match rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        events.push(ExtractJobEvent::Disconnected);
                        break;
                    }
                }
            }
        }
        let mut finished = false;
        let mut keep_open = true;
        for event in events {
            if finished {
                break;
            }
            match event {
                ExtractJobEvent::Update(update) => {
                    state.progress = update.clone();
                    if let Some(notice) = update.notice {
                        state.notice = Some(notice.to_owned());
                    }
                    if let (Some((track, group)), Some(notes)) =
                        (state.preview.as_ref(), update.notes)
                    {
                        let partial = rynthvx::audio_analysis::ExtractedScore {
                            notes,
                            pitch_curve_cents: Vec::new(),
                            detected_language: update.detected_language,
                        };
                        self.editor
                            .update_extracted_preview(*track, group, &partial);
                    }
                }
                ExtractJobEvent::Done(result) => {
                    finished = true;
                    match result {
                        Ok(score) => {
                            let count = score.notes.len();
                            if let Some((track, group)) = state.preview.take() {
                                self.editor.update_extracted_preview(track, &group, &score);
                                self.editor.finish_extracted_preview();
                            } else {
                                self.editor.insert_extracted_notes(&score);
                            }
                            let mut status = crate::lformat!("Extracted {} notes", count);
                            if let Some(notice) = &state.notice {
                                status = format!("{status} · {}", crate::i18n::message(notice));
                            }
                            self.status = status.into();
                            keep_open = false;
                        }
                        Err(error) => {
                            if state.preview.take().is_some() {
                                self.editor.cancel_extracted_preview();
                            }
                            if state.cancel.load(Ordering::Relaxed) {
                                self.status = crate::i18n::t("Note extraction cancelled").into();
                                keep_open = false;
                            } else {
                                state.phase = ExtractNotesPhase::Ready;
                                state.error = Some(error);
                                keep_open = true;
                            }
                        }
                    }
                }
                ExtractJobEvent::Comparison(result) => {
                    finished = true;
                    state.compare = false;
                    state.phase = ExtractNotesPhase::Ready;
                    match result {
                        Ok(report) => {
                            crate::logging::log(
                                "audio2score",
                                &format!(
                                    "compare: synthv={:.0} ms [{}] game={:.0} ms [{}] synthv_notes={} game_notes={} starts_over_50ms={} pitch_over_50cents={}",
                                    report.synthv_elapsed_ms,
                                    report.synthv_device_label,
                                    report.game_elapsed_ms,
                                    report.game_device_label,
                                    report.synthv_note_count,
                                    report.game_note_count,
                                    report.onset_mismatch_50ms,
                                    report.pitch_mismatch_50cents
                                ),
                            );
                            state.comparison = Some(report);
                        }
                        Err(error) => {
                            if state.cancel.load(Ordering::Relaxed) || error.contains("cancelled") {
                                self.status = crate::i18n::t("Note extraction cancelled").into();
                            } else {
                                state.error = Some(error);
                            }
                        }
                    }
                    keep_open = true;
                }
                ExtractJobEvent::Disconnected => {
                    finished = true;
                    state.compare = false;
                    if state.preview.take().is_some() {
                        self.editor.cancel_extracted_preview();
                    }
                    state.phase = ExtractNotesPhase::Ready;
                    state.error = Some("Note extraction thread stopped unexpectedly".into());
                    keep_open = true;
                }
            }
        }
        if keep_open {
            self.extract_notes = Some(state);
        }
    }

    /// Runs SynthV audio2score and GAME on the same audio and opens the report.
    /// The project is not changed until the user applies one result.
    pub fn begin_compare_engines(&mut self, ctx: &Context) {
        let Some(mut state) = self.extract_notes.take() else {
            return;
        };
        if matches!(state.phase, ExtractNotesPhase::Running(_)) || self.editor.is_editing() {
            self.extract_notes = Some(state);
            return;
        }
        if !rynthvx::audio_analysis::game::is_compiled() {
            state.error = Some(rynthvx::audio_analysis::game::missing_build_message().into());
            self.extract_notes = Some(state);
            return;
        }
        if !rynthvx::audio_analysis::game::model_installed(state.game_model) {
            state.error = Some("Download the GAME model to use this engine.".into());
            self.extract_notes = Some(state);
            return;
        }
        let directml_error = if state.game_device == rynthvx::audio_analysis::game::GameDevice::Gpu {
            rynthvx::audio_analysis::game::directml_preflight().err()
        } else {
            None
        };
        if let Some(error) = &directml_error {
            crate::logging::log("audio2score", &format!("DirectML preflight unavailable: {error}"));
        }
        let directml_ok = state.game_device == rynthvx::audio_analysis::game::GameDevice::Gpu
            && directml_error.is_none();
        let plan = rynthvx::audio_analysis::game::plan_extraction(
            rynthvx::audio_analysis::ExtractEngine::Game,
            state.game_device,
            rynthvx::audio_analysis::game::is_compiled(),
            directml_ok,
            rynthvx::audio_analysis::game::runtime_cpu_supported(),
        );
        let Some(backend) = plan.backend else {
            state.error = Some(
                plan.notice
                    .unwrap_or(rynthvx::audio_analysis::game::cpu_requirement_message())
                    .into(),
            );
            self.extract_notes = Some(state);
            return;
        };
        let game_device = match backend {
            rynthvx::audio_analysis::game::GameBackend::Cpu => rynthvx::audio_analysis::game::GameDevice::Cpu,
            rynthvx::audio_analysis::game::GameBackend::DirectMl => rynthvx::audio_analysis::game::GameDevice::Gpu,
        };
        let adapter_name = if backend == rynthvx::audio_analysis::game::GameBackend::DirectMl {
            rynthvx::audio_analysis::game::directml_device_name()
        } else {
            None
        };
        let game_device_label = rynthvx::audio_analysis::game::backend_label(backend, adapter_name.as_deref());
        let Some(clip) = self
            .editor
            .project
            .tracks
            .iter()
            .find(|t| t.id == state.track_id)
            .and_then(|t| t.instrumental.as_ref())
            .and_then(|i| i.clip.as_ref())
            .cloned()
        else {
            self.extract_notes = Some(state);
            return;
        };
        let Some(asset) = self.synthesis.instrumentals.asset(&clip.path) else {
            self.synthesis.instrumentals.reconcile(&self.editor.project, ctx);
            state.error = Some("Audio is still loading, please try again shortly.".into());
            self.extract_notes = Some(state);
            return;
        };
        let mut audio = (*asset.audio).clone();
        if let Ok(shifted) = crate::synthesis::audio::RenderedAudio::new(
            audio.sample_rate(),
            clip.onset_seconds,
            audio.layout(),
            audio.samples().to_vec(),
        ) {
            audio = shifted;
        }
        let options = state.options.clone();
        let model_directory = self.preferences.audio2score_model_directory.clone();
        let game_options = rynthvx::audio_analysis::game::GameOptions {
            model: state.game_model,
            language: options.language,
            presence_threshold: state.game_presence_threshold.clamp(0.0, 1.0),
            transfer_pitch: options.transfer_pitch,
            pitch_correction: options.pitch_correction,
            device: game_device,
            ..Default::default()
        };
        state.cancel = Arc::default();
        state.error = None;
        state.notice = plan.notice.map(str::to_owned);
        state.compare = true;
        state.comparison = None;
        state.preview = None;
        state.progress = rynthvx::audio_analysis::ExtractUpdate::default();
        state.started = Some(std::time::Instant::now());
        let cancel = Arc::clone(&state.cancel);
        let wake = ctx.clone();
        let (tx, rx) = mpsc::channel::<ExtractJobEvent>();
        let tx = Arc::new(std::sync::Mutex::new(tx));
        let make_cb = |base: f32, span: f32, tx: Arc<std::sync::Mutex<mpsc::Sender<ExtractJobEvent>>>, wake: Context| {
            move |update: rynthvx::audio_analysis::ExtractUpdate| {
                let mut update = update;
                update.percent = base + update.percent.clamp(0.0, 100.0) / 100.0 * span;
                update.notes = None;
                if let Ok(sender) = tx.lock() {
                    let _ = sender.send(ExtractJobEvent::Update(update));
                }
                wake.request_repaint();
            }
        };
        let synthv_cb = make_cb(0.0, 50.0, Arc::clone(&tx), ctx.clone());
        let game_cb = make_cb(50.0, 50.0, Arc::clone(&tx), ctx.clone());
        let done_tx = Arc::clone(&tx);
        std::thread::spawn(move || {
            let synthv_start = std::time::Instant::now();
            let synthv = rynthvx::audio_analysis::extract_notes_from_audio_with_progress_and_model_directory(
                &audio,
                &options,
                model_directory.as_deref(),
                Some(cancel.as_ref()),
                Some(&synthv_cb),
            );
            let synthv_ms = synthv_start.elapsed().as_secs_f64() * 1000.0;
            let result = if cancel.load(Ordering::Relaxed) {
                Err("Note extraction cancelled".to_string())
            } else {
                let game_start = std::time::Instant::now();
                let game = rynthvx::audio_analysis::game::extract_notes(
                    &audio,
                    &game_options,
                    Some(cancel.as_ref()),
                    Some(&game_cb),
                );
                let game_ms = game_start.elapsed().as_secs_f64() * 1000.0;
                match (synthv, game) {
                    (Ok(synthv), Ok(game)) => Ok(rynthvx::audio_analysis::game::compare_scores_on(
                        synthv,
                        game,
                        synthv_ms,
                        game_ms,
                        "CPU",
                        &game_device_label,
                    )),
                    (Err(error), _) | (_, Err(error)) => Err(error),
                }
            };
            if let Ok(sender) = done_tx.lock() {
                let _ = sender.send(ExtractJobEvent::Comparison(result));
            }
            wake.request_repaint();
        });
        state.phase = ExtractNotesPhase::Running(rx);
        self.extract_notes = Some(state);
        self.status = crate::i18n::t("Comparing engines...").into();
    }

    /// Applies one engine's comparison result as a new extracted track.
    pub fn apply_comparison(&mut self, engine: rynthvx::audio_analysis::ExtractEngine) {
        let Some(mut state) = self.extract_notes.take() else {
            return;
        };
        let Some(report) = state.comparison.take() else {
            self.extract_notes = Some(state);
            return;
        };
        if self.editor.is_editing() {
            state.comparison = Some(report);
            self.extract_notes = Some(state);
            return;
        }
        let score = match engine {
            rynthvx::audio_analysis::ExtractEngine::SynthV => report.synthv,
            rynthvx::audio_analysis::ExtractEngine::Game => report.game,
        };
        let count = score.notes.len();
        self.editor.insert_extracted_notes(&score);
        self.status = crate::lformat!("Extracted {} notes", count);
        // The dialog closes after applying; the other comparison result stays only in the log.
    }

    pub fn start_game_download(&mut self, variant: rynthvx::audio_analysis::GameModelVariant, ctx: &Context) {
        if self.game_download.is_some() {
            return;
        }
        match rynthvx::audio_analysis::game::start_download(variant, ctx) {
            Ok(job) => self.game_download = Some(job),
            Err(error) => {
                if let Some(state) = &mut self.extract_notes {
                    state.error = Some(error);
                } else {
                    self.error = Some(error);
                }
            }
        }
    }

    pub fn poll_game_download(&mut self, ctx: &Context) {
        let Some(job) = &self.game_download else {
            return;
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
        let variant = job.variant;
        let Some(result) = job.try_finish() else {
            return;
        };
        self.game_download = None;
        match result {
            Ok(path) => {
                self.preferences.game_model = variant;
                if let Some(state) = &mut self.extract_notes {
                    state.game_model = variant;
                    state.error = None;
                }
                self.status = format!("{}: {}", crate::i18n::t("GAME model installed"), path.display());
            }
            Err(error) => {
                if !error.contains("cancelled")
                    && let Some(state) = &mut self.extract_notes
                {
                    state.error = Some(error);
                } else if !error.contains("cancelled") {
                    self.error = Some(error);
                }
            }
        }
        ctx.request_repaint();
    }
}

pub struct ExtractNotesState {
    pub track_id: EntityId,
    pub track_name: String,
    pub options: rynthvx::audio_analysis::ExtractNotesOptions,
    pub engine: rynthvx::audio_analysis::ExtractEngine,
    pub game_model: rynthvx::audio_analysis::GameModelVariant,
    pub game_device: rynthvx::audio_analysis::game::GameDevice,
    pub game_presence_threshold: f32,
    /// Side-by-side comparison report; shown in its own report dialog.
    pub comparison: Option<rynthvx::audio_analysis::ComparisonReport>,
    /// True while the comparison worker is running.
    pub compare: bool,
    pub phase: ExtractNotesPhase,
    pub error: Option<String>,
    /// Non-fatal message, for example a fallback from GAME to SynthV.
    pub notice: Option<String>,
    /// Transcribe with the experimental GAME and TIFA tools.
    pub external: bool,
    pub lyrics: String,
    pub snap: bool,
    pub(crate) cancel: Arc<AtomicBool>,
    pub progress: rynthvx::audio_analysis::ExtractUpdate,
    /// Start time of the running extraction, used for the live ticking timers.
    pub started: Option<std::time::Instant>,
    /// Track and group id of the live preview track while notes stream in.
    pub(crate) preview: Option<(EntityId, String)>,
}

impl Drop for ExtractNotesState {
    // Closing the dialog stops any transcription still running.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub enum ExtractJobEvent {
    Update(rynthvx::audio_analysis::ExtractUpdate),
    Done(Result<rynthvx::audio_analysis::ExtractedScore, String>),
    Comparison(Result<rynthvx::audio_analysis::ComparisonReport, String>),
    Disconnected,
}

pub enum ExtractNotesPhase {
    Ready,
    Running(mpsc::Receiver<ExtractJobEvent>),
}
