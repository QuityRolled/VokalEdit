#![cfg_attr(windows, windows_subsystem = "windows")]

#[path = "../installer.rs"]
mod installer;

fn main() {
    if let Err(error) = installer::run_platform(installer::PlatformKind::Windows) {
        eprintln!("vokaledit-setup: {error}");
        std::process::exit(1);
    }
}
