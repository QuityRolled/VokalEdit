mod language_detection;
mod editing_preferences;
mod export;
pub mod first_run;
mod instrumental;
mod library_install;
mod clipboard;
mod midi;
mod plugin;
mod recording;
mod missing_voices;
mod project_import;
mod project_drop;
pub(crate) mod drop_import;
mod project_save;
mod utau_scan;
pub(crate) mod utau_install;
mod recovery;
mod transport_preferences;
mod voice;
mod sv1_mode_switch;
pub use midi::{MidiImport, MidiImportMode, MidiImportPhase};
pub use instrumental::ExtractNotesPhase;
pub use first_run::FirstRun;
pub use recording::Recording;

fn blank_project(instrument: bool)->Project {
    let mut project=Project::default();
    let track = &mut project.tracks[0];
    track.name = format!("{} 1", crate::i18n::t(if instrument { "Instrument Track" } else { "Unnamed Track" }));
    if instrument {
        track.instrument = Some(Default::default());
        track.disp_color = TrackColor::from_rgb(72, 156, 229);
    }
    project.render_config.insert("filename".into(),crate::i18n::t("untitled").into());
    project
}

use crate::{
    editor::Editor,
    model::*,
    storage, synthesis,
    ui::{self, state::ViewState},
};
use eframe::egui::*;
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub enum FileAction {
    New,
    Open,
    ImportMidi,
    Close,
    OpenPath(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UpdateRestartStep {
    SavePrompt,
    DiscardWarning,
}
pub struct App {
    pub recording: Recording,
    pub editor: Editor,
    pub synthesis: synthesis::runtime::Runtime,
    pub view: ViewState,
    pub preferences: ui::settings::Preferences,
    pub graphics: ui::settings::GraphicsInfo,
    pub preset_library: ui::voice_library::PresetLibrary,
    language_detection: language_detection::State,
    sv1_mode_switch: Option<sv1_mode_switch::Pending>,
    pub copied_voice_preset: Option<crate::editor::VoicePreset>,
    pub control_presets:ui::presets::State,
    pub scripts:ui::scripts::State,
    pub path: Option<PathBuf>,
    pub error: Option<String>,
    pub settings: bool,
    pub appearance: ui::settings::Appearance,
    /// GPU of the main window, shared with offscreen rendering.
    pub gpu: Option<eframe::egui_wgpu::RenderState>,
    pub voice_manager: bool,
    pub instrument_manager: bool,
    pub library_install: library_install::LibraryInstall,
    pub first_run: Option<FirstRun>,
    pub instrument_mixer:bool,
    pub resource_picker_requested: bool,
    pub utau_scan: Option<crate::synthesis::voice::scan::UtauScanJob>,
    pub utau_install: Option<utau_install::UtauInstallJob>,
    pub utau_install_prompt: Option<utau_install::UtauInstallPrompt>,
    restore_remembered_utau: bool,
    pub unison_split: Option<ui::unison_split::Dialog>,
    pub instrument_rewrite:Option<ui::instruments::rewrite::Job>,
    pub rocoflex: ui::rocoflex::Integration,
    pub voice_finetuning: ui::voice_finetuning::VoiceFinetuningState,
    pub about: bool,
    pub neural_tuner: ui::neural_tuner::State,
    pub dynamics_selection: ui::instruments::dynamics::Selection,
    pub piano_tool: ui::piano::Tool,
    pub piano_anchor: ui::piano::AnchorSelection,
    pub parameter_lane: ui::lanes::ParameterSelection,
    pub phoneme_focus: Option<(EntityId, Option<EntityId>)>,
    pub show_pitch: bool,
    pub show_waveform: bool,
    pub show_retakes: bool,
    pub show_time_tracks: bool,
    pub piano_collapsed: bool,
    pub piano_audition: ui::piano::KeyboardAudition,
    pub view_pan: ui::view_pan::ViewPan,
    pub gesture: Option<ui::piano::Gesture>,
    pub group_gesture: Option<ui::group_edit::GroupGesture>,
    pub audio_drag: Option<ui::instrumental::AudioDrag>,
    pub audio_import: Option<instrumental::AudioImport>,
    pub drop_audio_import: Option<instrumental::DropAudioImport>,
    pending_drop_audio: Vec<(PathBuf, f64)>,
    pub tempo_detection: Option<instrumental::TempoDetection>,
    pub extract_notes: Option<instrumental::ExtractNotesState>,
    pub midi_import: Option<MidiImport>,
    project_import: Option<project_import::Import>,
    vocal_export: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    dropped_project: Option<PathBuf>,
    pub rename: Option<ui::rename::Rename>,
    pub time_edit: Option<ui::time_edit::TimeEdit>,
    pub seek_measure: Option<ui::transport::seek_measure::SeekMeasure>,
    pub bpm_edit: Option<ui::tempo_input::BpmEdit>,
    pub lyric: Option<ui::piano::LyricEdit>,
    pub fill_lyrics: Option<ui::fill_lyrics::FillLyrics>,
    pub modify_dialog: Option<ui::modify_dialogs::ModifyDialog>,
    pub pending: Option<FileAction>,
    pending_update_restart: Option<UpdateRestartStep>,
    pub confirm_clear_cache: bool,
    pub allow_close: bool,
    pub status: String,
    context: Context,
    bridge: crate::agent_bridge::Bridge,
    settings_path: Option<PathBuf>,
    last_layout: String,
    last_preferences: Option<String>,
    last_persist: Instant,
    recovery: recovery::RecoveryState,
    window_title: String,
    pending_open_dialog: Option<mpsc::Receiver<Option<PathBuf>>>,
    pub host: Arc<crate::plugin::PluginHostBridge>,
    host_was_playing: bool,
    last_host_ticks: Option<i64>,
    display_host_position: Option<i64>,
    pub missing_external_project: Option<PathBuf>,
    pub ara_bridge_dialog: bool,
    last_synced_plugin_revision: Option<u64>,
    window_motion: ui::window_motion::WindowMotion,
}
impl App {
    pub(crate) fn egui_context(&self) -> &Context {
        &self.context
    }

    fn poll_agent_bridge(&mut self, ctx: &Context) {
        if let Err(e) = self.bridge.configure(self.preferences.agent_bridge, ctx) {
            self.error = Some(e);
        }
        if let Some(call) = self.bridge.next() {
            let busy = self.recording.active() || self.recording.has_dialog()
                || self.editor.is_editing() || self.gesture.is_some() || self.group_gesture.is_some()
                || self.pending.is_some() || self.lyric.is_some() || self.fill_lyrics.is_some()
                || self.rename.is_some() || self.project_import.is_some() || self.midi_import.is_some()
                || self.audio_drag.is_some() || self.audio_import.is_some() || self.drop_audio_import.is_some()
                || !self.pending_drop_audio.is_empty() || self.dropped_project.is_some()
                || self.bpm_edit.is_some() || self.time_edit.is_some() || self.settings || self.about
                || self.voice_manager || self.instrument_manager || self.instrument_mixer || self.unison_split.is_some() || self.modify_dialog.is_some()
                || self.control_presets.is_naming() || self.preset_library.is_naming()
                || self.synthesis.context_import.dialog.is_some() || self.rocoflex.owns_keyboard(ctx)
                || self.error.is_some() || self.scripts.has_dialog() || Popup::is_any_open(ctx);
            call.answer(&mut self.editor, &self.synthesis, busy);
        }
    }

    /// Menu, transport, workspace and status bar filling `ui`. Also used to render
    /// theme thumbnails into an offscreen context.
    pub fn draw_layout(&mut self, ui: &mut Ui, seeked: bool) {
        let rect = ui.max_rect();
        ui::panels::controls::seed_collapsed(ui.ctx(), &self.preferences.collapsed_sections);
        let phone = ui::phone_mode(ui);
        ui.painter().rect_filled(rect, 0, ui::theme::BACKGROUND());
        let hero = Rect::from_min_size(rect.min, vec2(rect.width(), 140.0));
        ui::theme::gradient_rounded_rect(ui.painter(), hero, 0.0, ui::theme::HERO_TOP(), ui::theme::BACKGROUND(), 90.0);
        let menu_height = if phone { 44.0 } else { 27.0 };
        let menu = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + menu_height));
        ui::chrome::menus(self, &mut ui::child(ui, menu, "menu"));
        if phone {
            // Phone mode: the main toolbar sits at the bottom and the piano roll fills the rest.
            let transport_height = 68.0;
            let transport = Rect::from_min_max(
                pos2(rect.left(), rect.bottom() - transport_height),
                rect.max,
            );
            let work = Rect::from_min_max(
                pos2(rect.left() + 2.0, menu.bottom() + 2.0),
                pos2(rect.right() - 2.0, transport.top() - 2.0),
            );
            ui::status_bar::begin_frame(ui);
            ui::workspace::show(self, &mut ui::child(ui, work, "workspace"), seeked);
            ui::transport::show(self, &mut ui::child(ui, transport, "transport"));
            return;
        }
        let transport = Rect::from_min_max(
            pos2(rect.left(), menu.bottom()),
            pos2(rect.right(), menu.bottom() + 44.0),
        );
        ui::transport::show(self, &mut ui::child(ui, transport, "transport"));
        let status_height = if self.preferences.show_status_bar {
            23.0
        } else {
            0.0
        };
        let status = Rect::from_min_max(pos2(rect.left(), rect.bottom() - status_height), rect.max);
        let work = Rect::from_min_max(
            pos2(rect.left() + 5.0, transport.bottom()),
            pos2(rect.right() - 5.0, status.top() - 4.0),
        );
        ui::status_bar::begin_frame(ui);
        ui::workspace::show(self, &mut ui::child(ui, work, "workspace"),seeked);
        if self.preferences.show_status_bar {
            let mut status_ui = ui::child(ui, status.shrink2(vec2(8.0, 1.0)), "status");
            ui::status_bar::show(self, &mut status_ui);
        }
    }
    /// Cheap skeleton shown only while the window is being moved or resized.
    /// It uses flat theme fills and window geometry, with no text shaping,
    /// layout, piano roll, waveform or analysis work.
    fn draw_motion_skeleton(&self, ui: &Ui) {
        let rect = ui.max_rect();
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, ui::theme::BACKGROUND());
        let top = if ui::title_bar::enabled() && !self.host.is_plugin() {
            let bar = Rect::from_min_size(rect.min, vec2(rect.width(), ui::title_bar::HEIGHT));
            painter.rect_filled(bar, 0.0, ui::theme::SURFACE());
            painter.line_segment(
                [bar.left_bottom(), bar.right_bottom()],
                Stroke::new(1.0, ui::theme::BORDER()),
            );
            bar.bottom()
        } else {
            rect.top()
        };
        let phone = ui::phone_mode(ui);
        let menu_height = if phone { 44.0 } else { 27.0 };
        let menu = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), menu_height));
        painter.rect_filled(menu, 0.0, ui::theme::SURFACE());
        if phone {
            let transport = Rect::from_min_max(
                pos2(rect.left(), rect.bottom() - 68.0),
                rect.max,
            );
            painter.rect_filled(transport, 0.0, ui::theme::PANEL());
            let work = Rect::from_min_max(
                pos2(rect.left() + 2.0, menu.bottom() + 2.0),
                pos2(rect.right() - 2.0, transport.top() - 2.0),
            );
            painter.rect_filled(work, 0.0, ui::theme::PANEL());
            painter.rect_stroke(
                work,
                0.0,
                Stroke::new(1.0, ui::theme::BORDER()),
                StrokeKind::Inside,
            );
            return;
        }
        let transport = Rect::from_min_size(
            pos2(rect.left(), menu.bottom()),
            vec2(rect.width(), 44.0),
        );
        painter.rect_filled(transport, 0.0, ui::theme::SURFACE());
        let status_height = if self.preferences.show_status_bar { 23.0 } else { 0.0 };
        let status = Rect::from_min_max(
            pos2(rect.left(), rect.bottom() - status_height),
            rect.max,
        );
        if status_height > 0.0 {
            painter.rect_filled(status, 0.0, ui::theme::SURFACE());
        }
        let work = Rect::from_min_max(
            pos2(rect.left() + 5.0, transport.bottom()),
            pos2(rect.right() - 5.0, status.top() - 4.0),
        );
        if work.is_positive() {
            painter.rect_filled(work, 0.0, ui::theme::PANEL());
            painter.rect_stroke(
                work,
                0.0,
                Stroke::new(1.0, ui::theme::BORDER()),
                StrokeKind::Inside,
            );
        }
    }

    pub fn new(
        cc: &eframe::CreationContext<'_>,
        path: Option<PathBuf>,
        preferences: ui::settings::Preferences,
        preferences_error: Option<String>,
        graphics_backend: ui::settings::GraphicsBackend,
    ) -> Self {
        #[cfg(target_os = "macos")]
        rynthvx::platform::macos::route_quit_through_close();
        Self::new_in_context(
            &cc.egui_ctx,
            cc.wgpu_render_state.clone(),
            crate::plugin::PluginHostBridge::standalone(),
            path,
            preferences,
            preferences_error,
            graphics_backend,
        )
    }

    pub fn new_in_context(
        egui_ctx: &Context,
        gpu: Option<eframe::egui_wgpu::RenderState>,
        host: Arc<crate::plugin::PluginHostBridge>,
        path: Option<PathBuf>,
        mut preferences: ui::settings::Preferences,
        preferences_error: Option<String>,
        graphics_backend: ui::settings::GraphicsBackend,
    ) -> Self {
        egui_extras::install_image_loaders(egui_ctx);
        ui::theme::install(egui_ctx);
        crate::i18n::set_language(preferences.language);
        let mut error = ui::theme::fonts(egui_ctx).err();
        if error.is_none() {
            error = rynthvx::platform::take_migration_notice();
        }
        let settings_path = match rynthvx::settings_store::path("workspace.json") {
            Ok(path) => Some(path),
            Err(message) => {
                error = Some(message);
                None
            }
        };
        let mut view = ViewState::default();
        if let Some(path) = settings_path.as_ref().filter(|path| path.exists()) {
            match std::fs::read(path)
                .map_err(|e| e.to_string())
                .and_then(|b| serde_json::from_slice::<ViewState>(&b).map_err(|e| e.to_string()))
            {
                Ok(mut v) if v.valid() => {
                    for l in &mut v.lanes {
                        l.id = new_id();
                    }
                    v.instrument_lanes.curve.id = new_id();
                    view = v;
                }
                Ok(_) => error = Some(crate::i18n::t("Saved workspace dimensions or structure are invalid; the layout has been reset").into()),
                Err(e) => error = Some(crate::lformat!("Could not read workspace: {e}")),
            }
        }
        let preferences_loaded = preferences_error.is_none();
        if let Some(message) = preferences_error {
            error = Some(message);
        }
        let device_at_start = preferences.compute_device.clone();
        let current_adapter = gpu.as_ref().map(|state| state.adapter.get_info());
        let graphics = ui::settings::GraphicsInfo::new(graphics_backend, device_at_start, current_adapter);
        preferences.apply(egui_ctx);
        egui_ctx.options_mut(|options| {
            options.zoom_with_keyboard = false;
            #[cfg(not(target_os = "macos"))]
            options.quit_shortcuts.clear();
        });
        let last_preferences = preferences_loaded.then(||
            serde_json::to_string_pretty(&preferences).expect("valid interface preferences"));
        let mut synthesis = synthesis::runtime::Runtime::new(egui_ctx.clone());
        if host.is_plugin() {
            synthesis.set_plugin_host(Arc::clone(&host));
        } else if preferences.midi_input == crate::plugin::VIRTUAL_MIDI_PORT {
            preferences.midi_input.clear();
        }
        let mut app = Self {
            recording: Recording::default(),
            editor: Editor::new(blank_project(preferences.default_instrument_track)),
            synthesis,
            view,
            preferences,
            graphics,
            preset_library: Default::default(),
            copied_voice_preset: None,
            language_detection: Default::default(),
            sv1_mode_switch: None,
            control_presets:Default::default(),
            scripts:Default::default(),
            path: None,
            error,
            settings: false,
            appearance: Default::default(),
            gpu: gpu.clone(),
            voice_manager: false,
            instrument_manager: false,
            library_install: Default::default(),
            first_run: None,
            instrument_mixer:false,
            resource_picker_requested: false,
            utau_scan: None,
            utau_install: None,
            utau_install_prompt: None,
            restore_remembered_utau: false,
            unison_split: None,
            instrument_rewrite:None,
            rocoflex: ui::rocoflex::Integration::new(gpu),
            voice_finetuning: Default::default(),
            about: false,
            neural_tuner: Default::default(),
            dynamics_selection: Default::default(),
            piano_tool: ui::piano::Tool::NoteSelect,
            piano_anchor: ui::piano::AnchorSelection::default(),
            parameter_lane: Default::default(),
            phoneme_focus: None,
            show_pitch: true,
            show_waveform: true,
            show_retakes: true,
            show_time_tracks: true,
            piano_collapsed: false,
            piano_audition: ui::piano::KeyboardAudition::default(),
            view_pan: ui::view_pan::ViewPan::default(),
            gesture: None,
            group_gesture: None,
            audio_drag: None,
            audio_import: None,
            drop_audio_import: None,
            pending_drop_audio: Vec::new(),
            tempo_detection: None,
            extract_notes: None,
            midi_import: None,
            project_import: None,
            vocal_export: None,
            dropped_project:None,
            rename: None,
            time_edit: None,
            seek_measure: None,
            bpm_edit: None,
            lyric: None,
            fill_lyrics: None,
            modify_dialog: None,
            pending: None,
            pending_update_restart: None,
            confirm_clear_cache: false,
            allow_close: false,
            status: String::new(),
            context: egui_ctx.clone(),
            bridge: Default::default(),
            settings_path,
            last_layout: String::new(),
            last_preferences,
            last_persist: Instant::now(),
            recovery: recovery::RecoveryState::start(host.is_plugin()),
            window_title: String::new(),
            pending_open_dialog: None,
            host,
            host_was_playing: false,
            last_host_ticks: None,
            display_host_position: None,
            missing_external_project: None,
            ara_bridge_dialog: false,
            last_synced_plugin_revision: None,
            window_motion: Default::default(),
        };
        app.restore_transport_choices();
        app.sync_rendering_preferences(true);
        app.synthesis.set_metronome(app.preferences.metronome);
        app.synthesis.configure_output(&app.preferences.audio);
        let midi_input = app
            .preferences
            .active_midi_input(app.host.is_plugin())
            .to_owned();
        if let Err(error) = app.synthesis.set_midi_input(&midi_input) {
            app.error = Some(crate::lformat!("MIDI input: {error}"));
        }
        // The desktop first-run wizard is too large for a phone; Android goes straight to the editor.
        #[cfg(not(target_os = "android"))]
        if !app.host.is_plugin() {
            app.begin_first_run();
        }
        if let Some(path) = path {
            app.open_path(path);
        } else {
            app.prepare_restore_remembered_utau();
        }
        app
    }

    pub fn reattach_gpu(&mut self, ctx: &Context, gpu: Option<eframe::egui_wgpu::RenderState>) {
        self.context = ctx.clone();
        self.gpu = gpu.clone();
        self.rocoflex.reattach_gpu(gpu);
        egui_extras::install_image_loaders(ctx);
        ui::theme::install(ctx);
        let _ = ui::theme::fonts(ctx);
        self.preferences.apply(ctx);
        ctx.options_mut(|options| {
            options.zoom_with_keyboard = false;
            #[cfg(not(target_os = "macos"))]
            options.quit_shortcuts.clear();
        });
    }

    pub fn apply_loaded_project(
        &mut self,
        project: Project,
        path: Option<PathBuf>,
        remember_recent: bool,
    ) {
        self.apply_loaded_project_state(project, path, remember_recent);
    }
    pub fn open_path(&mut self, path: PathBuf) {
        self.stop_midi_recording(false);
        self.project_import=None;
        if storage::ProjectFormat::from_path(&path).is_none_or(|format| format == storage::ProjectFormat::Ustx) {
            let ctx = self.context.clone();
            if rynthvx::project_import::is_midi(&path) {
                self.begin_midi_path(path, MidiImportMode::NewProject, &ctx);
            } else if rynthvx::project_import::supports(&path) {
                self.begin_project_import(path, MidiImportMode::NewProject, &ctx);
            } else {
                self.error = Some("PROJECT_UNSUPPORTED_FORMAT".into());
            }
            return;
        }
        ui::piano::cancel_audition(self);
        self.midi_import = None;
        match storage::load_with_meta(&path) {
            Ok(loaded)
                if loaded.needs_sv1_migration()
                    || self.needs_missing_voice_check(&loaded.project)
                    || crate::editor::project_needs_cleanup(&loaded.project) =>
            {
                self.queue_project_open(path, loaded);
            }
            Ok(loaded) => {
                self.apply_loaded_project(loaded.project, Some(path), true);
            }
            Err(e) => self.error = Some(e),
        }
    }
    pub fn request_file(&mut self, action: FileAction, ctx: &Context) {
        self.stop_midi_recording(false);
        ui::piano::cancel_audition(self);
        ui::tempo_input::finish(self);
        self.time_edit = None;
        self.seek_measure = None;
        self.commit_lyric();
        self.fill_lyrics = None;
        self.modify_dialog = None;
        self.editor.finish();
        if self.editor.dirty() {
            self.pending = Some(action);
        } else {
            self.perform_file(action, ctx);
        }
    }

    /// Called by the update window when the user presses Restart. Dirty projects
    /// are routed through the save prompt before the process is allowed to exit.
    pub(crate) fn request_update_restart(&mut self, ctx: &Context) {
        self.stop_midi_recording(false);
        ui::piano::cancel_audition(self);
        ui::tempo_input::finish(self);
        self.time_edit = None;
        self.seek_measure = None;
        self.commit_lyric();
        self.fill_lyrics = None;
        self.modify_dialog = None;
        self.editor.finish();
        if self.editor.dirty() {
            self.pending_update_restart = Some(UpdateRestartStep::SavePrompt);
        } else {
            self.perform_update_restart(ctx);
        }
    }

    fn perform_update_restart(&mut self, ctx: &Context) {
        self.pending_update_restart = None;
        if let Err(error) = crate::updater::start_restart_apply() {
            crate::logging::log("updater", &format!("could not restart for update: {error}"));
            return;
        }
        self.allow_close = true;
        self.persist_layout();
        if !self.host.is_plugin() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
    fn perform_file(&mut self, action: FileAction, ctx: &Context) {
        self.scripts.stop();
        self.instrument_rewrite=None;
        self.project_import=None;
        self.midi_import = None;
        self.gesture = None;
        self.piano_anchor = ui::piano::AnchorSelection::default();
                self.parameter_lane = Default::default();
                self.phoneme_focus = None;
        self.group_gesture = None;
        self.audio_drag = None;
        self.audio_import = None;
        self.drop_audio_import = None;
        self.synthesis.instrumentals.finish_import();
        self.view_pan.cancel(ctx);
        self.rename = None;
        self.time_edit = None;
        self.seek_measure = None;
        self.lyric = None;
        self.fill_lyrics = None;
        self.modify_dialog = None;
        self.bpm_edit = None;
        match action {
            FileAction::New => {
                self.recovery.clear();
                self.language_detection = Default::default();
                self.editor = Editor::new(blank_project(self.preferences.default_instrument_track));
                self.restore_transport_choices();
                self.synthesis.reset_project();
                self.rocoflex.clear();
                self.path = None;
            }
            FileAction::Open => {
                if self.pending_open_dialog.is_none() {
                    let mut extensions = vec![storage::ProjectFormat::Rvp.extension()];
                    extensions.extend_from_slice(rynthvx::project_import::EXTENSIONS);
                    let label = crate::i18n::t("Vocal Project").to_owned();
                    let (tx, rx) = mpsc::channel();
                    let wake = ctx.clone();
                    let host = Arc::clone(&self.host);
                    if std::thread::Builder::new()
                        .name("rynthv-open-dialog".into())
                        .spawn(move || {
                            let picked = crate::platform::dialogs::FileDialog::new()
                                .add_filter(&label, &extensions)
                                .pick_file();
                            let _ = tx.send(picked);
                            wake.request_repaint();
                            host.request_repaint();
                        })
                        .is_ok()
                    {
                        self.pending_open_dialog = Some(rx);
                    }
                }
            }
            FileAction::ImportMidi => self.begin_midi_import(MidiImportMode::NewProject, ctx),
            FileAction::OpenPath(path)=>self.open_path(path),
            FileAction::Close => {
                self.allow_close = true;
                self.persist_layout();
                if !self.host.is_plugin() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }
    pub fn edit_lyric(&mut self) {
        if self.editor.current_track().is_instrument(){return;}
        if let Some(note) = self
            .editor
            .notes()
            .iter()
            .find(|n| self.editor.selected.contains(&n.id))
        {
            self.lyric = Some(ui::piano::LyricEdit {
                id: note.id,
                text: note.lyrics.clone(),
                original: note.lyrics.clone(),
                focus: true,
                phonemes: false,
            });
        }
    }
    pub fn commit_lyric(&mut self) {
        if let Some(lyric) = self.lyric.take() {
            if lyric.text==lyric.original {return;}
            if lyric.phonemes {self.editor.set_phonemes(lyric.id,lyric.text);}
            else {self.editor.set_lyric(lyric.id, lyric.text);}
        }
    }
    pub fn sync_rendering_preferences(&mut self, prune_now: bool) {
        let buffer_frames = self.preferences.playback_buffer_blocks.clamp(2, 8) * 512;
        if self.preferences.audio.buffer_frames != buffer_frames {
            self.preferences.audio.buffer_frames = buffer_frames;
        }
        self.synthesis.configure_rendering(
            self.preferences.render_threads,
            self.preferences.render_cache_level,
            self.preferences.render_cache_max_gb,
            self.preferences.render_cache_location.clone(),
            prune_now,
        );
    }

    pub(crate) fn persist_layout(&mut self) {
        self.last_persist = Instant::now();
        if let Some(collapsed) = ui::panels::controls::collapsed_state(&self.context) {
            self.preferences.collapsed_sections = collapsed;
        }
        let Some(settings_path) = self.settings_path.as_ref() else {
            return;
        };
        if let Some(previous) = &self.last_preferences
            && let Ok(json) = serde_json::to_string_pretty(&self.preferences)
            && json != *previous
        {
            let path = settings_path.with_file_name("preferences.json");
            let result = rynthvx::settings_store::save(&path, &self.preferences);
            match result {
                Ok(()) => self.last_preferences = Some(json),
                Err(error) => self.error = Some(error),
            }
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.view)
            && json != self.last_layout
        {
            let result = std::fs::create_dir_all(settings_path.parent().unwrap())
                .map_err(|e| e.to_string())
                .and_then(|_| storage::atomic_write(settings_path, json.as_bytes()));
            match result {
                Ok(()) => self.last_layout = json,
                Err(e) => self.error = Some(e),
            }
        }
    }
    fn dialogs(&mut self, ctx: &Context) {
        self.plugin_dialogs(ctx);
        self.dropped_project_dialog(ctx);
        self.project_import_dialogs(ctx);
        if let Some(action) = self.pending.clone() {
            let title=match &action {FileAction::New=>crate::i18n::t("New..."),FileAction::Open|FileAction::OpenPath(_)=>crate::i18n::t("Open..."),FileAction::ImportMidi=>crate::i18n::t("Import..."),FileAction::Close=>crate::i18n::t("Quit...")};
            match ui::prompt::unsaved(ctx,title) {
                Some(ui::prompt::Choice::Save) if self.save_project(false)=>{
                    self.pending=None;self.perform_file(action,ctx);
                }
                Some(ui::prompt::Choice::Discard)=>{self.pending=None;self.perform_file(action,ctx);}
                Some(ui::prompt::Choice::Cancel)=>{self.pending=None;}
                _=>{}
            }
        }
        if let Some(step) = self.pending_update_restart {
            match step {
                UpdateRestartStep::SavePrompt => {
                    match ui::prompt::choices(
                        ctx,
                        "update-restart-save",
                        crate::i18n::t("Restart and update"),
                        crate::i18n::t("You have unsaved changes. Save the project before restarting?"),
                        [
                            crate::i18n::t("CANCEL"),
                            crate::i18n::t("Continue without saving"),
                            crate::i18n::t("Save"),
                        ],
                        true,
                    ) {
                        Some(0) => self.pending_update_restart = None,
                        Some(1) => {
                            self.pending_update_restart = Some(UpdateRestartStep::DiscardWarning)
                        }
                        Some(2) => {
                            if self.save_project(false) {
                                self.perform_update_restart(ctx);
                            } else {
                                self.pending_update_restart = None;
                            }
                        }
                        _ => {}
                    }
                }
                UpdateRestartStep::DiscardWarning => {
                    match ui::prompt::confirm(
                        ctx,
                        "update-restart-discard",
                        crate::i18n::t("Continue without saving?"),
                        crate::i18n::t(
                            "Unsaved changes will be lost if you restart now. Continue without saving?",
                        ),
                        crate::i18n::t("CANCEL"),
                        crate::i18n::t("Continue without saving"),
                        true,
                    ) {
                        Some(true) => self.perform_update_restart(ctx),
                        Some(false) => self.pending_update_restart = None,
                        None => {}
                    }
                }
            }
        }
        if let Some((folder, destination)) = self.utau_install_prompt_paths() {
            let message = crate::lformat!(
                "A bank folder named {} already exists in {}.\nOverwrite, rename, or cancel the installation.",
                folder,
                destination
            );
            match ui::prompt::choices(
                ctx,
                "utau-zip-duplicate",
                crate::i18n::t("UTAU bank already exists"),
                &message,
                [
                    crate::i18n::t("Cancel"),
                    crate::i18n::t("Rename"),
                    crate::i18n::t("Overwrite"),
                ],
                false,
            ) {
                Some(0) => self.resolve_utau_install_prompt(utau_install::DuplicateChoice::Cancel),
                Some(1) => self.resolve_utau_install_prompt(utau_install::DuplicateChoice::Rename),
                Some(2) => {
                    self.resolve_utau_install_prompt(utau_install::DuplicateChoice::Overwrite)
                }
                _ => {}
            }
        }
        if self.confirm_clear_cache {
            match ui::prompt::confirm(
                ctx,
                "clear-render-cache",
                crate::i18n::t("Clear Render Cache"),
                crate::i18n::t(
                    "Are you sure you want to clear all cached data? This will free up disk space but projects will need to be re-processed when opened.",
                ),
                crate::i18n::t("Cancel"),
                crate::i18n::t("Clear Render Cache"),
                true,
            ) {
                Some(true) => {
                    self.confirm_clear_cache = false;
                    ctx.data_mut(|data| {
                        data.remove::<(u64, std::time::Instant)>(Id::new("settings-render-cache-size"));
                    });
                    if let Err(error) = self.synthesis.clear_render_cache() {
                        self.error = Some(error);
                    }
                }
                Some(false) => {
                    self.confirm_clear_cache = false;
                }
                None => {}
            }
        }
        if let Some(error) = self.error.clone()
            && ui::prompt::error(ctx,&error){self.error=None;}
        ui::about::dialog(self, ctx);
        ui::neural_tuner::show(self, ctx);
        self.recovery_prompt(ctx);
        if self.settings {
            ui::settings::show(self, ctx);
        }
        ui::resource_manager::dialogs(self, ctx);
        ui::oto_editor::dialog(self, ctx);
        ui::instruments::mixer_dialog(self,ctx);
        ui::presets::dialog(self,ctx);
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        ui::frame_pacing::install(ui.ctx(), frame);
        self.view.sync_timeline_bounds(&self.editor);
        self.render_ui(ui);
    }

    fn on_exit(&mut self) {
        self.on_exit_cleanup();
    }
}

impl App {
    pub fn on_exit_cleanup(&mut self) {
        self.stop_midi_recording(false);
        ui::piano::cancel_audition(self);
        self.sync_plugin_project_state();
        self.recovery.clear();
        self.recovery.mark_clean_exit();
        self.persist_layout();
    }

    pub(crate) fn poll_open_dialog(&mut self) {
        let Some(rx) = &self.pending_open_dialog else {
            return;
        };
        match rx.try_recv() {
            Ok(Some(path)) => {
                self.pending_open_dialog = None;
                self.open_path(path);
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                self.pending_open_dialog = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    pub fn render_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let geometry = ui::window_motion::Geometry::measure(&ctx, ui.max_rect().size());
        self.window_motion.observe(
            Instant::now(),
            geometry,
            ctx.input(|input| input.pointer.any_down()),
            ui::window_motion::take_gesture(&ctx),
        );
        ui::theme::set_accent(ui, self.editor.current_track().is_instrument());
        self.poll_plugin_host(&ctx);
        self.poll_open_dialog();
        self.poll_agent_bridge(&ctx);
        ui::instruments::rewrite::poll(self,&ctx);
        if let Some(provider) = self.rocoflex.poll(&self.preferences.rocoflex, &ctx) {
            self.synthesis.set_rocoflex_provider(provider);
        }
        ui::piano::begin_keyboard_frame(self, &ctx);
        self.synthesis
            .configure_pipeline_logging(self.preferences.synthesis_logging);
        self.synthesis.poll();
        if self.poll_sv1_mode_switch(ui) {
            return;
        }
        self.detect_loaded_voice_languages();
        self.poll_audio_import(&ctx);
        self.poll_drop_audio_import(&ctx);
        self.poll_pending_audio_drop(&ctx);
        self.poll_tempo_detection();
        self.poll_extract_notes();
        self.poll_midi_import();
        self.poll_project_import(&ctx);
        self.poll_vocal_export();
        self.poll_library_install();
        self.poll_utau_scan();
        self.poll_utau_install();
        self.poll_restore_remembered_utau();
        self.poll_first_run();
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|path| !path.as_os_str().is_empty())
                .collect()
        });
        if (self.voice_manager || self.instrument_manager) && !dropped.is_empty() {
            self.install_library_files(dropped, &ctx);
        } else if !self.rocoflex.owns_drop(&ctx) && !dropped.is_empty() {
            self.handle_dropped_files(dropped, &ctx);
        }
        if !self.host.is_plugin() && ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.request_file(FileAction::Close, &ctx);
        }
        let host_playing = self.host.is_host_playing();
        let looped = if host_playing {
            false
        } else {
            let audio_seconds = self.synthesis.playback_clock(self.editor.transport.playing);
            self.editor.transport.update(
                &self.editor.project.time,
                if self.recording.active() { i64::MAX } else { self.editor.project.end().max(32 * QUARTER) },
                audio_seconds,
            )
        };
        self.poll_midi_recording();
        let transport_position = self.editor.transport.position;
        let was_recording = self.recording.active();
        ui::scripts::poll(self,&ctx);
        if self.window_motion.is_active() {
            // Live window move/resize: skip the full editor layout, text
            // shaping, piano roll, waveforms and analysis layers. Draw a cheap
            // skeleton and keep the frame cadence at the monitor refresh rate.
            // The gesture-end frame returns here as a normal full redraw.
            self.draw_motion_skeleton(ui);
            ui::frame_pacing::request_next_frame(&ctx);
            return;
        }
        if self.editor.transport.playing {
            ui::frame_pacing::request_next_frame(&ctx);
        }
        ui::transport::shortcuts(self, &ctx);
        if self.pending.is_none()
            && self.pending_update_restart.is_none()
            && self.dropped_project.is_none()
            && !self.rocoflex.owns_keyboard(&ctx)
            && self.error.is_none()
            && !self.settings
            && !self.voice_manager
            && !self.instrument_manager
            && !self.instrument_mixer
            && self.first_run.is_none()
            && self.unison_split.is_none()
            && self.synthesis.context_import.dialog.is_none()
            && !self.about
            && self.rename.is_none()
            && self.time_edit.is_none()
            && self.seek_measure.is_none()
            && self.bpm_edit.is_none()
            && self.fill_lyrics.is_none()
            && self.modify_dialog.is_none()
            && !self.preset_library.is_naming()
            && !self.control_presets.is_naming()
            && !self.scripts.has_dialog()
            && self.midi_import.is_none()
            && !self.recording.has_dialog()
            && !self.project_import_has_dialog()
            && !Popup::is_any_open(&ctx)
        {
            ui::chrome::shortcuts(self, &ctx);
        }
        let title = format!(
            "VokalEdit — {}{}",
            self.path
                .as_ref()
                .and_then(|p| p.file_stem())
                .and_then(|p| p.to_str())
                .unwrap_or(crate::i18n::t("untitled")),
            if self.editor.dirty() { " *" } else { "" }
        );
        if !self.host.is_plugin() && self.window_title != title {
            self.window_title.clone_from(&title);
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
        }
        let seeked=transport_position!=self.editor.transport.position;
        let custom_title_bar = ui::title_bar::enabled() && !self.host.is_plugin();
        let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        if custom_title_bar {
            if let Some(action) = ui::title_bar::show(ui, &title, &ctx, maximized) {
                match action.viewport_command(maximized) {
                    Some(command) => ctx.send_viewport_cmd(command),
                    None => self.request_file(FileAction::Close, &ctx),
                }
            }
            let content = ui::title_bar::content_rect(ui.max_rect());
            let mut content_ui = ui::child(ui, content, "main-content");
            self.draw_layout(&mut content_ui, seeked);
        } else {
            self.draw_layout(ui, seeked);
        }
        if custom_title_bar {
            ui::title_bar::resize_handles(ui, &ctx, maximized);
        }
        ui::instrumental::update_drag(self, &ctx);
        if self.group_gesture.is_some()
            && ctx.input(|i| i.pointer.button_released(PointerButton::Primary))
        {
            ui::group_edit::finish(self);
        }
        if self.host.is_plugin() {
            self.plugin_resize_grip(&ctx);
        }
        self.dialogs(&ctx);
        ui::first_run::show(self, &ctx);
        ui::recording::dialog(self, &ctx);
        ui::rename::show(self, &ctx);
        if self.pending.is_none() && self.error.is_none() {
            ui::scripts::dialog(self,&ctx);
            ui::time_edit::show(self, &ctx);
            ui::transport::seek_measure::show(self, &ctx);
            ui::fill_lyrics::show(self, &ctx);
            ui::unison_split::show(self, &ctx);
            ui::modify_dialogs::show(self, &ctx);
            ui::extract_notes::show(self, &ctx);
            ui::midi_import::show(self, &ctx);
        }
        self.view_pan.end_frame(&ctx);
        ui::piano::end_keyboard_frame(self, &ctx);
        ui::piano::end_pitch_frame(self, &ctx);
        ui::piano::end_anchor_frame(self, &ctx);
        ui::lanes::end_frame(self,&ctx);
        ui::phonemes::end_frame(self,&ctx);
        ui::panels::end_performance_frame(self, &ctx);
        ui::rocoflex::show(self, &ctx);
        ui::contextual_tooltips::show(self, &ctx);
        ui::control_hints::show(self, &ctx);
        if was_recording && self.recording.active()
            && (!self.editor.transport.playing || self.editor.transport.position != transport_position)
        {
            self.stop_midi_recording(true);
        }
        self.synthesis.sync_mixer(&self.editor.project);
        let (preview_notes, preview_quarters) = self.preferences.preview_limits();
        if let Some(revision) = self.editor.sync_revision(
            preview_notes,
            preview_quarters,
        ) {
            if self.editor.is_editing()
                && matches!(self.gesture, Some(ui::piano::Gesture::Anchor(_) | ui::piano::Gesture::Pitch(_)))
            {
                self.synthesis.sync_pitch_preview(&self.editor.project, revision);
            } else {
                self.synthesis.set_auto_pronunciation_adjustments(self.preferences.auto_pronunciation_adjustments);
                self.synthesis.sync_project(&self.editor.project, revision);
            }
        }
        if self.editor.transport.playing && !host_playing {
            self.editor.transport.constrain_to_loop();
        }
        self.synthesis.set_loop_range(
            self.editor
                .transport
                .loop_seconds(&self.editor.project.time),
        );
        let seek = looped || self.editor.transport.position != transport_position;
        if !host_playing && seek && self.is_host_transport_linked() {
            let secs = self
                .editor
                .project
                .time
                .seconds_at(self.editor.transport.position)
                .max(0.0);
            self.plugin_seek_to(secs);
        }
        self.synthesis.sync_transport(
            self.editor.transport.playing,
            self.editor
                .project
                .time
                .seconds_at(self.editor.transport.position)
                .max(0.0),
            seek,
        );
        self.sync_plugin_project_state();
        if self.last_persist.elapsed() > Duration::from_secs(3) {
            self.persist_layout();
        }
        self.poll_recovery(&ctx);
        self.draw_drop_hint(&ctx);
    }
}
