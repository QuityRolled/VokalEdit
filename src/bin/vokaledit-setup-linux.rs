#[path = "../installer.rs"]
mod installer;

fn main() {
    if let Err(error) = installer::run_platform(installer::PlatformKind::Linux) {
        eprintln!("vokaledit-setup-linux: {error}");
        std::process::exit(1);
    }
}
