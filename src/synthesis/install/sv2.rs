//! Finds the voices and phoneme data of an installed Synthesizer V Studio 2 and copies them
//! into RynthVX's library.

use super::{copy_dir, folders, models, place, staged};
use std::path::{Path, PathBuf};

const PHONEME_FOLDER: &str = "clf-data2";
const INSTALLATION_PREFIX: &str = "Synthesizer V Studio 2";

pub struct Sv2Resources {
    /// Where the Product Manager installs voices, whether or not it exists.
    pub databases: Option<PathBuf>,
    /// `<voice id>` folders inside `databases`.
    pub voices: Vec<PathBuf>,
    /// Installation folders that contain `clf-data2`.
    pub installations: Vec<PathBuf>,
}

pub fn detect() -> Sv2Resources {
    let databases = std::env::var_os("APPDATA")
        .map(|root| PathBuf::from(root).join("Dreamtonics").join(INSTALLATION_PREFIX).join("databases"));
    let voices = databases.as_deref().map(voice_folders).unwrap_or_default();
    Sv2Resources { databases, voices, installations: installations() }
}

fn voice_folders(databases: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(databases) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_dir() && is_voice_id(path))
        .collect();
    folders.sort();
    folders
}

fn is_voice_id(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| uuid::Uuid::parse_str(name).is_ok())
}

fn installations() -> Vec<PathBuf> {
    let parents = [
        std::env::var_os("ProgramFiles").map(PathBuf::from),
        std::env::var_os("LOCALAPPDATA").map(|root| PathBuf::from(root).join("Programs")),
    ];
    let mut found: Vec<PathBuf> = parents
        .into_iter()
        .flatten()
        .filter_map(|parent| std::fs::read_dir(parent).ok())
        .flat_map(|entries| entries.filter_map(|entry| entry.ok().map(|entry| entry.path())))
        .filter(|path| is_installation(path))
        .collect();
    found.sort();
    found
}

fn is_installation(path: &Path) -> bool {
    let named = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(INSTALLATION_PREFIX));
    named && path.join(PHONEME_FOLDER).is_dir()
}

#[derive(Default)]
pub struct VoiceCopy {
    pub copied: usize,
    pub already_installed: usize,
    pub errors: Vec<String>,
}

/// Copies each `<voice id>` folder into the library, leaving revisions already there untouched.
pub fn copy_voices(voices: &[PathBuf]) -> VoiceCopy {
    let mut outcome = VoiceCopy::default();
    for voice in voices {
        if models::is_installed(voice) {
            outcome.already_installed += 1;
            continue;
        }
        match models::install_folder(voice) {
            Ok(_) => outcome.copied += 1,
            Err(error) => outcome.errors.push(error),
        }
    }
    outcome
}

/// Copies `clf-data2` from `installation` into the library and returns the folder to add as a
/// phoneme data source. An existing copy is kept.
pub fn copy_phoneme_data(installation: &Path) -> Result<PathBuf, String> {
    let root = folders::phonemes_root()?;
    let target = root.join(PHONEME_FOLDER);
    if target.exists() {
        return Ok(root);
    }
    staged(|staging| {
        let assembled = staging.join(PHONEME_FOLDER);
        copy_dir(&installation.join(PHONEME_FOLDER), &assembled)?;
        place(&assembled, &target, PHONEME_FOLDER)
    })?;
    Ok(root)
}
