mod files;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Folder of shared `.dnni` duration models for voices that ship without one.
pub fn directory() -> Result<PathBuf, String> {
    crate::platform::config_directory().map(|root| root.join("models").join("duration"))
}

/// Every folder that can hold shared duration models: the VokalEdit data folder
/// and the user's shared models folder (chosen in Settings or auto-found).
pub fn search_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(root) = directory() {
        roots.push(root);
    }
    if let Ok(settings) = crate::synthesis::settings::SynthesisSettings::load()
        && let Some(models) = settings.resolved_models_folder()
    {
        for candidate in [models.clone(), models.join("duration"), models.join("timing")] {
            if !roots.iter().any(|root| root == &candidate) {
                roots.push(candidate);
            }
        }
    }
    roots
}

pub const MISSING: &str = "No duration models found";

/// The optional duration predictor module. It is not part of a standard
/// install, so its absence reports that no duration model is available.
pub(crate) fn module_path() -> Result<PathBuf, String> {
    for root in search_roots() {
        let path = root.join("duration_predictor.wasm");
        if path.is_file() {
            return Ok(path);
        }
    }
    let searched = search_roots()
        .iter()
        .map(|root| root.display().to_string())
        .collect::<Vec<_>>()
        .join("; ");
    Err(format!("{MISSING} (searched: {searched})"))
}

/// Whether any shared DNNI or the optional predictor module can supply durations
/// for a voice that ships without its own duration model.
pub fn available() -> bool {
    search_roots().iter().any(|root| {
        root.join("duration_predictor.wasm").is_file()
            || model_files(root).is_ok_and(|models| !models.is_empty())
    })
}

/// Whether the configured shared duration folder has any `.dnni` model.
#[allow(dead_code)]
pub(crate) fn has_shared_files() -> bool {
    directory().is_ok_and(|root| model_files(&root).is_ok_and(|files| !files.is_empty()))
}

/// Every `.dnni` file under `root`, searched recursively. A missing `root` has none.
pub fn model_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    collect_models(root, &mut paths)?;
    paths.sort();
    Ok(paths)
}

fn collect_models(folder: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            collect_models(&path, paths)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dnni")) {
            paths.push(path);
        }
    }
    Ok(())
}

/// Seed shared duration models from standalone DNNI files inside a voice library.
pub fn import_from(root: &Path) -> Result<usize, String> {
    crate::synthesis::voice::VoiceInventory::import_duration_models(root).map_err(|error| error.to_string())
}

/// Check that the bank can prepare with its local or shared duration model.
pub fn prepare_bank(directory: &Path) -> Result<(), String> {
    crate::synthesis::voice::VoiceInventory::prepare_duration_files(directory).map_err(|error| error.to_string())
}

pub(crate) use files::copy_into;
