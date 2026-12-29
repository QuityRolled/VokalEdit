mod crypto;
mod defaults;
mod materialize;

use super::{PreparedVoice, Result, VoiceError, config::VoiceConfiguration};
use serde_json::Value;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

pub(super) fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    let length = file.metadata()?.len();
    if length > limit as u64 {
        return Err(VoiceError::new("Flat source exceeds its size limit"));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length {
        return Err(VoiceError::new("Flat source changed during reading"));
    }
    Ok(bytes)
}
pub(super) fn is_profile(path: &Path) -> bool {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("nofs"))
    {
        return false;
    }
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut bytes = Vec::new();
    if file.take(196).read_to_end(&mut bytes).is_err() {
        return false;
    }
    bytes.get(192..196) == Some(b"SVDB")
        || bytes
            .strip_prefix(&[0xef, 0xbb, 0xbf])
            .unwrap_or(&bytes)
            .iter()
            .find(|b| !b.is_ascii_whitespace())
            == Some(&b'{')
}
pub(super) struct Profile {
    pub json: Value,
    pub path: PathBuf,
    pub configuration: VoiceConfiguration,
}
impl Profile {
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = read(path, 4 * 1024 * 1024 + 256)?;
        let bytes = if bytes.get(192..196) == Some(b"SVDB") {
            if bytes.len() < 232 {
                return Err(VoiceError::new("Truncated Flat profile"));
            }
            crypto::decode(&bytes[196..212], &bytes[212..bytes.len() - 4])?
        } else {
            bytes
        };
        let json: Value =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
                .map_err(|e| VoiceError::new(format!("Invalid Flat profile: {e}")))?;
        if json.get("enable").and_then(Value::as_bool) == Some(false) {
            return Err(VoiceError::new("Flat profile is disabled"));
        }
        let string = |key: &str| {
            json.get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        let language = match json.get("language").and_then(Value::as_str) {
            Some(language) => normalize(language).ok_or_else(|| {
                VoiceError::new("Flat profile language must identify a recognized native language")
            })?,
            None => defaults::LANGUAGE.to_owned(),
        };
        let f0 = json
            .get("f0_enhancement")
            .and_then(Value::as_f64)
            .unwrap_or(1.0) as f32;
        let mut configuration = VoiceConfiguration::from_materialized(
            string("name"),
            string("version"),
            string("vendor"),
            language,
            f0,
        )?;
        let rap_languages = support_languages(&json)?;
        let mut singing_languages = rap_languages.clone();
        // Flat exposes the native language independently of .multi. It is valid
        // for .multi to omit it (including an empty array). This does not imply
        // that the native language supports rap.
        if !singing_languages.contains(&configuration.default_language) {
            singing_languages.push(configuration.default_language.clone());
        }
        configuration.sv1_features.hdvm = true;
        configuration.sv1_features.rap_languages = rap_languages;
        configuration.supported_languages = singing_languages;
        if let Some(styles) = json.get("styles").and_then(Value::as_array) {
            let names = styles
                .iter()
                .filter_map(|v| v.get("name").and_then(Value::as_str))
                .filter(|n| !matches!(*n, "(base)" | "(default)"))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            configuration.styles = names.clone();
            configuration.resolve_embedded_styles(&names)?;
        }
        Ok(Self {
            json,
            path: path.to_owned(),
            configuration,
        })
    }
    pub fn model(&self, role: &str) -> Result<PathBuf> {
        let (current, legacy, folders, default) = match role {
            "timbre" => (
                "acoustic",
                "base_model",
                &["acoustic", "base"][..],
                defaults::ACOUSTIC_MODEL,
            ),
            "duration" => (
                "duration",
                "timing_model",
                &["duration", "timing"][..],
                defaults::DURATION_MODEL,
            ),
            "f0" => ("f0", "f0_model", &["f0"][..], defaults::F0_MODEL),
            "vocoder" => (
                "vocoder",
                "pitch_model",
                &["vocoder", "sing"][..],
                defaults::VOCODER_MODEL,
            ),
            _ => return Err(VoiceError::new("Unknown Flat model role")),
        };
        let reference = match self.json.get(current).or_else(|| self.json.get(legacy)) {
            None => default,
            Some(Value::String(reference)) => reference,
            Some(_) => {
                return Err(VoiceError::new(format!(
                    "Invalid Flat {role} model reference"
                )));
            }
        };
        if reference.is_empty() {
            return Err(VoiceError::new(format!(
                "R2 AI Flat manifest does not select a {role} model"
            )));
        }
        let reference = if reference.ends_with(".dnni") {
            reference.to_owned()
        } else {
            format!("{reference}.dnni")
        };
        let file = Path::new(&reference);
        if file
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(VoiceError::new("Invalid Flat model reference"));
        }

        // 1. Installed `.sfpk` packages bundle their models directly inside the voice directory.
        let mut local = Vec::new();
        let mut searched = Vec::new();
        if let Some(voice_dir) = self.path.parent() {
            let bundled = voice_dir.join("models");
            local.push(bundled.join(file));
            for directory in folders {
                local.push(bundled.join(directory).join(file));
                local.push(voice_dir.join(directory).join(file));
            }
            local.push(voice_dir.join(file));
            searched.push(voice_dir.to_path_buf());
            searched.push(bundled);
            for directory in folders {
                searched.push(
                    self.path
                        .parent()
                        .unwrap_or(voice_dir)
                        .join("models")
                        .join(directory),
                );
                searched.push(voice_dir.join(directory));
            }
        }
        if let Some(found) = pick_consistent_model(role, &reference, local, &searched)? {
            return Ok(found);
        }

        // 2. Otherwise resolve from the shared models folder, configured unified
        // voice folders, and any legacy Flat model root. Files are used in place.
        let settings =
            crate::synthesis::settings::SynthesisSettings::load().map_err(VoiceError::new)?;
        let mut search_bases = Vec::new();
        for ancestor in self.path.ancestors().skip(1).take(4) {
            search_bases.push(ancestor.to_path_buf());
        }
        if let Some(models_folder) = settings.resolved_models_folder() {
            search_bases.push(models_folder);
        }
        if let Some(configured) = settings.models_folder.as_ref()
            && !searched.iter().any(|path| path == configured)
        {
            searched.push(configured.clone());
        }
        #[cfg(windows)]
        if let Some(documents) = crate::platform::documents_directory() {
            search_bases.push(documents.join("OPSV/Dreamtonics/Synthesizer V Studio"));
        }
        search_bases.extend(crate::synthesis::install::apps::flat_resource_folders());
        for (_, root) in settings.scan_roots() {
            search_bases.push(root);
        }
        if let Some(legacy_models) = settings.r2_ai_flat_models.as_deref() {
            search_bases.push(legacy_models.to_path_buf());
        }
        let mut shared = Vec::new();
        for base in search_bases {
            if !base.is_dir() {
                continue;
            }
            let candidates = [
                base.clone(),
                base.join("models"),
                base.join("R2 AI Flat/models"),
                base.join("data/Dreamtonics/Synthesizer V Studio/models"),
            ];
            for root in &candidates {
                if !root.is_dir() {
                    continue;
                }
                if !searched.iter().any(|path| path == root) {
                    searched.push(root.clone());
                }
                for directory in folders {
                    shared.push(root.join(directory).join(file));
                }
                shared.push(root.join(file));
            }
        }
        pick_consistent_model(role, &reference, shared, &searched)?.ok_or_else(|| {
            let searched = searched
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join("; ");
            VoiceError::new(format!(
                "Selected Flat {role} model is missing: wanted {reference} (searched: {searched})"
            ))
        })
    }
}
fn pick_consistent_model(
    role: &str,
    reference: &str,
    mut choices: Vec<PathBuf>,
    searched: &[PathBuf],
) -> Result<Option<PathBuf>> {
    choices.retain(|p| p.is_file());
    choices.sort();
    choices.dedup();
    let Some(first) = choices.first() else {
        return Ok(None);
    };
    if choices.len() > 1 {
        let expected = read(first, 128 * 1024 * 1024)?;
        for candidate in &choices[1..] {
            if read(candidate, 128 * 1024 * 1024)? != expected {
                let files = choices
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join("; ");
                let folders = if searched.is_empty() {
                    "none".to_owned()
                } else {
                    searched
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join("; ")
                };
                return Err(VoiceError::new(format!(
                    "Selected Flat {role} model has conflicting source files (wanted {reference}). Conflicting files: {files}. Searched folders: {folders}"
                )));
            }
        }
    }
    Ok(Some(first.clone()))
}
fn support_languages(json: &Value) -> Result<Vec<String>> {
    // Singer::supportLanguages catches both a missing field and JSON type
    // failures; the original returns its fixed legacy default in either case.
    let entries = match json.get("support_languages").and_then(Value::as_array) {
        Some(values) if values.iter().all(Value::is_string) => values
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>(),
        _ => defaults::LANGUAGES.to_vec(),
    };
    let mut languages = Vec::new();
    for (index, text) in entries.into_iter().enumerate() {
        // The original Flat NOFS hook joins array members with spaces.
        for text in text.split_whitespace() {
            let language = normalize(text).ok_or_else(|| {
                VoiceError::new(format!(
                    "Flat profile support_languages[{index}] contains an unrecognized language"
                ))
            })?;
            if !languages.contains(&language) {
                languages.push(language);
            }
        }
    }
    Ok(languages)
}

fn normalize(text: &str) -> Option<String> {
    let normalized = text.trim().to_ascii_lowercase();
    let alias = match normalized.as_str() {
        "ja" | "jp" => "japanese",
        "zh" | "cn" => "mandarin",
        "en" => "english",
        "ko" | "kr" => "korean",
        "yue" => "cantonese",
        "es" => "spanish",
        _ => normalized.as_str(),
    };
    crate::model::Language::parse(alias).map(|language| language.id().to_owned())
}
pub(super) fn load(path: &Path) -> Result<(PreparedVoice, VoiceConfiguration)> {
    let profile = Profile::open(path)?;
    let mut voice = materialize::prepare(&profile)?;
    let mut configuration = profile.configuration;
    let tree = voice.model("timbre")?;
    let node = tree.node(tree.root_index())?.children[1];
    let count = tree
        .node(tree.node(node)?.children[0])?
        .children
        .len()
        .checked_sub(1)
        .ok_or_else(|| VoiceError::new("Flat style map is empty"))?;
    let names = crate::synthesis::vocal_modes::ordered_style_names(tree, node, count)?;
    configuration.resolve_embedded_styles(&names)?;
    voice = voice.with_vocal_modes(Some(names))?;
    if let Some(error) = &voice.summary().stage_preparation_error {
        return Err(VoiceError::new(error.clone()));
    }
    Ok((voice, configuration))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn profile_configuration(fields: Value) -> Result<VoiceConfiguration> {
        let mut manifest = serde_json::json!({
            "name": "Synthetic fixture", "version": "101", "vendor": "Fixture"
        });
        manifest.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        let dir = std::env::temp_dir().join(format!("rvx-flat-language-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("info.nofs");
        fs::write(&path, manifest.to_string()).unwrap();
        let result = Profile::open(&path).map(|profile| profile.configuration);
        fs::remove_file(&path).unwrap();
        fs::remove_dir(&dir).unwrap();
        result
    }

    #[test]
    fn flat_missing_languages_use_defaults_but_explicit_empty_does_not() {
        let profile = profile_configuration(serde_json::json!({})).unwrap();
        assert_eq!(profile.default_language, "japanese");
        assert_eq!(profile.supported_languages, defaults::LANGUAGES);
        assert_eq!(profile.sv1_features.rap_languages, defaults::LANGUAGES);

        let profile = profile_configuration(serde_json::json!({
            "language": "en", "support_languages": []
        })).unwrap();
        assert_eq!(profile.default_language, "english");
        assert_eq!(profile.supported_languages, ["english"]);
        assert!(profile.sv1_features.rap_languages.is_empty());
    }

    #[test]
    fn flat_native_language_remains_available_when_omitted_from_multilingual_list() {
        let profile = profile_configuration(serde_json::json!({
            "language": "Japanese", "support_languages": ["en", "ENGLISH", "Spanish", "es"]
        })).unwrap();
        assert_eq!(profile.default_language, "japanese");
        assert_eq!(profile.supported_languages, ["english", "spanish", "japanese"]);
        assert_eq!(profile.sv1_features.rap_languages, ["english", "spanish"]);

        let normalized = profile_configuration(serde_json::json!({
            "language": " Japanese ", "support_languages": ["JP", " Japanese "]
        })).unwrap();
        assert_eq!(normalized.supported_languages, ["japanese"]);
        assert_eq!(normalized.sv1_features.rap_languages, ["japanese"]);
    }

    #[test]
    fn flat_language_type_errors_use_original_legacy_defaults() {
        for fields in [
            serde_json::json!({"language": 1, "support_languages": "japanese"}),
            serde_json::json!({"language": null, "support_languages": ["en", false]}),
            serde_json::json!({"language": false, "support_languages": null}),
        ] {
            let profile = profile_configuration(fields).unwrap();
            assert_eq!(profile.default_language, defaults::LANGUAGE);
            assert_eq!(profile.supported_languages, defaults::LANGUAGES);
            assert_eq!(profile.sv1_features.rap_languages, defaults::LANGUAGES);
        }
    }

    #[test]
    fn flat_explicit_nonlegacy_languages_are_preserved() {
        let profile = profile_configuration(serde_json::json!({
            "language": "French",
            "support_languages": ["french-xsampa", "German", "italian", "portuguese", "vietnamese"]
        })).unwrap();
        let expected = ["french", "german", "italian", "portuguese", "vietnamese"];
        assert_eq!(profile.default_language, "french");
        assert_eq!(profile.supported_languages, expected);
        assert_eq!(profile.sv1_features.rap_languages, expected);
    }

    #[test]
    fn flat_unknown_language_values_have_field_specific_errors() {
        for (fields, expected) in [
            (serde_json::json!({"language": "  "}), "recognized native language"),
            (serde_json::json!({"language": "unknown"}), "recognized native language"),
            (serde_json::json!({"support_languages": ["en", "unknown"]}), "support_languages[1] contains an unrecognized language"),
        ] {
            assert!(profile_configuration(fields).unwrap_err().to_string().contains(expected));
        }
    }

    #[test]
    fn bundled_voice_models_resolve_without_flat_directory_settings() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("rynthvx-flat-local-{unique}"));
        let models = dir.join("models");
        fs::create_dir_all(&models).unwrap();
        let manifest = dir.join("info.nofs");
        let dnni = models.join("6bae06a21740d43239846856bac18a45.dnni");
        fs::write(&dnni, b"stub-model").unwrap();
        fs::write(&manifest, br#"{"name":"Miku","version":"202","language":"japanese","acoustic":"6bae06a21740d43239846856bac18a45"}"#).unwrap();

        let profile = Profile::open(&manifest).unwrap();
        assert_eq!(profile.model("timbre").unwrap(), dnni);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_flat_model_error_names_file_and_searched_folder() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("rynthvx-flat-missing-{unique}"));
        fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("info.nofs");
        fs::write(
            &manifest,
            br#"{"name":"Missing","version":"100","language":"japanese","acoustic":"deadbeef"}"#,
        )
        .unwrap();
        let profile = Profile::open(&manifest).unwrap();
        let error = profile.model("timbre").unwrap_err().to_string();
        assert!(error.contains("wanted deadbeef.dnni"), "{error}");
        assert!(error.contains(&dir.display().to_string()), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn conflicting_flat_model_error_lists_full_paths_and_searched_folders() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("rynthvx-flat-conflict-{unique}"));
        let models = dir.join("models");
        fs::create_dir_all(&models).unwrap();
        let manifest = dir.join("info.nofs");
        fs::write(
            &manifest,
            br#"{"name":"Conflict","version":"100","language":"japanese","acoustic":"deadbeef"}"#,
        )
        .unwrap();
        let packaged = models.join("deadbeef.dnni");
        let legacy = dir.join("deadbeef.dnni");
        fs::write(&packaged, b"packaged model").unwrap();
        fs::write(&legacy, b"stale legacy model").unwrap();

        let profile = Profile::open(&manifest).unwrap();
        let error = profile.model("timbre").unwrap_err().to_string();
        assert!(error.contains("Selected Flat timbre model has conflicting source files"), "{error}");
        assert!(error.contains(&packaged.display().to_string()), "{error}");
        assert!(error.contains(&legacy.display().to_string()), "{error}");
        assert!(error.contains(&dir.display().to_string()), "{error}");
        assert!(error.contains(&models.display().to_string()), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn encrypted_flat_profile_loads_like_a_plaintext_profile() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("rynthvx-flat-encrypted-{unique}"));
        fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("info.nofs");
        let hex = |text: &str| {
            (0..text.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
                .collect::<Vec<u8>>()
        };
        let mut bytes = vec![0u8; 192];
        bytes.extend_from_slice(b"SVDB");
        bytes.extend_from_slice(&hex("00112233445566778899aabbccddeeff"));
        bytes.extend_from_slice(&hex("9073d316d2e93bf39b6db1588f1e20be4d446c813cd5e6fd3013651047564c20a511778c55f9a0445eeb2dfb3355a58b173898d6d042dfad8c173c2b8e01dc4d4cf24cfd6339280bb1f1d13932b771e04c96d3b6a40045e3c5a104fb0280d7d7"));
        bytes.extend_from_slice(&[0u8; 4]);
        fs::write(&manifest, bytes).unwrap();

        let profile = Profile::open(&manifest).unwrap();
        assert_eq!(profile.json["name"], "Teto Fixture");
        assert_eq!(profile.configuration.version, "200");
        assert_eq!(profile.configuration.default_language, "japanese");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn optional_fixture_loads_flat_manifest_and_lyrics() {
        let (Some(sv_flat), Some(manifest)) = (
            std::env::var_os("RYNTHV_SV_FLAT_DIR").map(PathBuf::from),
            std::env::var_os("RYNTHV_FLAT_MANIFEST").map(PathBuf::from),
        ) else {
            return;
        };
        if !sv_flat.is_dir() || !manifest.is_file() {
            return;
        }
        let mut data = crate::synthesis::settings::PhonemeData::default();
        data.r2_ai_flat = Some(sv_flat);
        let dict_dir = data
            .resolve(crate::synthesis::settings::PhonemeVersion::R2AiFlat)
            .unwrap();
        let inventory = crate::synthesis::voice::VoiceInventory::load(&manifest).unwrap();
        let voice = inventory.prepare().unwrap();
        assert!(voice.summary().stage_preparation_error.is_none());
        let config = inventory.configuration.as_ref().unwrap();
        let _frontend = crate::synthesis::score::LyricFrontend::for_voice_with_conversion(
            &dict_dir, config, None,
        )
        .unwrap();
    }
}
