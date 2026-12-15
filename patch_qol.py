import pathlib

def edit(path, pairs):
    p = pathlib.Path(path)
    s = p.read_text()
    for old, new in pairs:
        n = s.count(old)
        assert n >= 1, f"anchor not found in {path}: {old[:80]!r}"
        s = s.replace(old, new, 1 if n == 1 else n)
    p.write_text(s)

def append_before_last_brace(path, addition):
    p = pathlib.Path(path)
    s = p.read_text().rstrip()
    assert s.endswith("}")
    p.write_text(s[:-1] + addition + "}\n")

# 1. settings/mod.rs
edit("src/ui/settings/mod.rs", [
    ("mod graphics;\n", "mod graphics;\nmod device;\nmod window;\n"),
    ("pub use graphics::{GraphicsBackend, GraphicsInfo};\n",
     "pub use graphics::{GraphicsBackend, GraphicsInfo};\npub use device::{AdapterChoice, ComputeDevice, RenderSpeed, adapter_selector};\npub use preferences::AUTOSAVE_INTERVAL_OPTIONS;\npub use window::{WindowPreference, window_viewport};\n"),
])

# 2. settings/preferences.rs
edit("src/ui/settings/preferences.rs", [
    ("    pub recent_projects: Vec<std::path::PathBuf>,\n",
     "    pub recent_projects: Vec<std::path::PathBuf>,\n    /// Compute device used for the UI renderer; applied on the next start.\n    pub compute_device: super::ComputeDevice,\n    /// Speed / quality preset for the UI-side live preview.\n    pub render_speed: super::RenderSpeed,\n    /// Recovery autosave interval in minutes; 0 turns autosave off.\n    pub autosave_interval_minutes: u32,\n    /// Saved main-window size, position and maximized state.\n    pub window: super::WindowPreference,\n"),
    ("            recent_projects: Vec::new(),\n",
     "            recent_projects: Vec::new(),\n            compute_device: super::ComputeDevice::Automatic,\n            render_speed: super::RenderSpeed::Balanced,\n            autosave_interval_minutes: DEFAULT_AUTOSAVE_MINUTES,\n            window: super::WindowPreference::default(),\n"),
    ("pub const RECENT_LIMIT: usize = 20;\n",
     "pub const RECENT_LIMIT: usize = 10;\n\npub const AUTOSAVE_INTERVAL_OPTIONS: [u32; 3] = [0, 5, 10];\npub const DEFAULT_AUTOSAVE_MINUTES: u32 = 5;\n"),
    ("    pub fn active_midi_input(&self, is_plugin: bool) -> &str {\n",
     "    /// Live preview scope after applying the speed preset on top of the user limits.\n    pub fn preview_limits(&self) -> (usize, usize) {\n        let (notes, quarters) = self.render_speed.preview_limits();\n        (\n            self.live_preview_max_notes.clamp(1, notes.max(1)),\n            self.live_preview_max_quarters.clamp(1, quarters.max(1)),\n        )\n    }\n\n    pub fn active_midi_input(&self, is_plugin: bool) -> &str {\n"),
    ("        value.live_preview_max_quarters = value.live_preview_max_quarters.clamp(1, 16);\n",
     "        value.live_preview_max_quarters = value.live_preview_max_quarters.clamp(1, 16);\n        if !AUTOSAVE_INTERVAL_OPTIONS.contains(&value.autosave_interval_minutes) {\n            value.autosave_interval_minutes = DEFAULT_AUTOSAVE_MINUTES;\n        }\n"),
])
append_before_last_brace("src/ui/settings/preferences.rs", '''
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
        assert_eq!(loaded.autosave_interval_minutes, 10);
        assert_eq!(loaded.window, prefs.window);
        assert_eq!(loaded.recent_projects, prefs.recent_projects);
        std::fs::write(&path, br#"{"autosave_interval_minutes":7}"#).unwrap();
        assert_eq!(Preferences::load(&path).unwrap().autosave_interval_minutes, DEFAULT_AUTOSAVE_MINUTES);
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
''')

# 3. settings/graphics.rs: replace from "pub struct GraphicsInfo" to end
p = pathlib.Path("src/ui/settings/graphics.rs")
s = p.read_text()
marker = "pub struct GraphicsInfo {"
assert marker in s
s = s[: s.index(marker)] + '''pub struct GraphicsInfo {
    pub preference_at_start: GraphicsBackend,
    pub device_at_start: crate::ui::settings::ComputeDevice,
    pub device_notice: Option<String>,
    pub current_device: Option<crate::ui::settings::AdapterChoice>,
}

impl GraphicsInfo {
    pub fn new(
        preference: GraphicsBackend,
        device_at_start: crate::ui::settings::ComputeDevice,
        current_adapter: Option<wgpu::AdapterInfo>,
    ) -> Self {
        let current_device = current_adapter
            .as_ref()
            .map(crate::ui::settings::AdapterChoice::from_info);
        let device_notice = super::device::startup_notice(&device_at_start, current_device.as_ref());
        Self {
            preference_at_start: preference,
            device_at_start,
            device_notice,
            current_device,
        }
    }

    /// Short line for About: adapter name, backend and device type in use now.
    pub fn renderer_line(&self) -> String {
        self.current_device
            .as_ref()
            .map(crate::ui::settings::AdapterChoice::label)
            .unwrap_or_else(|| crate::i18n::t("Unavailable").to_string())
    }
}

pub(super) fn show(app: &mut crate::app::App, ui: &mut eframe::egui::Ui) {
    super::widgets::section(ui, crate::i18n::t("UI Graphics Backend"));
    super::widgets::row(ui, crate::i18n::t("UI Graphics Backend"), |ui| {
        crate::ui::theme::dropdown("graphics-backend")
            .width(ui.available_width())
            .selected_text(app.preferences.graphics_backend.label())
            .show_ui(ui, |ui| {
                for backend in GraphicsBackend::ALL
                    .into_iter()
                    .filter(|backend| backend.supported())
                {
                    ui.selectable_value(
                        &mut app.preferences.graphics_backend,
                        backend,
                        backend.label(),
                    );
                }
            });
    });
    if app.preferences.graphics_backend != app.graphics.preference_at_start {
        super::widgets::commentary(
            ui,
            crate::i18n::t("Restart VokalEdit to apply the graphics backend change."),
        );
    }
    super::device::show(app, ui);
}
'''
p.write_text(s)

# 4. settings/pages.rs
edit("src/ui/settings/pages.rs", [
    ("    super::graphics::show(app, ui);\n",
     '''    super::graphics::show(app, ui);
    section(ui, crate::i18n::t("Autosave"));
    row_with_hint(
        ui,
        crate::i18n::t("Autosave Interval"),
        Some(crate::i18n::t(
            "Writes a recovery copy of the project while it has unsaved changes. If VokalEdit closes unexpectedly, it offers to restore the copy on the next start.",
        )),
        |ui| {
            let label = |minutes: u32| {
                if minutes == 0 {
                    crate::i18n::t("Off").to_string()
                } else {
                    format!("{minutes} min")
                }
            };
            let response = crate::ui::theme::dropdown("autosave-interval")
                .width(ui.available_width())
                .truncate()
                .selected_text(label(app.preferences.autosave_interval_minutes))
                .show_ui(ui, |ui| {
                    for option in crate::ui::settings::AUTOSAVE_INTERVAL_OPTIONS {
                        ui.selectable_value(&mut app.preferences.autosave_interval_minutes, option, label(option));
                    }
                })
                .response;
            Some(response)
        },
    );
'''),
    ("    use crate::synthesis::disk_cache::{self, MAX_CACHE_GB_SLIDER, MAX_RENDER_THREADS, RenderCacheLevel};\n    use std::time::{Duration, Instant};\n",
     '''    use crate::synthesis::disk_cache::{self, MAX_CACHE_GB_SLIDER, MAX_RENDER_THREADS, RenderCacheLevel};
    use std::time::{Duration, Instant};

    section(ui, crate::i18n::t("Render Speed"));
    row_with_hint(
        ui,
        crate::i18n::t("Speed / Quality Preset"),
        Some(crate::i18n::t(
            "Fast and Balanced limit how many notes and quarters re-render live in the preview. High quality allows the widest live preview. The synthesis engine has no quality setting, so offline rendering is not changed.",
        )),
        |ui| {
            let response = crate::ui::theme::dropdown("render-speed")
                .width(ui.available_width())
                .truncate()
                .selected_text(app.preferences.render_speed.label())
                .show_ui(ui, |ui| {
                    for speed in crate::ui::settings::RenderSpeed::ALL {
                        ui.selectable_value(&mut app.preferences.render_speed, speed, speed.label());
                    }
                })
                .response;
            Some(response)
        },
    );
    commentary(
        ui,
        crate::i18n::t("This preset controls UI-side live preview only. The engine has no separate render quality knob."),
    );
'''),
])

# 5. about.rs
edit("src/ui/about.rs", [
    ("            details(ui);\n", "            details(app, ui);\n"),
    ("fn details(ui: &mut Ui) {\n    let info = system_info();\n",
     "fn details(app: &App, ui: &mut Ui) {\n    let info = system_info();\n    let renderer = app.graphics.renderer_line();\n"),
    ("                (\"CPU\", info.cpu.as_str()),\n", "                (\"CPU\", info.cpu.as_str()),\n                (\"Renderer\", renderer.as_str()),\n"),
])

# 6. main.rs
edit("src/main.rs", [
    ("    let mut gpu = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();\n    gpu.instance_descriptor.backends = graphics_backend.backends();\n",
     '''    let device_choice = preferences.compute_device.clone();
    let mut gpu = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    gpu.instance_descriptor.backends = graphics_backend.backends();
    if !matches!(device_choice, ui::settings::ComputeDevice::Automatic) {
        gpu.native_adapter_selector = Some(ui::settings::adapter_selector(device_choice.clone()));
    }
'''),
    ('''        viewport: eframe::egui::ViewportBuilder::default()
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../assets/branding/vokaledit-icon.png"
                ))
                .expect("embedded app icon must be a valid PNG"),
            )
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([820.0, 560.0]),
''',
     '''        viewport: ui::settings::window_viewport(
            eframe::egui::ViewportBuilder::default().with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../assets/branding/vokaledit-icon.png"
                ))
                .expect("embedded app icon must be a valid PNG"),
            ),
            &preferences.window,
        ),
'''),
])

# 7. app.rs
edit("src/app.rs", [
    ("        let graphics = ui::settings::GraphicsInfo::new(graphics_backend);\n",
     "        let device_at_start = preferences.compute_device.clone();\n        let current_adapter = gpu.as_ref().map(|state| state.adapter.get_info());\n        let graphics = ui::settings::GraphicsInfo::new(graphics_backend, device_at_start, current_adapter);\n"),
    ("            recovery: recovery::RecoveryState::default(),\n",
     "            recovery: recovery::RecoveryState::start(host.is_plugin()),\n"),
    ("        self.recovery.clear();\n        self.persist_layout();\n",
     "        self.recovery.clear();\n        self.recovery.mark_clean_exit();\n        self.persist_layout();\n"),
    ("        ui::about::dialog(self, ctx);\n", "        ui::about::dialog(self, ctx);\n        self.recovery_prompt(ctx);\n"),
    ("        self.poll_recovery();\n", "        self.poll_recovery(&ctx);\n"),
    ("        if let Some(revision) = self.editor.sync_revision(\n            self.preferences.live_preview_max_notes,\n            self.preferences.live_preview_max_quarters,\n        ) {\n",
     "        let (preview_notes, preview_quarters) = self.preferences.preview_limits();\n        if let Some(revision) = self.editor.sync_revision(\n            preview_notes,\n            preview_quarters,\n        ) {\n"),
])

# 8. app/recovery.rs full rewrite (kept separate file so this script stays small)
recovery_new = pathlib.Path("recovery_new.rs")
assert recovery_new.exists(), "recovery_new.rs must exist next to this script"
pathlib.Path("src/app/recovery.rs").write_text(recovery_new.read_text())
print("patched ok")
