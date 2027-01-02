//! Voice packages: `.svpk`, `.sfpk` and `.zip` archives, `.sfpks` bundles, and unpacked voicebank
//! folders. The input type is detected by content (ZIP signature and voice markers), not by extension.
//! Built-in Synthesizer V and Synthesizer V Flat banks are installed directly into the
//! voicebank library. Optional v2 bundled neural models can be copied into the common models
//! folder; the package copy replaces an older model with the same file name.

use super::{
    InstallOptions, Installed, Kind, copy_dir_progress, file_name, folders, place, staged,
    write_error, zip::Archive,
};
use crate::synthesis::{
    settings::SynthesisSettings,
    voice::{VoiceAvailability, VoiceCatalog, VoiceRevision},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct InstallProgress {
    /// 0.0 to 1.0 for the current package.
    pub fraction: f32,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct BundledModel {
    /// Path inside the voicebank, for example `models/acoustic.dnni`.
    pub path: String,
    /// Detected role: acoustic/timbre, duration, f0, or vocoder.
    pub role: Option<String>,
}

#[derive(Clone, Debug)]
pub struct VoicebankInspection {
    pub name: String,
    pub version: Option<String>,
    pub characters: Vec<String>,
    pub models: Vec<BundledModel>,
    /// The single common shared-models folder used by Settings.
    pub models_folder: PathBuf,
    /// Existing shared model files that the package will replace.
    pub existing_models: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ExtractionPlan {
    pub copy: Vec<String>,
    pub keep: Vec<String>,
}

/// Decides which bundled models to copy and which existing files to keep untouched.
pub(super) fn plan_extraction(found: &[String], existing: &[String]) -> ExtractionPlan {
    let mut copy = Vec::new();
    let mut keep = Vec::new();
    let mut seen = BTreeSet::new();
    for name in found {
        if !seen.insert(name.clone()) {
            continue;
        }
        // The packaged model is newer than a leftover copy in the shared
        // models folder. Keep nothing stale; copy every bundled model over
        // any existing file with the same name.
        if existing.iter().any(|path| path == name) {
            keep.push(name.clone());
        }
        copy.push(name.clone());
    }
    ExtractionPlan { copy, keep }
}

#[derive(Clone, Debug, Default)]
struct PackageConfig {
    name: Option<String>,
    version: Option<String>,
    characters: Vec<String>,
    checksums: Vec<Checksum>,
    models: Vec<BundledModel>,
    warnings: Vec<String>,
}

#[derive(Clone, Debug)]
struct Checksum {
    path: String,
    algorithm: String,
    expected: String,
}

struct ArchiveLayout {
    prefix: String,
    config: Option<String>,
}

pub(super) fn looks_like_archive(path: &Path) -> bool {
    if path.is_file() {
        return has_zip_end(path);
    }
    false
}

fn has_zip_end(path: &Path) -> bool {
    use std::io::{Read as _, Seek, SeekFrom};
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let Ok(length) = file.metadata().map(|metadata| metadata.len()) else {
        return false;
    };
    let start = length.saturating_sub(22 + 65_535);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return false;
    }
    let mut tail = Vec::new();
    if file.read_to_end(&mut tail).is_err() {
        return false;
    }
    tail.windows(4).any(|bytes| bytes == [0x50, 0x4b, 0x05, 0x06])
}

pub(super) fn install_many_archive(
    path: &Path,
    options: InstallOptions,
    progress: &mut dyn FnMut(InstallProgress),
    depth: usize,
) -> Vec<Result<Installed, String>> {
    let mut archive = match Archive::open(path) {
        Ok(archive) => archive,
        Err(error) => {
            return vec![Err(crate::lformat!(
                "Unsupported package {}: {} (checked {}).",
                file_name(path),
                error,
                path.display()
            ))]
        }
    };
    let prefixes = archive_voice_prefixes(&mut archive);
    let layout = find_archive_layout(&mut archive);
    if let Some(ref layout) = layout {
        // Any archive with several voice roots is a bundle, even when its extension is not `.sfpks`.
        let bundle = prefixes.len() > 1;
        if !bundle {
            return vec![install_archive_layout(path, &mut archive, layout, options, progress)];
        }
    }
    let nested = archive_nested_packages(&archive, depth);
    let has_config = archive
        .entries
        .iter()
        .any(|entry| matches!(base_name(&entry.name), "package-config" | "config.json"));
    // An archive with package config but no voice marker or nested package is incomplete.
    // Other archives are unpacked and scanned for nested packages by ZIP signature as well.
    if nested.is_empty() && prefixes.len() <= 1 && has_config {
        return vec![Err(crate::lformat!(
            "Missing required file in {}: voice.nofs or info.nofs (or a Flat manifest.json). Checked archive entries.",
            path.display()
        ))];
    }
    // A bundle: `.sfpks` can hold several `.sfpk` archives or several extracted voice folders.
    let temp = match folders::staging() {
        Ok(temp) => temp,
        Err(error) => return vec![Err(error)],
    };
    let result = (|| {
        archive.extract_all(&temp).map_err(|error| {
            crate::lformat!("Cannot unpack bundle {}: {} (checked {})", file_name(path), error, path.display())
        })?;
        let mut nested: Vec<PathBuf> = Vec::new();
        collect_nested_archives(&temp, &mut nested);
        nested.sort();
        let mut outcomes = Vec::new();
        if !nested.is_empty() {
            progress(InstallProgress { fraction: 0.05, label: crate::lformat!("Installing bundled voicebanks from {}", file_name(path)) });
            for nested_path in nested {
                outcomes.extend(install_many_archive(&nested_path, options, progress, depth + 1));
            }
        } else {
            for root in voice_roots(&temp) {
                progress(InstallProgress { fraction: 0.05, label: crate::lformat!("Installing voicebank from {}", file_name(path)) });
                outcomes.push(install_folder_at(&root, options, progress));
            }
        }
        if outcomes.is_empty() {
            outcomes.push(Err(crate::lformat!(
                "Unsupported package {}: the bundle has no installable voicebank (checked extracted contents at {}).",
                file_name(path),
                temp.display()
            )));
        }
        Ok(outcomes)
    })();
    let _ = fs::remove_dir_all(&temp);
    match result {
        Ok(outcomes) => outcomes,
        Err(error) => vec![Err(error)],
    }
}

fn archive_nested_packages(archive: &Archive, _depth: usize) -> Vec<String> {
    archive
        .entries
        .iter()
        .filter(|entry| !entry.name.ends_with('/'))
        .filter(|entry| {
            Path::new(&entry.name)
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("sfpk") || ext.eq_ignore_ascii_case("svpk"))
        })
        .map(|entry| entry.name.clone())
        .collect()
}

fn archive_voice_prefixes(archive: &mut Archive) -> Vec<String> {
    let names: Vec<String> = archive
        .entries
        .iter()
        .filter(|entry| !entry.name.ends_with('/'))
        .map(|entry| entry.name.clone())
        .collect();
    let mut prefixes = BTreeSet::new();
    for name in names {
        let base = base_name(&name);
        let marker = matches!(base, "info.nofs" | "voice.nofs")
            || (base == "manifest.json"
                && archive.read(&name).ok().is_some_and(|bytes| is_flat_manifest(&bytes)));
        if marker {
            prefixes.insert(directory_prefix(&name).to_owned());
        }
    }
    prefixes.into_iter().collect()
}

fn find_archive_layout(archive: &mut Archive) -> Option<ArchiveLayout> {
    let names: Vec<String> = archive
        .entries
        .iter()
        .filter(|entry| !entry.name.ends_with('/'))
        .map(|entry| entry.name.clone())
        .collect();
    let mut markers: Vec<(usize, String)> = Vec::new();
    for name in &names {
        let base = base_name(name);
        let marker = matches!(base, "info.nofs" | "voice.nofs")
            || (base == "manifest.json"
                && archive.read(name).ok().is_some_and(|bytes| is_flat_manifest(&bytes)));
        if marker {
            markers.push((name.matches('/').count(), name.clone()));
        }
    }
    markers.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
    let (_, marker) = markers.first()?;
    let prefix = directory_prefix(marker).to_owned();
    let config = ["package-config", "config.json"]
        .into_iter()
        .map(|name| format!("{prefix}{name}"))
        .find(|candidate| names.iter().any(|name| name == candidate))
        .or_else(|| {
            ["package-config", "config.json"]
                .into_iter()
                .find(|name| names.iter().any(|candidate| candidate == name))
                .map(str::to_owned)
        });
    Some(ArchiveLayout { prefix, config })
}

fn directory_prefix(name: &str) -> &str {
    name.rfind('/').map_or("", |index| &name[..=index])
}

fn base_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

fn is_voice_marker(path: &Path) -> bool {
    path.is_dir()
        && (path.join("oto.ini").is_file()
            || path.join("info.nofs").is_file()
            || path.join("voice.nofs").is_file()
            || path
                .join("manifest.json")
                .is_file()
                .then(|| fs::read(path.join("manifest.json")).ok())
                .flatten()
                .is_some_and(|bytes| is_flat_manifest(&bytes)))
}

pub(super) fn is_voice_package(path: &Path) -> bool {
    is_voice_marker(path)
}

fn is_flat_manifest(bytes: &[u8]) -> bool {
    parse_json(bytes)
        .and_then(|value| value.get("format").and_then(Value::as_str).map(str::to_owned))
        .is_some_and(|format| format == "svflat-original-materialized-dds-v1")
}

fn parse_json(bytes: &[u8]) -> Option<Value> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    serde_json::from_slice(bytes).ok()
}

fn install_archive_layout(
    path: &Path,
    archive: &mut Archive,
    layout: &ArchiveLayout,
    options: InstallOptions,
    progress: &mut dyn FnMut(InstallProgress),
) -> Result<Installed, String> {
    progress(InstallProgress { fraction: 0.03, label: crate::lformat!("Reading voicebank package {}", file_name(path)) });
    let config = match layout.config.as_deref() {
        Some(name) => {
            let bytes = archive.read(name)?;
            parse_config(&bytes, path)?
        }
        None => PackageConfig::default(),
    };
    let info = archive_voice_json(archive, &layout.prefix);
    let name = resolve_name(&config, info.as_ref(), path)?;
    let required = archive.total_size();
    staged(|staging| {
        let voice = staging.join(&name);
        fs::create_dir_all(&voice).map_err(|error| format!("Cannot create {}: {error}", voice.display()))?;
        let root = folders::root()?;
        space_check(required, available_space(&root), &voice)?;
        archive.extract(&voice, Some(&layout.prefix), &mut |done, total| {
            let fraction = if total > 0 { 0.08 + 0.78 * (done as f32 / total as f32) } else { 0.5 };
            progress(InstallProgress { fraction, label: crate::lformat!("Extracting voicebank {}", name) });
        })?;
        verify_checksums(&voice, &config, path)?;
        progress(InstallProgress { fraction: 0.9, label: crate::lformat!("Checking voicebank {}", name) });
        settle(&voice, &name, &config, path, options)
    })
}

pub(super) fn install_many_folder(
    path: &Path,
    options: InstallOptions,
    progress: &mut dyn FnMut(InstallProgress),
) -> Vec<Result<Installed, String>> {
    let roots = voice_roots(path);
    if roots.is_empty() {
        return vec![Err(crate::lformat!(
            "Unsupported voicebank folder {}: no voicebank was found (checked {} for oto.ini, info.nofs, voice.nofs or a Flat manifest.json).",
            file_name(path),
            path.display()
        ))];
    }
    roots.into_iter().map(|root| install_folder_at(&root, options, progress)).collect()
}

fn install_folder_at(
    root: &Path,
    options: InstallOptions,
    progress: &mut dyn FnMut(InstallProgress),
) -> Result<Installed, String> {
    progress(InstallProgress { fraction: 0.03, label: crate::lformat!("Reading voicebank folder {}", file_name(root)) });
    let config = folder_config(root)?;
    let info = folder_voice_json(root);
    let name = resolve_name(&config, info.as_ref(), root)?;
    let required = folder_size(root);
    staged(|staging| {
        let voice = staging.join(&name);
        fs::create_dir_all(&voice).map_err(|error| format!("Cannot create {}: {error}", voice.display()))?;
        space_check(required, available_space(&folders::root()?), &voice)?;
        copy_dir_progress(root, &voice, &mut |done, total| {
            let fraction = if total > 0 { 0.08 + 0.78 * (done as f32 / total as f32) } else { 0.5 };
            progress(InstallProgress { fraction, label: crate::lformat!("Copying voicebank {}", name) });
        })?;
        verify_checksums(&voice, &config, root)?;
        progress(InstallProgress { fraction: 0.9, label: crate::lformat!("Checking voicebank {}", name) });
        settle(&voice, &name, &config, root, options)
    })
}

fn resolve_name(config: &PackageConfig, info: Option<&Value>, source: &Path) -> Result<String, String> {
    if let Some(name) = config.name.as_deref().filter(|name| !name.trim().is_empty()) {
        return folder_name(name);
    }
    if let Some(name) = info.and_then(|value| first_string(value, &["name", "productName", "displayName"])) {
        return folder_name(&name);
    }
    let fallback = source
        .file_stem()
        .or_else(|| source.file_name())
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    folder_name(&fallback).map_err(|_| {
        crate::lformat!(
            "The voicebank in {} has no usable name (checked package-config, config.json, info.nofs and the file or folder name).",
            source.display()
        )
    })
}

fn folder_config(root: &Path) -> Result<PackageConfig, String> {
    for name in ["package-config", "config.json"] {
        let path = root.join(name);
        if path.is_file() {
            let bytes = fs::read(&path)
                .map_err(|error| format!("Cannot read {}: {error} (checked {})", path.display(), path.display()))?;
            return parse_config(&bytes, &path);
        }
    }
    Ok(PackageConfig::default())
}

fn parse_config(bytes: &[u8], source: &Path) -> Result<PackageConfig, String> {
    let value: Value = serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
        .map_err(|error| {
            crate::lformat!(
                "Unsupported package {}: cannot parse package config (checked {}): invalid JSON ({error}).",
                file_name(source),
                source.display()
            )
        })?;
    let mut config = PackageConfig::default();
    for key in ["formatVersion", "packageVersion", "schemaVersion"] {
        if let Some(version) = json_u64(value.get(key)) {
            if !(1..=2).contains(&version) {
                config.warnings.push(crate::lformat!(
                    "Wrong voicebank package version {} in {} (checked {}): VokalEdit supports package versions 1 and 2. Installing anyway.",
                    version,
                    file_name(source),
                    source.display()
                ));
            }
        }
    }
    config.name = first_string(&value, &["name", "productName", "displayName", "voiceName"]);
    config.version = first_scalar_string(&value, &["voiceVersion", "productVersion", "version"]);
    config.characters = json_strings(&value, &["characters", "singers", "voices", "speakers"]);
    if let Some(checksums) = value.get("checksums").and_then(Value::as_object) {
        for (path, hash) in checksums {
            if let Some(hash) = hash.as_str().filter(|hash| !hash.trim().is_empty()) {
                config.checksums.push(Checksum {
                    path: path.replace('\\', "/"),
                    algorithm: "sha256".into(),
                    expected: hash.trim().to_ascii_lowercase(),
                });
            }
        }
    }
    if let Some(files) = value.get("files").and_then(Value::as_array) {
        for file in files {
            let Some(path) = first_string(file, &["path", "name", "file"]) else {
                continue;
            };
            for algorithm in ["sha256", "blake3"] {
                if let Some(hash) = file.get(algorithm).and_then(Value::as_str) {
                    config.checksums.push(Checksum {
                        path: path.replace('\\', "/"),
                        algorithm: algorithm.into(),
                        expected: hash.trim().to_ascii_lowercase(),
                    });
                }
            }
        }
    }
    if let Some(models) = value.get("models").and_then(Value::as_array) {
        for model in models {
            let Some(path) = first_string(model, &["file", "path", "name"]) else {
                continue;
            };
            let role = model
                .get("role")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| classify_role(&path).map(str::to_owned));
            config.models.push(BundledModel { path, role });
        }
    }
    for role in ["acoustic", "timbre", "duration", "f0", "vocoder"] {
        if let Some(path) = value.get(role).and_then(Value::as_str).filter(|path| path.ends_with(".dnni")) {
            if !config.models.iter().any(|model| model.path == path) {
                config.models.push(BundledModel {
                    path: path.to_owned(),
                    role: Some(role_name(role).to_owned()),
                });
            }
        }
    }
    Ok(config)
}

fn json_u64(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn first_scalar_string(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        let Some(item) = value.get(*key) else {
            continue;
        };
        match item {
            Value::String(text) if !text.trim().is_empty() => return Some(text.trim().to_owned()),
            Value::Number(number) => return Some(number.to_string()),
            _ => {}
        }
    }
    None
}

fn first_string(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(text) = value.get(*key).and_then(Value::as_str).filter(|text| !text.trim().is_empty()) {
            return Some(text.trim().to_owned());
        }
    }
    None
}

fn json_strings(value: &Value, keys: &[&str]) -> Vec<String> {
    let mut result = Vec::new();
    for key in keys {
        let Some(items) = value.get(*key).and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            let name = item
                .as_str()
                .map(str::to_owned)
                .or_else(|| first_string(item, &["name", "displayName"]));
            if let Some(name) = name.filter(|name| !name.trim().is_empty()) {
                if !result.contains(&name) {
                    result.push(name);
                }
            }
        }
    }
    result
}

fn archive_voice_json(archive: &mut Archive, prefix: &str) -> Option<Value> {
    let names: Vec<String> = archive
        .entries
        .iter()
        .filter(|entry| entry.size <= 4 * 1024 * 1024)
        .filter(|entry| {
            let name = entry.name.as_str();
            base_name(name) == "info.nofs" || base_name(name) == "voice.nofs"
        })
        .filter(|entry| entry.name.starts_with(prefix))
        .map(|entry| entry.name.clone())
        .collect();
    for name in names {
        if let Ok(bytes) = archive.read(&name) {
            if let Some(value) = parse_json(&bytes) {
                return Some(value);
            }
        }
    }
    None
}

fn folder_voice_json(root: &Path) -> Option<Value> {
    for name in ["info.nofs", "voice.nofs"] {
        let path = root.join(name);
        let Ok(metadata) = path.metadata() else {
            continue;
        };
        if !metadata.is_file() || metadata.len() > 4 * 1024 * 1024 {
            continue;
        }
        if let Ok(bytes) = fs::read(&path) {
            if let Some(value) = parse_json(&bytes) {
                return Some(value);
            }
        }
    }
    None
}

/// Classifies the assembled voice and moves it into its library folder.
fn settle(
    voice: &Path,
    name: &str,
    config: &PackageConfig,
    source: &Path,
    options: InstallOptions,
) -> Result<Installed, String> {
    let catalog = VoiceCatalog::scan(voice).map_err(|error| {
        let text = error.to_string();
        if text.to_ascii_lowercase().contains("version") {
            crate::lformat!(
                "Wrong voicebank version in {}: {} (checked {}).",
                name,
                text,
                voice.display()
            )
        } else {
            crate::lformat!(
                "Invalid voicebank {}: {} (checked {}).",
                name,
                text,
                voice.display()
            )
        }
    })?;
    if catalog.entries.is_empty() {
        let detail = catalog.warnings.join("; ");
        return Err(crate::lformat!(
            "Missing required files or invalid voicebank configuration in {}: {} (checked {}).",
            source.display(),
            if detail.is_empty() { "voice metadata could not be read" } else { &detail },
            voice.display()
        ));
    }
    let entry = &catalog.entries[0];
    let mut warnings = config.warnings.clone();
    if let Some(expected) = config.version.as_deref() {
        if let Ok(expected) = expected.parse::<VoiceRevision>() {
            if expected != entry.revision {
                warnings.push(crate::lformat!(
                    "Wrong voicebank version in {}: package config says {} but the voice metadata says {} (checked {}). Installing anyway.",
                    source.display(),
                    expected,
                    entry.revision,
                    voice.join("info.nofs").display()
                ));
            }
        }
    }
    if let VoiceAvailability::Unsupported(reason) = &entry.availability {
        warnings.push(crate::lformat!(
            "Voicebank {} is reported as missing required files or incompatible: {} (checked {}). Installing anyway.",
            name,
            reason,
            voice.display()
        ));
    }
    let kind = if entry.family == Some(crate::synthesis::voice::VoiceFamily::Utau) {
        Kind::UtauVoice
    } else if entry.database_id.starts_with("flat:") {
        Kind::R2FlatVoice
    } else {
        Kind::R2Voice
    };
    let target = folders::folder(kind)?.join(name);
    let mut messages = warnings;
    if target.exists() {
        messages.extend(merge_voicebank(voice, &target, name, entry)?);
    } else {
        place(voice, &target, name)?;
    }
    if options.extract_models {
        if let Err(error) = extract_bundled_models(&target, &mut messages) {
            return Err(crate::lformat!(
                "Voicebank {} is installed at {}, but its bundled neural models could not be extracted: {}",
                name,
                target.display(),
                error
            ));
        }
    } else {
        let found = find_dnni_files(&target);
        if !found.is_empty() {
            messages.push(crate::lformat!(
                "Kept {} bundled model file(s) inside voicebank folder {} (not copied to shared models).",
                found.len(),
                target.display()
            ));
        }
    }
    Ok(Installed { name: name.to_owned(), kind, messages })
}

pub(super) fn is_installed(path: &Path) -> bool {
    let Ok(name) = resolve_name(&PackageConfig::default(), folder_voice_json(path).as_ref(), path) else {
        return false;
    };
    let Ok(catalog) = VoiceCatalog::scan(path) else { return false };
    catalog.entries.first().is_some_and(|entry| {
        let kind = if entry.family == Some(crate::synthesis::voice::VoiceFamily::Utau) {
            Kind::UtauVoice
        } else if entry.database_id.starts_with("flat:") { Kind::R2FlatVoice } else { Kind::R2Voice };
        folders::folder(kind).is_ok_and(|library| library.join(&name).exists())
    })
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

pub(super) fn contains_voicebank(folder: &Path) -> bool {
    is_voice_marker(folder) || !voice_roots(folder).is_empty()
}

fn voice_roots(folder: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    collect_voice_roots(folder, 0, &mut roots);
    roots.sort();
    roots
}

fn collect_voice_roots(folder: &Path, depth: usize, roots: &mut Vec<PathBuf>) {
    if is_voice_marker(folder) {
        roots.push(folder.to_owned());
        return;
    }
    if depth >= 2 {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter(|path| {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_ascii_lowercase();
            !name.starts_with('.')
                && !matches!(name.as_str(), "models" | "meta" | "translations" | "scripts" | "lua" | "plugins")
                && !name.starts_with("clf-data")
        })
        .collect();
    dirs.sort();
    for dir in dirs {
        collect_voice_roots(&dir, depth + 1, roots);
    }
}

/// Nested packages are recognized by `.sfpk`/`.svpk` names or by their ZIP signature.
fn collect_nested_archives(folder: &Path, output: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect_nested_archives(&path, output);
        } else {
            let named_package = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("sfpk") || ext.eq_ignore_ascii_case("svpk"));
            if named_package || looks_like_archive(&path) {
                output.push(path);
            }
        }
    }
}

fn collect_files_with_extensions(folder: &Path, extensions: &[&str], output: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect_files_with_extensions(&path, extensions, output);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| extensions.iter().any(|wanted| ext.eq_ignore_ascii_case(wanted)))
        {
            output.push(path);
        }
    }
}

fn find_dnni_files(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_files_with_extensions(folder, &["dnni"], &mut files);
    files.sort();
    files
}

pub fn inspect_voicebank(path: &Path) -> Result<VoicebankInspection, String> {
    let models_folder = shared_models_folder()?;
    if path.is_dir() {
        let roots = voice_roots(path);
        let root = roots.first().ok_or_else(|| {
            crate::lformat!(
                "Unsupported voicebank folder {}: no voicebank was found (checked {} for info.nofs, voice.nofs or a Flat manifest.json).",
                file_name(path),
                path.display()
            )
        })?;
        let config = folder_config(root)?;
        let info = folder_voice_json(root);
        let name = resolve_name(&config, info.as_ref(), path)?;
        let files = find_dnni_files(root);
        let role_map = flat_role_map(root);
        let models: Vec<BundledModel> = files
            .iter()
            .map(|file| {
                let relative = file.strip_prefix(root).unwrap_or(file).to_string_lossy().replace('\\', "/");
                BundledModel {
                    role: role_for(file, &role_map, &relative).map(str::to_owned),
                    path: relative,
                }
            })
            .collect();
        let existing = existing_models(&models, &models_folder);
        return Ok(VoicebankInspection {
            name,
            version: config.version.or_else(|| info.as_ref().and_then(|value| first_scalar_string(value, &["version", "voiceVersion"]))),
            characters: if config.characters.is_empty() {
                info.as_ref().map(|value| json_strings(value, &["characters", "singers", "voices"])).unwrap_or_default()
            } else {
                config.characters
            },
            models,
            models_folder,
            existing_models: existing,
        });
    }
    if !looks_like_archive(path) {
        return Err(crate::lformat!(
            "{} is not a voicebank package, voicebank folder, or archive VokalEdit can read (checked {}).",
            file_name(path),
            path.display()
        ));
    }
    let mut archive = Archive::open(path).map_err(|error| {
        crate::lformat!(
            "Unsupported package {}: {} (checked {}).",
            file_name(path),
            error,
            path.display()
        )
    })?;
    let Some(layout) = find_archive_layout(&mut archive) else {
        // A bundle of packages/folders; let the installer handle each member.
        return Ok(VoicebankInspection {
            name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            version: None,
            characters: Vec::new(),
            models: Vec::new(),
            models_folder,
            existing_models: Vec::new(),
        });
    };
    let config = match layout.config.as_deref() {
        Some(name) => parse_config(&archive.read(name)?, path)?,
        None => PackageConfig::default(),
    };
    let info = archive_voice_json(&mut archive, &layout.prefix);
    let name = resolve_name(&config, info.as_ref(), path)?;
    let mut models: Vec<BundledModel> = archive
        .entries
        .iter()
        .filter(|entry| !entry.name.ends_with('/'))
        .filter(|entry| entry.name.starts_with(&layout.prefix))
        .filter(|entry| {
            Path::new(&entry.name)
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dnni"))
        })
        .map(|entry| {
            let relative = entry.name.strip_prefix(&layout.prefix).unwrap_or(&entry.name).to_owned();
            let role = classify_role(&relative).map(str::to_owned);
            BundledModel { path: relative, role }
        })
        .collect();
    for model in &config.models {
        if !models.iter().any(|existing| existing.path == model.path) {
            models.push(model.clone());
        }
    }
    let existing = existing_models(&models, &models_folder);
    Ok(VoicebankInspection {
        name,
        version: config.version.or_else(|| info.as_ref().and_then(|value| first_scalar_string(value, &["version", "voiceVersion"]))),
        characters: if config.characters.is_empty() {
            info.as_ref().map(|value| json_strings(value, &["characters", "singers", "voices"])).unwrap_or_default()
        } else {
            config.characters
        },
        models,
        models_folder,
        existing_models: existing,
    })
}

fn existing_models(models: &[BundledModel], models_folder: &Path) -> Vec<String> {
    let mut existing = Vec::new();
    for model in models {
        let Some(name) = Path::new(&model.path).file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if models_folder.join(name).exists() && !existing.iter().any(|item| item == name) {
            existing.push(name.to_owned());
        }
    }
    existing
}

fn shared_models_folder() -> Result<PathBuf, String> {
    if let Ok(settings) = SynthesisSettings::load() {
        if let Some(configured) = settings.models_folder.clone() {
            fs::create_dir_all(&configured)
                .map_err(|error| format!("Cannot create shared models folder {}: {error}", configured.display()))?;
            return Ok(configured);
        }
        if let Some(resolved) = settings.resolved_models_folder() {
            return Ok(resolved);
        }
    }
    folders::models_root()
}

/// Copies bundled voicebank `.dnni` models into the common models folder.
/// A package model replaces an older shared file with the same name.
fn extract_bundled_models(voice: &Path, messages: &mut Vec<String>) -> Result<(), String> {
    let files = find_dnni_files(voice);
    if files.is_empty() {
        return Ok(());
    }
    let destination = shared_models_folder()?;
    let role_map = flat_role_map(voice);
    let mut unique: BTreeMap<String, (PathBuf, String)> = BTreeMap::new();
    for file in files {
        let Some(name) = file.file_name().and_then(|name| name.to_str()).map(str::to_owned) else {
            continue;
        };
        let relative = file.strip_prefix(voice).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        let role = role_for(&file, &role_map, &relative).unwrap_or("model").to_owned();
        unique.entry(name).or_insert((file, role));
    }
    if unique.is_empty() {
        return Ok(());
    }
    let found: Vec<String> = unique.keys().cloned().collect();
    let existing: Vec<String> = found
        .iter()
        .filter(|name| destination.join(name).exists())
        .cloned()
        .collect();
    let plan = plan_extraction(&found, &existing);
    for name in &plan.copy {
        let Some((source, role)) = unique.get(name) else {
            continue;
        };
        let target = destination.join(name);
        let replaced = target.exists();
        fs::copy(source, &target)
            .map_err(|error| format!("Cannot copy {} to {}: {error}", source.display(), target.display()))?;
        if replaced {
            messages.push(crate::lformat!(
                "Updated existing {} model {} from package at {}.",
                role,
                name,
                target.display()
            ));
        } else {
            messages.push(crate::lformat!(
                "Extracted {} model {} to {}.",
                role,
                name,
                target.display()
            ));
        }
    }
    Ok(())
}

/// Returns the identifying file of a voicebank folder, if one is present.
fn voice_marker(folder: &Path) -> Option<PathBuf> {
    ["info.nofs", "voice.nofs", "manifest.json"]
        .into_iter()
        .map(|name| folder.join(name))
        .find(|path| path.is_file())
}

/// Merges a package into an existing voicebank folder without deleting files
/// that the package does not contain. Package files are added or replace
/// older copies, so partial update packages such as a history bundle can be
/// installed after the latest bundle without breaking the bank.
fn merge_voicebank(
    voice: &Path,
    target: &Path,
    name: &str,
    incoming: &crate::synthesis::voice::VoiceCatalogEntry,
) -> Result<Vec<String>, String> {
    let existing_entry = VoiceCatalog::scan(target).ok().and_then(|catalog| catalog.entries.into_iter().next());
    let Some(existing) = existing_entry else {
        let marker = voice_marker(target).unwrap_or_else(|| target.to_owned());
        let incoming_marker = voice_marker(voice).unwrap_or_else(|| voice.to_owned());
        return Err(crate::lformat!(
            "Cannot merge voicebank {} into {}: conflicting files {} and {} (the existing folder is not a readable voicebank). Remove the existing folder or install the matching package.",
            name,
            target.display(),
            marker.display(),
            incoming_marker.display()
        ));
    };
    let same_bank = if existing.family == Some(crate::synthesis::voice::VoiceFamily::Utau)
        && incoming.family == Some(crate::synthesis::voice::VoiceFamily::Utau)
    {
        // UTAU database IDs are derived from the folder path, so the staging
        // folder and the installed folder never share an ID.
        existing
            .display_name
            .eq_ignore_ascii_case(&incoming.display_name)
    } else {
        existing.database_id == incoming.database_id
            && existing
                .display_name
                .eq_ignore_ascii_case(&incoming.display_name)
    };
    if !same_bank {
        let existing_marker = voice_marker(target).unwrap_or_else(|| target.to_owned());
        let incoming_marker = voice_marker(voice).unwrap_or_else(|| voice.to_owned());
        return Err(crate::lformat!(
            "Cannot install voicebank {} into {}: conflicting source files {} (existing bank: {} / {}) and {} (package bank: {} / {}). These are different voicebanks. Remove the existing folder first.",
            name,
            target.display(),
            existing_marker.display(),
            existing.display_name,
            existing.database_id,
            incoming_marker.display(),
            incoming.display_name,
            incoming.database_id
        ));
    }

    // Merge in place: overwriting files in the existing folder avoids moving
    // the target folder aside (which fails with Access Denied on Windows when
    // any file inside it is open or locked by another program).
    let incoming_files = relative_files(voice)?;
    let mut added = 0usize;
    let mut updated = 0usize;
    for relative in &incoming_files {
        let source = voice.join(relative);
        let destination = target.join(relative);
        let existed = destination.exists();
        if let Some(parent) = destination.parent()
            && !parent.exists()
        {
            fs::create_dir_all(parent).map_err(|error| {
                write_error(
                    &format!("Cannot create {}", parent.display()),
                    parent,
                    &error,
                )
            })?;
        }
        let changed = !existed || files_differ(&source, &destination)?;
        if changed {
            fs::copy(&source, &destination).map_err(|error| {
                write_error(
                    &format!(
                        "Cannot copy {} to {}",
                        source.display(),
                        destination.display()
                    ),
                    &destination,
                    &error,
                )
            })?;
        }
        if existed {
            if changed {
                updated += 1;
            }
        } else {
            added += 1;
        }
    }
    Ok(vec![crate::lformat!(
        "Merged update into existing voicebank at {} ({} added, {} updated, other files kept).",
        target.display(),
        added,
        updated
    )])
}

fn relative_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    fn walk(root: &Path, current: &Path, output: &mut Vec<PathBuf>) -> Result<(), String> {
        for entry in fs::read_dir(current).map_err(|error| format!("Cannot read {}: {error}", current.display()))? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            if entry.file_type().map_err(|error| error.to_string())?.is_dir() {
                walk(root, &path, output)?;
            } else {
                output.push(path.strip_prefix(root).unwrap_or(&path).to_owned());
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(root, root, &mut files)?;
    files.sort();
    Ok(files)
}

fn files_differ(left: &Path, right: &Path) -> Result<bool, String> {
    use std::io::Read as _;
    let mut left_file = fs::File::open(left)
        .map_err(|error| write_error(&format!("Cannot read {}", left.display()), left, &error))?;
    let mut right_file = fs::File::open(right)
        .map_err(|error| write_error(&format!("Cannot read {}", right.display()), right, &error))?;
    if left_file.metadata().ok().map(|metadata| metadata.len())
        != right_file.metadata().ok().map(|metadata| metadata.len())
    {
        return Ok(true);
    }
    let mut left_buffer = [0u8; 64 * 1024];
    let mut right_buffer = [0u8; 64 * 1024];
    loop {
        let left_read = left_file.read(&mut left_buffer).map_err(|error| {
            write_error(&format!("Cannot read {}", left.display()), left, &error)
        })?;
        let right_read = right_file.read(&mut right_buffer).map_err(|error| {
            write_error(&format!("Cannot read {}", right.display()), right, &error)
        })?;
        if left_read != right_read || left_buffer[..left_read] != right_buffer[..right_read] {
            return Ok(true);
        }
        if left_read == 0 {
            return Ok(false);
        }
    }
}

fn flat_role_map(voice: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let manifest = voice.join("manifest.json");
    if let Ok(bytes) = fs::read(&manifest) {
        if let Some(value) = parse_json(&bytes) {
            if let Some(models) = value.get("models").and_then(Value::as_array) {
                for model in models {
                    if let (Some(role), Some(file)) = (
                        model.get("role").and_then(Value::as_str),
                        model.get("file").and_then(Value::as_str),
                    ) {
                        map.insert(base_name(file).to_owned(), role_name(role).to_owned());
                    }
                }
            }
        }
    }
    if let Some(value) = folder_voice_json(voice) {
        for (key, role) in [
            ("acoustic", "timbre"),
            ("acoustic_model", "timbre"),
            ("base_model", "timbre"),
            ("duration", "duration"),
            ("timing_model", "duration"),
            ("f0", "f0"),
            ("f0_model", "f0"),
            ("vocoder", "vocoder"),
            ("pitch_model", "vocoder"),
        ] {
            if let Some(reference) = value.get(key).and_then(Value::as_str).filter(|reference| !reference.is_empty()) {
                let file = if reference.ends_with(".dnni") {
                    base_name(reference).to_owned()
                } else {
                    format!("{reference}.dnni")
                };
                map.insert(file, role.to_owned());
            }
        }
    }
    map
}

fn role_for(path: &Path, role_map: &BTreeMap<String, String>, relative: &str) -> Option<&'static str> {
    if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
        if let Some(role) = role_map.get(name) {
            return Some(role_name(role));
        }
    }
    if let Ok(roles) = crate::synthesis::voice::shared_models::roles(path) {
        for role in ["duration", "f0", "timbre", "vocoder"] {
            if roles.contains(role) {
                return Some(role_name(role));
            }
        }
    }
    classify_role(relative)
}

fn role_name(role: &str) -> &'static str {
    match role.to_ascii_lowercase().as_str() {
        "acoustic" | "timbre" | "base" | "base_model" => "acoustic/timbre",
        "duration" | "timing" => "duration",
        "f0" | "pitch" => "f0",
        "vocoder" | "pitch_model" => "vocoder",
        _ => "model",
    }
}

fn classify_role(path: &str) -> Option<&'static str> {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if name.contains("vocoder") || name.contains("pitch_model") || name == "sing.dnni" {
        Some("vocoder")
    } else if name.contains("duration") || name.contains("timing") {
        Some("duration")
    } else if name.contains("acoustic") || name.contains("timbre") || name.contains("base_model") {
        Some("acoustic/timbre")
    } else if name.contains("f0") || name.contains("pitch") {
        Some("f0")
    } else {
        None
    }
}

fn verify_checksums(root: &Path, config: &PackageConfig, source: &Path) -> Result<(), String> {
    for item in &config.checksums {
        let relative = PathBuf::from(item.path.replace('\\', "/"));
        if relative.components().any(|component| !matches!(component, std::path::Component::Normal(_))) {
            return Err(crate::lformat!(
                "Checksum mismatch: unsafe path '{}' in package checksums (checked {}).",
                item.path,
                source.display()
            ));
        }
        let path = root.join(&relative);
        if !path.is_file() {
            return Err(crate::lformat!(
                "Missing required file '{}' listed in package checksums (checked {}).",
                item.path,
                path.display()
            ));
        }
        let actual = hash_file(&path, &item.algorithm)?;
        if !actual.eq_ignore_ascii_case(&item.expected) {
            return Err(crate::lformat!(
                "Checksum mismatch for '{}' in {}: expected {} {}, got {} (checked {}).",
                item.path,
                source.display(),
                item.algorithm,
                item.expected,
                actual,
                path.display()
            ));
        }
    }
    Ok(())
}

fn hash_file(path: &Path, algorithm: &str) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|error| format!("Cannot open {}: {error}", path.display()))?;
    let algorithm = algorithm.to_ascii_lowercase();
    let digest = match algorithm.as_str() {
        "sha256" => {
            let mut hasher = Sha256::new();
            let mut buffer = [0u8; 64 * 1024];
            loop {
                let read = file.read(&mut buffer).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
            }
            let digest = hasher.finalize();
            hex(digest.as_ref())
        }
        "blake3" => {
            let mut hasher = blake3::Hasher::new();
            let mut buffer = [0u8; 64 * 1024];
            loop {
                let read = file.read(&mut buffer).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
            }
            hasher.finalize().to_hex().to_string()
        }
        other => {
            return Err(crate::lformat!(
                "Unsupported checksum algorithm '{}' in package config (checked {}).",
                other,
                path.display()
            ))
        }
    };
    Ok(digest)
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(DIGITS[(byte >> 4) as usize] as char);
        text.push(DIGITS[(byte & 15) as usize] as char);
    }
    text
}

pub(super) fn space_check(required: u64, available: Option<u64>, destination: &Path) -> Result<(), String> {
    if let Some(available) = available {
        if required > available {
            return Err(crate::lformat!(
                "Not enough disk space to install into {}: {} needed, only {} free (checked destination {}).",
                destination.display(),
                format_bytes(required),
                format_bytes(available),
                destination.display()
            ));
        }
    }
    Ok(())
}

fn format_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let bytes = bytes as f64;
    if bytes >= GIB {
        format!("{:.2} GiB", bytes / GIB)
    } else {
        format!("{:.1} MiB", bytes / MIB)
    }
}

fn available_space(path: &Path) -> Option<u64> {
    let existing = path
        .ancestors()
        .find(|candidate| candidate.exists())
        .unwrap_or_else(|| Path::new("."));
    #[cfg(unix)]
    {
        let output = std::process::Command::new("df")
            .arg("-Pk")
            .arg(existing)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8(output.stdout).ok()?;
        let line = text.lines().rev().find(|line| !line.trim().is_empty())?;
        let blocks: u64 = line.split_whitespace().nth(3)?.parse().ok()?;
        Some(blocks.saturating_mul(1024))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = existing.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut available = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, std::ptr::null_mut(), std::ptr::null_mut())
        };
        (ok != 0).then_some(available)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = existing;
        None
    }
}

#[cfg(windows)]
unsafe extern "system" {
    fn GetDiskFreeSpaceExW(
        lpDirectoryName: *const u16,
        lpFreeBytesAvailableToCaller: *mut u64,
        lpTotalNumberOfBytes: *mut u64,
        lpTotalNumberOfFreeBytes: *mut u64,
    ) -> i32;
}

fn folder_size(path: &Path) -> u64 {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !metadata.is_dir() {
        return metadata.len();
    }
    fs::read_dir(path)
        .map(|entries| entries.filter_map(Result::ok).map(|entry| folder_size(&entry.path())).sum())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;
