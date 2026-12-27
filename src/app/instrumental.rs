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
            phase: ExtractNotesPhase::Ready,
            error: None,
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
        let external = state.external.then(|| (state.lyrics.clone(), state.snap));
        let time = self.editor.project.time.clone();
        let origin = clip.onset_seconds;
        // A fresh flag per run, so a cancelled run cannot stop the next one.
        state.cancel = Arc::default();
        state.error = None;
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
            std::thread::spawn(move || {
                let result = rynthvx::audio_analysis::extract_notes_from_audio_with_progress(
                    &audio,
                    &options,
                    Some(cancel.as_ref()),
                    Some(&on_update),
                );
                if let Ok(sender) = done_tx.lock() {
                    let _ = sender.send(ExtractJobEvent::Done(result));
                }
                wake.request_repaint();
            });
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
                            self.status = crate::lformat!("Extracted {} notes", count);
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
                ExtractJobEvent::Disconnected => {
                    finished = true;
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
}

pub struct ExtractNotesState {
    pub track_id: EntityId,
    pub track_name: String,
    pub options: rynthvx::audio_analysis::ExtractNotesOptions,
    pub phase: ExtractNotesPhase,
    pub error: Option<String>,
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
    Disconnected,
}

pub enum ExtractNotesPhase {
    Ready,
    Running(mpsc::Receiver<ExtractJobEvent>),
}
