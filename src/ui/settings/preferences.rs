use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteShape {
    #[default]
    Round,
    Sharp,
}

impl NoteShape {
    pub const ALL: [Self; 2] = [Self::Round, Self::Sharp];
    pub fn label(self) -> &'static str {
        match self {
            Self::Round => "Round",
            Self::Sharp => "Sharp",
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub editor: super::editor::EditorPreferences,
    pub shortcuts: crate::ui::shortcuts::Shortcuts,
    pub language: crate::i18n::Language,
    pub graphics_backend: super::GraphicsBackend,
    pub zoom: f32,
    pub default_instrument_track: bool,
    pub agent_bridge: bool,
    pub synthesis_logging: bool,
    pub show_status_bar: bool,
    pub show_shortcuts: bool,
    /// Right-panel section ids the user collapsed; remembered between sessions.
    pub collapsed_sections: std::collections::BTreeSet<String>,
    pub control_hints: bool,
    pub contextual_tooltips: bool,
    pub snap_graph_points: bool,
    pub auto_pronunciation_adjustments: bool,
    pub graph_coordinate_entry: bool,
    pub lane_note_automation_paste: bool,
    pub r2_compatibility_tip_seen: bool,
    pub render_failure_tip_suppressed: bool,
    pub compact_resource_cards: bool,
    pub instrument_articulation_grid: bool,
    pub show_silence_indicators: bool,
    pub prevent_note_overlap_drag: bool,
    pub prevent_note_overlap_resize: bool,
    pub show_rendering_animation: bool,
    pub render_threads: usize,
    pub render_cache_location: Option<std::path::PathBuf>,
    pub render_cache_max_gb: usize,
    pub render_cache_level: crate::synthesis::disk_cache::RenderCacheLevel,
    pub live_preview_max_notes: usize,
    pub live_preview_max_quarters: usize,
    pub theme: crate::ui::theme::Palette,
    /// Name of the built-in or custom theme the palette was last picked from.
    pub theme_preset: String,
    /// Shape used to draw vocal notes in the piano roll.
    pub note_shape: NoteShape,
    /// Corner roundness of round notes (0-1): 0 is square, 1 is fully round.
    pub note_roundness: f32,
    /// Corner sharpness of sharp notes (0-1): 0 is rounded, 1 is fully sharp.
    pub note_sharpness: f32,
    /// Draw an outline around notes.
    pub note_border: bool,
    /// Note outline width in points (0–4).
    pub note_border_width: f32,
    /// Use the theme's note colors instead of each track's color.
    pub use_theme_note_colors: bool,
    pub display_background_image: bool,
    pub background_transparency: f32,
    pub metronome: bool,
    pub return_on_pause: bool,
    /// Stop rewinds to the start when true; stays at the stop position when false.
    pub return_on_stop: bool,
    pub looping: bool,
    pub follow_playhead: bool,
    pub follow_playhead_continuous: bool,
    pub follow_note_groups: bool,
    pub sync_note_parameters: bool,
    pub auto_detect_tempo: bool,
    pub audio2score_model_directory: Option<std::path::PathBuf>,
    /// Audio-to-note engine used by Extract Notes from Audio.
    pub extract_engine: crate::audio_analysis::game::ExtractEngine,
    /// GAME ONNX model variant (small, medium or large).
    pub game_model: crate::audio_analysis::game::GameModelVariant,
    /// GAME compute unit: GPU (DirectML) by default, or CPU.
    pub game_device: crate::audio_analysis::game::GameDevice,
    /// GAME note presence threshold (0..1).
    pub game_presence_threshold: f32,
    pub ornament_model: Option<std::path::PathBuf>,
    pub ornament_attack_tendency: f32,
    pub ornament_release_tendency: f32,
    pub smart_quantization_simplicity: f32,
    pub short_silence_threshold_index: usize,
    pub trace_pitch_sensitivity: f32,
    /// Experimental GAME and TIFA transcription tools.
    pub alignment: crate::audio_analysis::alignment::Settings,
    pub rocoflex: crate::synthesis::rocoflex::Settings,
    pub audio: crate::synthesis::audio::output::OutputSettings,
    /// Standalone MIDI input port name; empty when MIDI input is off.
    pub midi_input: String,
    /// Plugin MIDI input port name override (`None` defaults to host DAW virtual MIDI).
    pub plugin_midi_input: Option<String>,
    pub recording_quantization: crate::midi::recording::Quantization,
    pub recording_overwrite: bool,
    pub recent_projects: Vec<std::path::PathBuf>,
    /// Compute device used for the UI renderer; applied on the next start.
    pub compute_device: super::ComputeDevice,
    /// Speed / quality preset for the UI-side live preview.
    pub render_speed: super::RenderSpeed,
    /// Engine power management selected by the Neural Engine Tuner or by hand.
    pub power_mode: crate::synthesis::tuning::PowerMode,
    /// Engine render mode selected by the Neural Engine Tuner or by hand.
    pub render_mode: crate::synthesis::tuning::RenderMode,
    /// GPU kernel tile profile chosen by the Neural Engine Tuner or by hand.
    pub gpu_tile_profile: crate::synthesis::tuning::GpuTileProfile,
    /// Playback buffer size in blocks (2-8). Mapped to the live audio buffer.
    pub playback_buffer_blocks: u32,
    /// Recovery autosave interval in minutes; 0 turns autosave off.
    pub autosave_interval_minutes: u32,
    /// Saved main-window size, position and maximized state.
    pub window: super::WindowPreference,
    /// Set once the first-open setup prompt is finished or skipped.
    pub setup_complete: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            editor: Default::default(),
            shortcuts: Default::default(),
            language: Default::default(),
            graphics_backend: super::GraphicsBackend::platform_default(),
            zoom: 1.0,
            default_instrument_track: false,
            agent_bridge: false,
            synthesis_logging: false,
            show_status_bar: true,
            show_shortcuts: true,
            collapsed_sections: Default::default(),
            control_hints: false,
            contextual_tooltips: true,
            snap_graph_points: false,
            auto_pronunciation_adjustments: false,
            graph_coordinate_entry: false,
            lane_note_automation_paste: false,
            r2_compatibility_tip_seen: false,
            render_failure_tip_suppressed: false,
            compact_resource_cards: false,
            instrument_articulation_grid: false,
            show_silence_indicators: true,
            prevent_note_overlap_drag: true,
            prevent_note_overlap_resize: true,
            show_rendering_animation: true,
            render_threads: 0,
            render_cache_location: None,
            render_cache_max_gb: crate::synthesis::disk_cache::DEFAULT_CACHE_MAX_GB,
            render_cache_level: crate::synthesis::disk_cache::RenderCacheLevel::All,
            live_preview_max_notes: 8,
            live_preview_max_quarters: 8,
            theme: crate::ui::theme::Palette::DEFAULT,
            theme_preset: crate::ui::theme::library::DEFAULT_PRESET.into(),
            note_shape: NoteShape::Round,
            note_roundness: 0.5,
            note_sharpness: 1.0,
            note_border: true,
            note_border_width: 0.7,
            use_theme_note_colors: true,
            display_background_image: true,
            background_transparency: 0.5,
            metronome: false,
            return_on_pause: true,
            return_on_stop: false,
            looping: false,
            follow_playhead: true,
            follow_playhead_continuous: false,
            follow_note_groups: false,
            sync_note_parameters: false,
            auto_detect_tempo: false,
            audio2score_model_directory: None,
            extract_engine: crate::audio_analysis::game::ExtractEngine::SynthV,
            game_model: crate::audio_analysis::game::GameModelVariant::Medium,
            game_device: crate::audio_analysis::game::GameDevice::Gpu,
            game_presence_threshold: crate::audio_analysis::game::DEFAULT_PRESENCE_THRESHOLD,
            ornament_model: None,
            ornament_attack_tendency: 80.0,
            ornament_release_tendency: 80.0,
            smart_quantization_simplicity: 0.0,
            short_silence_threshold_index: crate::editor::DEFAULT_SILENCE_THRESHOLD_INDEX,
            trace_pitch_sensitivity: 0.5,
            alignment: Default::default(),
            rocoflex: Default::default(),
            audio: Default::default(),
            midi_input: String::new(),
            plugin_midi_input: None,
            recording_quantization: Default::default(),
            recording_overwrite: false,
            recent_projects: Vec::new(),
            compute_device: super::ComputeDevice::Automatic,
            render_speed: super::RenderSpeed::Balanced,
            power_mode: crate::synthesis::tuning::PowerMode::Balanced,
            render_mode: crate::synthesis::tuning::RenderMode::PreferSpeed,
            gpu_tile_profile: crate::synthesis::tuning::GpuTileProfile::Tiled32,
            playback_buffer_blocks: 8,
            autosave_interval_minutes: DEFAULT_AUTOSAVE_MINUTES,
            window: super::WindowPreference::default(),
            setup_complete: false,
        }
    }
}

pub const RECENT_LIMIT: usize = 10;

pub const AUTOSAVE_INTERVAL_OPTIONS: [u32; 3] = [0, 5, 10];
pub const DEFAULT_AUTOSAVE_MINUTES: u32 = 5;

impl Preferences {
    /// Live preview scope after applying the speed preset on top of the user limits.
    pub fn preview_limits(&self) -> (usize, usize) {
        let (notes, quarters) = self.render_speed.preview_limits();
        (
            self.live_preview_max_notes.clamp(1, notes.max(1)),
            self.live_preview_max_quarters.clamp(1, quarters.max(1)),
        )
    }

    pub fn active_midi_input(&self, is_plugin: bool) -> &str {
        if is_plugin {
            self.plugin_midi_input
                .as_deref()
                .unwrap_or(crate::plugin::VIRTUAL_MIDI_PORT)
        } else if self.midi_input == crate::plugin::VIRTUAL_MIDI_PORT {
            ""
        } else {
            &self.midi_input
        }
    }

    pub fn set_active_midi_input(&mut self, is_plugin: bool, port: String) {
        if is_plugin {
            self.plugin_midi_input = Some(port);
        } else if port == crate::plugin::VIRTUAL_MIDI_PORT {
            self.midi_input.clear();
        } else {
            self.midi_input = port;
        }
    }

    /// Moves `path` to the front of the recent project list, dropping duplicates.
    pub fn remember_project(&mut self, path: &Path) {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.recent_projects.retain(|p| p != &path);
        self.recent_projects.insert(0, path);
        self.recent_projects.truncate(RECENT_LIMIT);
    }
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut value: Self = rynthvx::settings_store::load_with_repair(
            path, rynthvx::settings_store::recover_fields::<Self>,
        )
            .map_err(|_| crate::lformat!(
                "Your interface settings could not be opened. Temporary defaults are in use. Your saved file has been kept and will not be overwritten.\n\nSettings file: {}",
                path.display()
            ))?;
        // v0.1.95 makes Midnight the default. Existing users who stayed on the old
        // default (or the old Midnight colors) move to the new Midnight palette;
        // any other selected theme or customized colors are kept as they are.
        let legacy_default = value.theme.same_legacy_colors(&crate::ui::theme::Palette::LEGACY_DEFAULT);
        let legacy_midnight = value.theme.same_legacy_colors(&crate::ui::theme::Palette::LEGACY_MIDNIGHT);
        let preset = value.theme_preset.trim();
        if (preset.eq_ignore_ascii_case("Default") && legacy_default)
            || (preset.eq_ignore_ascii_case("Midnight") && legacy_midnight)
        {
            value.theme = crate::ui::theme::Palette::DEFAULT;
            value.theme_preset = crate::ui::theme::library::DEFAULT_PRESET.into();
            value.use_theme_note_colors = true;
        }
        if !value.zoom.is_finite() || !(0.25..=2.0).contains(&value.zoom) {
            value.zoom = Self::default().zoom;
        }
        if !value.background_transparency.is_finite() || !(0.0..=1.0).contains(&value.background_transparency) {
            value.background_transparency = Self::default().background_transparency;
        }
        if !value.smart_quantization_simplicity.is_finite()
            || !(-5.0..=5.0).contains(&value.smart_quantization_simplicity)
        {
            value.smart_quantization_simplicity = Self::default().smart_quantization_simplicity;
        }
        for tendency in [&mut value.ornament_attack_tendency, &mut value.ornament_release_tendency] {
            if !tendency.is_finite() || !(50.0..=150.0).contains(tendency) {
                *tendency = 80.0;
            }
        }
        value.render_threads = value.render_threads.min(crate::synthesis::disk_cache::MAX_RENDER_THREADS);
        value.playback_buffer_blocks = value.playback_buffer_blocks.clamp(2, 8);
        value.editor.horizontal_scroll_speed = if value.editor.horizontal_scroll_speed.is_finite() {
            value.editor.horizontal_scroll_speed.clamp(0.25, 4.0)
        } else {
            1.0
        };
        value.render_cache_max_gb = value.render_cache_max_gb.min(crate::synthesis::disk_cache::MAX_CACHE_GB_SLIDER);
        if !value.note_roundness.is_finite() {
            value.note_roundness = Self::default().note_roundness;
        }
        value.note_roundness = value.note_roundness.clamp(0.0, 1.0);
        if !value.note_sharpness.is_finite() {
            value.note_sharpness = Self::default().note_sharpness;
        }
        value.note_sharpness = value.note_sharpness.clamp(0.0, 1.0);
        if !value.note_border_width.is_finite() {
            value.note_border_width = 0.7;
        }
        value.note_border_width = value.note_border_width.clamp(0.0, 4.0);
        value.live_preview_max_notes = value.live_preview_max_notes.clamp(1, 16);
        value.live_preview_max_quarters = value.live_preview_max_quarters.clamp(1, 16);
        if !AUTOSAVE_INTERVAL_OPTIONS.contains(&value.autosave_interval_minutes) {
            value.autosave_interval_minutes = DEFAULT_AUTOSAVE_MINUTES;
        }
        if value
            .render_cache_location
            .as_ref()
            .is_some_and(|p| p.as_os_str().is_empty())
        {
            value.render_cache_location = None;
        }
        if value.midi_input == crate::plugin::VIRTUAL_MIDI_PORT {
            value.midi_input.clear();
        }
        Ok(value)
    }

    pub fn apply(&self, ctx: &Context) {
        crate::synthesis::gpu::configure(self.compute_device.clone());
        crate::synthesis::tuning::configure(self.power_mode, self.render_mode, self.gpu_tile_profile);
        crate::i18n::set_language(self.language);
        // Android phones need a larger base scale for finger-sized controls.
        let scale = if cfg!(target_os = "android") { self.zoom.max(1.15) } else { self.zoom };
        ctx.set_zoom_factor(scale);
        crate::ui::theme::apply(ctx, self.theme);
        ctx.style_mut_of(eframe::egui::Theme::Dark, |style| {
            style.explanation_tooltips = self.control_hints
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_clamps_rendering_bounds() {
        let dir = std::env::temp_dir().join(format!("rynthvx-prefs-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        std::fs::write(
            &path,
            br#"{"render_threads":999,"render_cache_max_gb":9999,"live_preview_max_notes":0,"live_preview_max_quarters":99}"#,
        )
        .unwrap();
        let prefs = Preferences::load(&path).unwrap();
        assert_eq!(prefs.render_threads, 32);
        assert_eq!(prefs.render_cache_max_gb, 500);
        assert_eq!(prefs.live_preview_max_notes, 1);
        assert_eq!(prefs.live_preview_max_quarters, 16);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn standalone_sanitizes_plugin_virtual_midi_port() {
        let dir = std::env::temp_dir().join(format!("rynthvx-prefs-midi-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        std::fs::write(&path, r#"{"midi_input":"Plugin Virtual Device"}"#).unwrap();
        let prefs = Preferences::load(&path).unwrap();
        assert_eq!(prefs.midi_input, "");
        assert_eq!(prefs.active_midi_input(false), "");
        assert_eq!(prefs.active_midi_input(true), crate::plugin::VIRTUAL_MIDI_PORT);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_projects_trim_to_limit_and_dedupe() {
        let dir = std::env::temp_dir().join(format!("rynthvx-recent-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut prefs = Preferences::default();
        for index in 0..15 {
            let path = dir.join(format!("project-{index}.rvp"));
            std::fs::write(&path, b"x").unwrap();
            prefs.remember_project(&path);
        }
        assert_eq!(RECENT_LIMIT, 10);
        assert_eq!(prefs.recent_projects.len(), RECENT_LIMIT);
        let newest = dir.join("project-14.rvp").canonicalize().unwrap();
        assert_eq!(prefs.recent_projects.first(), Some(&newest));
        prefs.remember_project(&dir.join("project-10.rvp"));
        assert_eq!(prefs.recent_projects.len(), RECENT_LIMIT);
        assert_eq!(prefs.recent_projects.iter().filter(|p| p.ends_with("project-10.rvp")).count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_settings_persist_and_autosave_interval_is_validated() {
        let dir = std::env::temp_dir().join(format!("rynthvx-prefs-qol-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        let mut prefs = Preferences::default();
        prefs.compute_device = super::super::ComputeDevice::Adapter(super::super::AdapterChoice {
            name: "Test GPU".into(),
            backend: "Vulkan".into(),
            device_type: "DiscreteGpu".into(),
        });
        prefs.render_speed = super::super::RenderSpeed::HighQuality;
        prefs.note_shape = NoteShape::Sharp;
        prefs.note_roundness = 0.8;
        prefs.note_sharpness = 0.35;
        prefs.note_border = false;
        prefs.note_border_width = 2.5;
        prefs.use_theme_note_colors = true;
        prefs.autosave_interval_minutes = 10;
        prefs.window = super::super::WindowPreference {
            inner_size: Some([1000.0, 700.0]),
            position: Some([10.0, 20.0]),
            maximized: true,
            monitor_size: Some([1920.0, 1080.0]),
        };
        prefs.remember_project(std::path::Path::new("C:/does-not-exist/project.rvp"));
        crate::settings_store::save(&path, &prefs).unwrap();
        let loaded = Preferences::load(&path).unwrap();
        assert_eq!(loaded.compute_device, prefs.compute_device);
        assert_eq!(loaded.render_speed, super::super::RenderSpeed::HighQuality);
        assert_eq!(loaded.note_shape, NoteShape::Sharp);
        assert_eq!(loaded.note_roundness, 0.8);
        assert_eq!(loaded.note_sharpness, 0.35);
        assert!(!loaded.note_border);
        assert_eq!(loaded.note_border_width, 2.5);
        assert!(loaded.use_theme_note_colors);
        assert_eq!(loaded.autosave_interval_minutes, 10);
        assert_eq!(loaded.window, prefs.window);
        assert_eq!(loaded.recent_projects, prefs.recent_projects);
        std::fs::write(&path, br#"{"autosave_interval_minutes":7}"#).unwrap();
        assert_eq!(Preferences::load(&path).unwrap().autosave_interval_minutes, DEFAULT_AUTOSAVE_MINUTES);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn selected_language_persists_in_preferences() {
        let turkish = crate::i18n::Language::all()
            .find(|language| language.key() == "tr-tr")
            .expect("Turkish must be a built-in language");
        assert_eq!(Preferences::default().language.key(), "en-us");
        let mut prefs = Preferences::default();
        prefs.language = turkish;
        let json = serde_json::to_string(&prefs).unwrap();
        let loaded: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.language.key(), "tr-tr");
    }

    #[test]
    fn load_migrates_old_default_to_midnight_but_keeps_other_themes() {
        let dir = std::env::temp_dir().join(format!("rynthvx-prefs-theme-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        let legacy = r##"{"panels":"#2D2B2E","controls":"#444247","voice_accent":"#7DB235","instrument_accent":"#489CE5","grid_light":"#272729","grid_dark":"#1F1F21","piano_light":"#93919B","piano_dark":"#1F1F21","text":"#C9C7CC","grid_lines":"#69666C","chrome":"#1B1B1D","note_color":"#7DB235","note_inactive":"#577C25","note_selected":"#A5DA5D","note_border":"#7DB235","grid_background":"#1F1F21"}"##;
        std::fs::write(
            &path,
            format!(r#"{{"theme_preset":"Default","theme":{legacy}}}"#),
        )
        .unwrap();
        let migrated = Preferences::load(&path).unwrap();
        assert_eq!(migrated.theme, crate::ui::theme::Palette::DEFAULT);
        assert_eq!(migrated.theme_preset, crate::ui::theme::library::DEFAULT_PRESET);
        assert!(migrated.use_theme_note_colors);

        let ocean = crate::ui::theme::library::builtin("Ocean").unwrap().palette;
        let mut chosen = Preferences::default();
        chosen.theme = ocean;
        chosen.theme_preset = "Ocean".into();
        chosen.use_theme_note_colors = false;
        crate::settings_store::save(&path, &chosen).unwrap();
        let loaded = Preferences::load(&path).unwrap();
        assert_eq!(loaded.theme, ocean);
        assert_eq!(loaded.theme_preset, "Ocean");
        assert!(!loaded.use_theme_note_colors);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_limits_follow_speed_preset_under_user_maximums() {
        let mut prefs = Preferences::default();
        prefs.live_preview_max_notes = 16;
        prefs.live_preview_max_quarters = 16;
        prefs.render_speed = super::super::RenderSpeed::Fast;
        assert_eq!(prefs.preview_limits(), (4, 4));
        prefs.render_speed = super::super::RenderSpeed::Balanced;
        assert_eq!(prefs.preview_limits(), (8, 8));
        prefs.live_preview_max_notes = 2;
        prefs.render_speed = super::super::RenderSpeed::HighQuality;
        assert_eq!(prefs.preview_limits(), (2, 16));
    }
}
