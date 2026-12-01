//! `.sfpk` voice packages (and their unpacked folders): `config.json`, `info.nofs`, `models/`, ...
//! Installed as `<voice name>/` in the R2 AI or R2 AI Flat library folder.

use super::{Installed, Kind, folders, place, staged, zip::Archive};
use crate::synthesis::voice::VoiceCatalog;
use std::path::Path;

pub(super) fn install_archive(path: &Path) -> Result<Installed, String> {
    let mut archive = Archive::open(path)?;
    let config = archive.read("config.json")?;
    let name = voice_name(&config, path)?;
    if !archive.entries.iter().any(|entry| entry.name == "info.nofs") {
        return Err(crate::lformat!("{} is not a voice package RynthV can install.", super::file_name(path)));
    }
    staged(|staging| {
        let voice = staging.join(&name);
        archive.extract_all(&voice)?;
        settle(&voice, &name)
    })
}

pub(super) fn install_folder(path: &Path) -> Result<Installed, String> {
    let name = match std::fs::read(path.join("config.json")) {
        Ok(config) => voice_name(&config, path)?,
        Err(_) => folder_name(&super::file_name(path))?,
    };
    staged(|staging| {
        let voice = staging.join(&name);
        super::copy_dir(path, &voice)?;
        settle(&voice, &name)
    })
}

/// Classifies the assembled voice and moves it into its library folder.
fn settle(voice: &Path, name: &str) -> Result<Installed, String> {
    let catalog = VoiceCatalog::scan(voice)
        .map_err(|error| crate::lformat!("{} is not a valid voice package: {}", name, error))?;
    let entry = catalog
        .entries
        .first()
        .ok_or_else(|| crate::lformat!("{} is not a voice package RynthV can install.", name))?;
    let kind = if entry.database_id.starts_with("flat:") { Kind::R2FlatVoice } else { Kind::R2Voice };
    place(voice, &folders::folder(kind)?.join(name), name)?;
    Ok(Installed { name: name.to_owned(), kind })
}

fn voice_name(config: &[u8], path: &Path) -> Result<String, String> {
    let config: serde_json::Value = serde_json::from_slice(config)
        .map_err(|_| crate::lformat!("{} is not a voice package RynthV can install.", super::file_name(path)))?;
    folder_name(config["name"].as_str().unwrap_or_default())
}

/// The voice name made safe as a folder name.
fn folder_name(name: &str) -> Result<String, String> {
    let clean: String = name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let clean = clean.trim().trim_end_matches('.').trim_end().to_owned();
    if clean.is_empty() || clean.starts_with('.') {
        return Err("The voice package has no usable name.".into());
    }
    Ok(clean)
}
