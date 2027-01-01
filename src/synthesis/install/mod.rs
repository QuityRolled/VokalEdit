//! Installs dropped voice and instrument banks into VokalEdit's library folders.
//!
//! Voicebanks install without Dreamtonics Studio: `.svpk`, `.sfpk`, `.zip` packages,
//! `.sfpks` bundles and extracted voicebank folders are detected by their contents.
//! Voice-local duration DNNI files are retained. A compatible shared duration model
//! is copied into DNNI banks that need one. Bundled v2 neural models can optionally
//! be extracted into the single common models folder.

pub(crate) mod folders;
mod removal;
pub use removal::{Product, library_roots};
mod models;
mod package;
pub mod apps;
pub(crate) mod zip;

pub use folders::{Kind, folder, models_root, phonemes_folder, phonemes_root, pronunciation_models_root, room_pack, root, voices_root};
pub use package::{BundledModel, InstallProgress, VoicebankInspection, inspect_voicebank};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default)]
pub struct InstallOptions {
    /// Copy bundled acoustic/duration/f0/vocoder models into the common models folder.
    pub extract_models: bool,
}

#[derive(Debug)]
pub struct Installed {
    pub name: String,
    pub kind: Kind,
    /// What happened during install, for example extracted or kept shared models.
    pub messages: Vec<String>,
}

pub fn install(path: &Path) -> Result<Installed, String> {
    let mut outcomes = install_many(path, InstallOptions::default(), &mut |_| {});
    if outcomes.len() == 1 {
        return outcomes.pop().expect("one outcome");
    }
    let mut first = None;
    let mut errors = Vec::new();
    for outcome in outcomes {
        match outcome {
            Ok(installed) => {
                if first.is_none() {
                    first = Some(installed);
                }
            }
            Err(error) => errors.push(error),
        }
    }
    first.ok_or_else(|| {
        if errors.is_empty() {
            crate::lformat!("{} did not contain a voicebank or model VokalEdit can install.", file_name(path))
        } else {
            errors.join("\n")
        }
    })
}

/// Installs one package, folder, model or an `.sfpks` bundle of voicebanks.
pub fn install_many(
    path: &Path,
    options: InstallOptions,
    progress: &mut dyn FnMut(InstallProgress),
) -> Vec<Result<Installed, String>> {
    if path.is_dir() {
        if package::contains_voicebank(path) {
            return package::install_many_folder(path, options, progress);
        }
        return vec![models::install_folder(path).map(|mut installed| {
            installed.messages = Vec::new();
            installed
        })];
    }
    if is_model_file(path) {
        return vec![models::install_file(path).map(|mut installed| {
            installed.messages = Vec::new();
            installed
        })];
    }
    if package::looks_like_archive(path) {
        return package::install_many_archive(path, options, progress, 0);
    }
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase());
    match extension.as_deref() {
        Some("dnni") => vec![models::install_file(path).map(|mut installed| {
            installed.messages = Vec::new();
            installed
        })],
        Some("sfpk" | "svpk" | "sfpks" | "zip") => vec![Err(crate::lformat!(
            "Unsupported package {}: expected a ZIP-based voicebank package, but the file is damaged or uses an unknown container (checked {}).",
            file_name(path),
            path.display()
        ))],
        _ => vec![Err(crate::lformat!(
            "{} is not a voice package, voicebank folder, or model VokalEdit can install (checked {}).",
            file_name(path),
            path.display()
        ))],
    }
}

fn is_model_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("dnni"))
}

/// Whether installing the folder `path` would add nothing new to the library.
fn is_installed(path: &Path) -> bool {
    if package::is_voice_package(path) {
        return package::is_installed(path);
    }
    models::is_installed(path)
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Moves a fully assembled `source` into place at `target`, refusing to overwrite.
fn place(source: &Path, target: &Path, name: &str) -> Result<(), String> {
    if target.exists() {
        return Err(crate::lformat!("{} is already installed at {}.", name, target.display()));
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    }
    std::fs::rename(source, target).map_err(|e| format!("Cannot move {} into the library at {}: {e}", name, target.display()))
}

/// Runs `assemble` in a staging folder, removing it afterwards whatever the outcome.
fn staged<T>(assemble: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let staging = folders::staging()?;
    let result = assemble(&staging);
    let _ = std::fs::remove_dir_all(&staging);
    result
}

fn copy_dir(source: &Path, target: &Path) -> Result<(), String> {
    copy_dir_progress(source, target, &mut |_, _| {})
}

fn copy_dir_progress(
    source: &Path,
    target: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let total = folder_size(source);
    let mut done = 0u64;
    copy_dir_inner(source, target, total, &mut done, progress)
}

fn copy_dir_inner(
    source: &Path,
    target: &Path,
    total: u64,
    done: &mut u64,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    std::fs::create_dir_all(target).map_err(|e| format!("Cannot create {}: {e}", target.display()))?;
    for entry in std::fs::read_dir(source).map_err(|e| format!("Cannot read {}: {e}", source.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let destination: PathBuf = target.join(entry.file_name());
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            copy_dir_inner(&entry.path(), &destination, total, done, progress)?;
        } else {
            let path = entry.path();
            let size = entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
            std::fs::copy(&path, &destination)
                .map_err(|e| format!("Cannot copy {} to {}: {e}", path.display(), destination.display()))?;
            *done += size;
            progress(*done, total.max(*done));
        }
    }
    Ok(())
}

fn folder_size(path: &Path) -> u64 {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !metadata.is_dir() {
        return metadata.len();
    }
    std::fs::read_dir(path)
        .map(|entries| entries.filter_map(Result::ok).map(|entry| folder_size(&entry.path())).sum())
        .unwrap_or(0)
}
