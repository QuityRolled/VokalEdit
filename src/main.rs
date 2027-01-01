// © 2027-2028 QuityRolled
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rynthvx::{app, crash_log, synthesis, ui};

/// Draws the updater's window after the editor has painted its frame.
struct UpdateWindowApp(app::App);

impl eframe::App for UpdateWindowApp {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, frame: &mut eframe::Frame) {
        ui::window_shape::apply(ui.ctx(), frame);
        self.0.ui(ui, frame);
        ui::update_window::show(ui.ctx(), &mut self.0);
    }

    fn on_exit(&mut self) {
        self.0.on_exit();
    }
}

fn main() -> eframe::Result {
    let cli: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if cli.first().and_then(|arg| arg.to_str()) == Some("--apply-update") {
        rynthvx::logging::init();
        let result = rynthvx::updater::parse_apply_update_args(cli)
            .and_then(|parsed| parsed.ok_or_else(|| "missing update arguments".to_string()))
            .and_then(|parsed| rynthvx::updater::run_apply_update(&parsed));
        if let Err(error) = result {
            rynthvx::logging::log("updater", &format!("apply update failed: {error}"));
            std::process::exit(1);
        }
        return Ok(());
    }
    if synthesis::phone_conversion::run_extraction_helper() { return Ok(()); }
    let migration = rynthvx::platform::migrate_legacy_data();
    rynthvx::logging::init();
    if migration.migrated || migration.has_problems() {
        rynthvx::logging::log(
            "migration",
            &format!(
                "legacy data migration: copied={} skipped={} removed={:?} backups={:?} errors={:?}",
                migration.copied_files,
                migration.skipped_existing,
                migration.removed,
                migration.backups,
                migration.errors
            ),
        );
    }
    crash_log::install();
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--register-rvp") {
        let result = std::env::current_exe().map_err(|error| error.to_string())
            .and_then(|path| rynthvx::platform::file_association::register(&path));
        if let Err(error) = result {
            rynthvx::logging::log("app", &format!("RVP registration failed: {error}"));
            std::process::exit(1);
        }
        return Ok(());
    }
    rynthvx::platform::file_association::register_in_background();
    rynthvx::updater::start_auto_check();
    let (preferences, preferences_error) = match rynthvx::settings_store::path("preferences.json")
        .and_then(|path| ui::settings::Preferences::load(&path))
    {
        Ok(preferences) => (preferences, None),
        Err(error) => (ui::settings::Preferences::default(), Some(error)),
    };
    let mut path = None;
    let mut graphics_backend = preferences.graphics_backend;
    for argument in std::env::args_os().skip(1) {
        if let Some(value) = argument.to_str().and_then(|arg| arg.strip_prefix("--graphics=")) {
            match ui::settings::GraphicsBackend::parse(value).filter(|backend| backend.supported()) {
                Some(backend) => graphics_backend = backend,
                None => {
                    rynthvx::logging::log("app", &format!("Unsupported graphics backend: {value}"));
                    return Ok(());
                }
            }
        } else if path.is_none() {
            path = Some(std::path::PathBuf::from(argument));
        }
    }
    let device_choice = preferences.compute_device.clone();
    let mut gpu = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    gpu.instance_descriptor.backends = graphics_backend.backends();
    if !matches!(device_choice, ui::settings::ComputeDevice::Automatic) {
        gpu.native_adapter_selector = Some(ui::settings::adapter_selector(device_choice.clone()));
    }
    #[cfg(windows)]
    {
        gpu.instance_descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
    }
    #[allow(unused_mut)]
    let mut viewport = eframe::egui::ViewportBuilder::default().with_icon(
        eframe::icon_data::from_png_bytes(include_bytes!(
            "../assets/branding/vokaledit-icon.png"
        ))
        .expect("embedded app icon must be a valid PNG"),
    );
    #[cfg(windows)]
    {
        // The Windows main window draws its own title bar in `ui::title_bar`.
        viewport = viewport.with_decorations(false);
    }
    let options = eframe::NativeOptions {
        viewport: ui::settings::window_viewport(viewport, &preferences.window),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(gpu),
            // Strict vsync: bursts of repaint requests never draw faster than the display.
            surface: eframe::egui_wgpu::SurfaceConfig {
                present_mode: wgpu::PresentMode::Fifo,
                ..eframe::egui_wgpu::SurfaceConfig::HIGH_THROUGHPUT
            },
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        "VokalEdit",
        options,
        Box::new(move |cc| {
            Ok(Box::new(UpdateWindowApp(app::App::new(
                cc, path, preferences, preferences_error, graphics_backend,
            ))))
        }),
    )
}
