//! Shared `.dnni` models chosen in Settings ▸ Resources ▸ Voices.
//!
//! Flat banks resolve their four model roles directly in `flat.rs`. This module
//! supplies the same shared-model lookup for non-Flat DNNI banks, so a missing
//! acoustic, duration, f0 or vocoder role can be read from the shared folder
//! without copying files into the bank.

use super::{
    Result,
    archive::Archive,
    format::FormatContext,
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

/// Shared model folders to inspect for non-Flat banks.
pub(crate) fn roots() -> Vec<PathBuf> {
    let Ok(settings) = crate::synthesis::settings::SynthesisSettings::load() else {
        return Vec::new();
    };
    let Some(models) = settings.resolved_models_folder() else {
        return Vec::new();
    };
    let mut roots = vec![models.clone()];
    for child in ["models", "duration", "timing", "f0", "vocoder", "acoustic"] {
        let path = models.join(child);
        if path.is_dir() && !roots.iter().any(|root| root == &path) {
            roots.push(path);
        }
    }
    roots
}

/// Every `.dnni` file under the shared model folders, in stable order.
pub(crate) fn files() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for root in roots() {
        collect(&root, &mut paths);
    }
    paths.sort();
    paths.dedup();
    paths
}

fn collect(folder: &Path, paths: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect(&path, paths);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dnni"))
        {
            paths.push(path);
        }
    }
}

/// Model roles provided by one shared `.dnni` file.
pub(crate) fn roles(path: &Path) -> Result<BTreeSet<&'static str>> {
    let archive = Archive::load(path, &FormatContext::dnni_v3())?;
    let mut roles = BTreeSet::new();
    for resource in &archive.resources {
        match u128::from_le_bytes(resource.id.0) {
            0xbc72d4467151f7763681c6765678bb13 => { roles.insert("duration"); }
            0xf82b01e4d6811e3929adc88975d18bdd | 0x34620edf25443fa373c2ee09ae6de624 => {
                roles.insert("f0");
            }
            0xf1ae8760a5d09483514e0211f299af0f | 0xa3d15b952e72382824a13092648ea34e => {
                roles.insert("timbre");
            }
            0xa95bea71e057b1ae3b7924462d6ca9aa => { roles.insert("vocoder"); }
            _ => {}
        }
    }
    Ok(roles)
}

fn catalog_role(role: &str) -> &'static str {
    match role {
        "Duration" | "duration" => "duration",
        "Pitch" | "f0" => "f0",
        "Timbre" | "timbre" => "timbre",
        "Vocoder" | "vocoder" => "vocoder",
        _ => "",
    }
}

/// Whether the shared folder contains a file for every missing catalog role.
pub(crate) fn covers(missing: &[&str]) -> bool {
    let needed: BTreeSet<&'static str> = missing
        .iter()
        .map(|role| catalog_role(role))
        .filter(|role| !role.is_empty())
        .collect();
    if needed.is_empty() {
        return true;
    }
    let mut found = BTreeSet::new();
    for path in files() {
        if let Ok(roles) = roles(&path) {
            found.extend(roles.into_iter().filter(|role| needed.contains(role)));
            if needed.is_subset(&found) {
                return true;
            }
        }
    }
    false
}

/// Names the wanted model roles and every folder that was searched.
pub(crate) fn missing_message(bank: &Path, missing: &[&str]) -> String {
    let wanted = missing
        .iter()
        .map(|role| match catalog_role(role) {
            "duration" => "duration (.dnni)",
            "f0" => "f0 (.dnni)",
            "timbre" => "acoustic/timbre (.dnni)",
            "vocoder" => "vocoder (.dnni)",
            _ => "model (.dnni)",
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut searched = vec![bank.display().to_string()];
    searched.extend(roots().iter().map(|root| root.display().to_string()));
    format!(
        "Local {wanted} model is missing; wanted: {wanted} (searched: {})",
        searched.join("; ")
    )
}
