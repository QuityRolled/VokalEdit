#[allow(unused_extern_crates)]
extern crate self as rynthvx;

pub mod agent_bridge;
pub mod app;
pub mod audio_analysis;
pub use eframe;
pub mod clipboard;
pub mod crash_log;
pub mod editor;
pub mod i18n;
pub mod logging;
pub mod midi;
pub mod model;
pub mod platform;
pub mod plugin;
pub mod project_import;
pub mod scripting;
pub mod settings_store;
pub mod storage;
pub mod style_presets;
pub mod synthesis;
pub mod ui;
pub mod updater;

#[cfg(target_os = "android")]
pub use winit;

/// Starts the editor on Android with the activity supplied by `android_main`.
#[cfg(target_os = "android")]
pub fn run_android(app: winit::platform::android::activity::AndroidApp) {
    platform::set_android_paths(app.internal_data_path(), app.external_data_path());
    platform::android_selftest::start();
    logging::init();
    logging::log("app", "VokalEdit: Android start");
    let (preferences, preferences_error) = match settings_store::path("preferences.json")
        .and_then(|path| ui::settings::Preferences::load(&path))
    {
        Ok(preferences) => (preferences, None),
        Err(error) => (ui::settings::Preferences::default(), Some(error)),
    };
    let graphics_backend = preferences.graphics_backend;
    let device_choice = preferences.compute_device.clone();
    let mut gpu = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    gpu.instance_descriptor.backends = graphics_backend.backends();
    if !matches!(device_choice, ui::settings::ComputeDevice::Automatic) {
        gpu.native_adapter_selector = Some(ui::settings::adapter_selector(device_choice.clone()));
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_icon(
            eframe::icon_data::from_png_bytes(include_bytes!("../assets/branding/vokaledit-icon.png"))
                .expect("embedded app icon must be a valid PNG"),
        ),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(gpu),
            ..Default::default()
        },
        android_app: Some(app),
        ..Default::default()
    };
    let result = eframe::run_native(
        "VokalEdit",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc, None, preferences, preferences_error, graphics_backend,
            )))
        }),
    );
    if let Err(error) = result {
        logging::log("app", &format!("VokalEdit: failed to start: {error}"));
    }
}

