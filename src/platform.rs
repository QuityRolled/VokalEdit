pub mod dialogs;
#[cfg(target_os = "android")]
pub mod android_selftest;

use std::path::{Path, PathBuf};

mod system;
pub mod file_association;
#[cfg(not(target_os = "android"))]
pub mod migration;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
mod windows;

pub use system::{cpu_name, os_name};
#[cfg(not(target_os = "android"))]
pub use migration::{MigrationReport, migrate_legacy_data, take_migration_notice};
#[cfg(target_os = "android")]
pub fn take_migration_notice() -> Option<String> {
    None
}

/// Folder name for all VokalEdit user data (settings, library, logs, translations).
pub const DATA_DIR_NAME: &str = "VokalEdit";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum DataPlatform {
    Windows,
    Linux,
    Macos,
}

pub fn context_directory() -> Result<PathBuf, String> {
    config_directory()
}

/// The current user's roaming application data folder (`%APPDATA%`).
#[cfg(windows)]
pub fn roaming_directory() -> Option<PathBuf> {
    windows::roaming_directory().ok()
}

/// The current user's Documents folder, following any redirection.
#[cfg(windows)]
pub fn documents_directory() -> Option<PathBuf> {
    windows::documents_directory()
}

#[cfg(target_os = "android")]
static ANDROID_INTERNAL: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
#[cfg(target_os = "android")]
static ANDROID_EXTERNAL: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Records the activity data directories when Android starts the app.
#[cfg(target_os = "android")]
pub fn set_android_paths(internal: Option<PathBuf>, external: Option<PathBuf>) {
    if let Some(path) = internal {
        let _ = ANDROID_INTERNAL.set(path);
    }
    if let Some(path) = external {
        let _ = ANDROID_EXTERNAL.set(path);
    }
}

/// App external storage folder; reachable from a file manager or USB cable.
#[cfg(target_os = "android")]
pub fn android_storage_directory() -> Option<PathBuf> {
    ANDROID_EXTERNAL.get().cloned().or_else(|| ANDROID_INTERNAL.get().map(|path| path.join("storage")))
}

/// Default models folder on Android: `<external files>/models`.
#[cfg(target_os = "android")]
pub fn android_models_directory() -> Option<PathBuf> {
    android_storage_directory().map(|path| path.join("models"))
}

#[cfg(not(target_os = "android"))]
pub fn android_models_directory() -> Option<PathBuf> {
    None
}

#[cfg(target_os = "android")]
pub fn documents_directory() -> Option<PathBuf> {
    android_storage_directory()
}

pub fn open_in_file_manager(path: &Path) -> Result<(), String> {
    if cfg!(target_os = "android") {
        return Err(format!("Open this folder in the Files app: {}", path.display()));
    }
    let command = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(command)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// The single VokalEdit data folder: settings, library, translations, logs.
pub fn config_directory() -> Result<PathBuf, String> {
    config_root().map(|root| root.join(DATA_DIR_NAME))
}

/// All settings and data now live in the same VokalEdit folder.
pub fn settings_directory() -> Result<PathBuf, String> {
    config_directory()
}

/// Pure default-root selection shared by the platform code and its tests.
pub(crate) fn select_config_root(
    platform: DataPlatform,
    roaming: Option<&Path>,
    xdg_config_home: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    match platform {
        DataPlatform::Windows => roaming.map(Path::to_path_buf),
        DataPlatform::Linux => {
            if let Some(root) = xdg_config_home.filter(|path| path.is_absolute()) {
                return Some(root.to_path_buf());
            }
            home.filter(|path| path.is_absolute())
                .map(|home| home.join(".config"))
        }
        DataPlatform::Macos => home
            .filter(|path| path.is_absolute())
            .map(|home| home.join("Library").join("Application Support")),
    }
}

#[cfg(windows)]
pub(crate) fn config_root() -> Result<PathBuf, String> {
    let roaming = windows::roaming_directory()
        .ok()
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from));
    select_config_root(DataPlatform::Windows, roaming.as_deref(), None, None)
        .ok_or_else(|| "APPDATA is not set; cannot locate the user configuration directory.".into())
}

#[cfg(target_os = "linux")]
pub(crate) fn config_root() -> Result<PathBuf, String> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    select_config_root(
        DataPlatform::Linux,
        None,
        xdg.as_deref(),
        home.as_deref(),
    )
    .ok_or_else(|| {
        "XDG_CONFIG_HOME and HOME are not absolute paths; cannot locate the user configuration directory.".into()
    })
}

#[cfg(target_os = "macos")]
pub(crate) fn config_root() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    select_config_root(DataPlatform::Macos, None, None, home.as_deref())
        .ok_or_else(|| "HOME is not an absolute path; cannot locate the user configuration directory.".into())
}

#[cfg(target_os = "android")]
fn config_root() -> Result<PathBuf, String> {
    ANDROID_INTERNAL
        .get()
        .cloned()
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .ok_or_else(|| "Android app storage is not ready yet.".into())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos", target_os = "android")))]
fn config_root() -> Result<PathBuf, String> {
    Err("User configuration directories are unsupported on this platform.".into())
}

pub(crate) fn resource_directories() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(root) = settings_directory() {
        roots.push(root);
    }
    #[cfg(windows)]
    for variable in ["APPDATA", "PROGRAMDATA"] {
        if let Some(path) = std::env::var_os(variable).filter(|value| !value.is_empty()) {
            let root = PathBuf::from(path).join(DATA_DIR_NAME);
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn linux_default_data_directory_is_dot_config_vokaledit() {
        let root = select_config_root(
            DataPlatform::Linux,
            None,
            None,
            Some(Path::new("/home/quity")),
        )
        .unwrap();
        assert_eq!(root, PathBuf::from("/home/quity/.config"));
        assert_eq!(root.join(DATA_DIR_NAME), PathBuf::from("/home/quity/.config/VokalEdit"));
    }

    #[cfg(unix)]
    #[test]
    fn linux_respects_xdg_config_home() {
        let root = select_config_root(
            DataPlatform::Linux,
            None,
            Some(Path::new("/tmp/xdg")),
            Some(Path::new("/home/quity")),
        )
        .unwrap();
        assert_eq!(root.join(DATA_DIR_NAME), PathBuf::from("/tmp/xdg/VokalEdit"));
    }

    #[test]
    fn windows_default_data_directory_is_roaming_vokaledit() {
        let roaming = Path::new("C:/Users/Quity/AppData/Roaming");
        let root = select_config_root(DataPlatform::Windows, Some(roaming), None, None).unwrap();
        assert_eq!(root, roaming);
        assert!(root.join(DATA_DIR_NAME).ends_with("VokalEdit"));
        assert_eq!(root.join(DATA_DIR_NAME), PathBuf::from("C:/Users/Quity/AppData/Roaming/VokalEdit"));
    }

    #[cfg(unix)]
    #[test]
    fn macos_default_data_directory_uses_application_support() {
        let root = select_config_root(
            DataPlatform::Macos,
            None,
            None,
            Some(Path::new("/Users/quity")),
        )
        .unwrap();
        assert_eq!(
            root.join(DATA_DIR_NAME),
            PathBuf::from("/Users/quity/Library/Application Support/VokalEdit")
        );
    }
}
