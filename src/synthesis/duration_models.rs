mod files;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Folder of shared `.dnni` duration models for voices that ship without one.
pub fn directory() -> Result<PathBuf, String> {
    crate::platform::config_directory().map(|root| root.join("models").join("duration"))
}

pub(crate) fn module_path() -> Result<PathBuf, String> {
    directory().map(|root| root.join("duration_predictor.wasm"))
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

/// Retain a usable local duration model, or install a compatible shared copy.
pub fn prepare_bank(directory: &Path) -> Result<(), String> {
    crate::synthesis::voice::VoiceInventory::prepare_duration_files(directory).map_err(|error| error.to_string())
}

pub(crate) use files::copy_into;
