use super::voice::{VoiceCatalog, VoiceRevision};
mod duration_keys;
mod phoneme_data;
mod phoneme_detection;
pub use phoneme_data::{PhonemeData,PhonemeVersion};
pub use phoneme_detection::DetectedPhonemeData;
pub use duration_keys::VoiceDurationKeyOverride;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceSelection {
    pub database_id: String,
    pub revision: VoiceRevision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum DurationModel {
    VoiceFile(String),
    SharedFile(PathBuf),
    Predictor,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UtauResamplerQuality {
    Fast,
    #[default]
    HighQuality,
}

impl UtauResamplerQuality {
    pub const ALL: [Self; 2] = [Self::Fast, Self::HighQuality];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast",
            Self::HighQuality => "High quality",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SynthesisSettings {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duration_models: Vec<(VoiceSelection, DurationModel)>,
    #[serde(default)]
    pub instruments: super::instruments::InstrumentSettings,
    #[serde(default)]
    pub experiments: super::experiments::ExperimentalSettings,
    #[serde(default)]
    pub utau_resampler_quality: UtauResamplerQuality,
    /// Use the OpenUtau-derived phonemizer / Worldline-style resampler for
    /// UTAU banks. Off keeps the classic UTAU path; default is off.
    #[serde(default)]
    pub openutau_utau_renderer: bool,
    /// UTAU banks found by the Sound Banks scanner. Kept between launches so
    /// the list is not scanned again on startup.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub utau_banks: Vec<super::voice::scan::UtauBankRecord>,
    /// Folders chosen with "Scan UTAU folder". Used by Rescan.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub utau_scan_folders: Vec<PathBuf>,
    /// Destination folder for "Install bank from ZIP...". Falls back to the
    /// first UTAU scan folder, then the library UTAU folder, when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utau_install_folder: Option<PathBuf>,
    pub databases: Option<PathBuf>,
    pub sv1_databases: Option<PathBuf>,
    #[serde(default)]
    pub voice_sources: Vec<PathBuf>,
    #[serde(default)]
    pub audio_converter: Option<PathBuf>,
    #[serde(default)]
    pub phoneme_data: PhonemeData,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phoneme_sources: Vec<PathBuf>,
    #[serde(default)]
    pub phone_conversion: Option<PathBuf>,
    #[serde(default)]
    pub r2_vocoder: Option<PathBuf>,
    #[serde(default)]
    pub r2_vocoder_voice: Option<VoiceSelection>,
    #[serde(default)]
    pub vocoder_r3: bool,
    #[serde(default)]
    pub r2_ai_flat_databases: Option<PathBuf>,
    #[serde(default)]
    pub r2_ai_flat_models: Option<PathBuf>,
    /// Shared folder with acoustic/duration/f0/vocoder `.dnni` models.
    /// Flat and non-Flat banks resolve missing models from here without copying.
    #[serde(default)]
    pub models_folder: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r2_std_pitch_model: Option<PathBuf>,
    pub selected_voice: Option<VoiceSelection>,
    #[serde(default)]
    pub duration_key_override_enabled: bool,
    #[serde(default = "default_duration_key")]
    pub duration_key_override_value: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voice_duration_key_overrides: Vec<VoiceDurationKeyOverride>,
}

fn default_duration_key() -> u64 {
    0
}

impl Default for SynthesisSettings {
    fn default() -> Self {
        Self {
            instruments: Default::default(),
            experiments: Default::default(),
            utau_resampler_quality: UtauResamplerQuality::HighQuality,
            openutau_utau_renderer: false,
            utau_banks: Vec::new(),
            utau_scan_folders: Vec::new(),
            utau_install_folder: None,
            databases: None, sv1_databases: None, phoneme_data:Default::default(), phoneme_sources: Vec::new(), r2_ai_flat_databases:None, r2_ai_flat_models:None, models_folder: None, selected_voice: None,
            r2_std_pitch_model: None,
            voice_sources: Vec::new(),
            audio_converter: None, phone_conversion: None, r2_vocoder: None, r2_vocoder_voice: None, vocoder_r3: false,
            duration_key_override_enabled: false, duration_key_override_value: default_duration_key(),
            voice_duration_key_overrides: Vec::new(),
            duration_models: Vec::new(),
        }
    }
}

impl SynthesisSettings {
    /// Destination folder for ZIP bank installs. Uses the folder chosen in
    /// Settings, then the first UTAU scan folder, then the library UTAU folder.
    /// The folder is created when needed.
    pub fn utau_install_destination(&self) -> Result<PathBuf, String> {
        let directory = if let Some(path) = self.utau_install_folder.clone() {
            path
        } else if let Some(path) = self.utau_scan_folders.first().cloned() {
            path
        } else {
            super::install::folder(super::install::Kind::UtauVoice)?
        };
        fs::create_dir_all(&directory)
            .map_err(|error| format!("Cannot create install folder {}: {error}", directory.display()))?;
        Ok(directory)
    }

    pub fn duration_model_for(&self, voice: &VoiceSelection) -> Option<&DurationModel> {
        self.duration_models.iter().find(|(key, _)| key == voice).map(|(_, model)| model)
    }

    pub fn duration_key_override(&self) -> Option<u64> {
        self.duration_key_override_enabled.then_some(self.duration_key_override_value)
    }

    pub fn canonical_same(left: &Path, right: &Path) -> bool {
        let a = fs::canonicalize(left).unwrap_or_else(|_| left.to_path_buf());
        let b = fs::canonicalize(right).unwrap_or_else(|_| right.to_path_buf());
        a == b
    }

    /// The shared models folder chosen by the user, or an existing folder found
    /// automatically from the legacy Flat models path, the VokalEdit data folder,
    /// voice folder parents, or the usual Synthesizer V Studio locations.
    pub fn resolved_models_folder(&self) -> Option<PathBuf> {
        if let Some(path) = self.models_folder.as_deref()
            && path.is_dir()
        {
            return Some(path.to_path_buf());
        }
        let mut candidates = Vec::new();
        if let Some(path) = self.r2_ai_flat_models.as_ref() {
            candidates.push(path.clone());
        }
        if let Ok(root) = super::install::root() {
            candidates.push(root.join("models"));
        }
        if let Ok(root) = crate::platform::config_directory() {
            candidates.push(root.join("models"));
        }
        for path in [
            self.databases.as_deref(),
            self.sv1_databases.as_deref(),
            self.r2_ai_flat_databases.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(parent) = path.parent() {
                candidates.push(parent.join("models"));
            }
        }
        if let Some(path) = crate::platform::android_models_directory() {
            candidates.push(path);
        }
        for root in ["USERPROFILE", "HOME"].into_iter().filter_map(std::env::var_os) {
            let home = PathBuf::from(root);
            candidates.push(home.join("Documents").join("Synthesizer V Studio").join("models"));
            candidates.push(home.join("Synthesizer V Studio").join("models"));
        }
        candidates.into_iter().find(|path| path.is_dir())
    }

    /// Unified user-configured extra voice folders (merging any legacy split path fields).
    pub fn voice_folders(&self) -> Vec<PathBuf> {
        let default_root = super::install::voices_root().ok();
        let mut folders = Vec::new();
        for path in [
            self.databases.as_deref(),
            self.sv1_databases.as_deref(),
            self.r2_ai_flat_databases.as_deref(),
        ]
        .into_iter()
        .flatten()
        .chain(self.voice_sources.iter().map(PathBuf::as_path))
        {
            if default_root.as_deref().is_some_and(|root| Self::canonical_same(root, path)) {
                continue;
            }
            if !folders.iter().any(|existing: &PathBuf| Self::canonical_same(existing, path)) {
                folders.push(path.to_path_buf());
            }
        }
        folders
    }

    pub fn database_roots(&self) -> impl Iterator<Item = (&'static str, &Path)> {
        [
            ("R3 AI 2", self.databases.as_deref()),
            ("R2 AI", self.sv1_databases.as_deref()),
            ("R2 AI Flat",self.r2_ai_flat_databases.as_deref()),
        ]
        .into_iter()
        .filter_map(|(label, path)| path.map(|path| (label, path)))
        .chain(self.voice_sources.iter().map(|path|("",path.as_path())))
    }

    /// Every voice root to scan: VokalEdit's default voices folder plus user-added folders.
    pub fn scan_roots(&self) -> Vec<(&'static str, PathBuf)> {
        let mut roots = Vec::new();
        if let Ok(default_root) = super::install::voices_root() {
            roots.push(("", default_root));
        }
        for path in self.voice_folders() {
            roots.push(("", path));
        }
        for bank in &self.utau_banks {
            roots.push(("", bank.path.clone()));
        }
        roots
    }

    pub fn has_databases(&self) -> bool {
        !self.voice_folders().is_empty() || super::install::root().is_ok()
    }

    pub fn path() -> Result<PathBuf, String> {
        crate::settings_store::path("synthesis.json")
    }

    pub fn load() -> Result<Self, String> {
        let path = Self::path()?;
        crate::settings_store::load_with_repair(&path, crate::settings_store::recover_fields::<Self>).map_err(|error| crate::lformat!(
            "Your resource settings could not be opened. Voice and instrument paths are temporarily unavailable. Your saved file has been kept and will not be overwritten.\n\nSettings file: {}\n\nCause: {}",
            path.display(), error
        ))
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path()?;

        Self::load()?;
        crate::settings_store::save(&path, self)
    }

    pub fn selected_directory(&self) -> Result<PathBuf, String> {
        if !self.has_databases() {
            return Err("No voice directory configured.".to_owned());
        }
        let selected = self
            .selected_voice
            .as_ref()
            .ok_or_else(|| "No voice selected.".to_owned())?;
        let mut directories = Vec::new();
        let mut errors = Vec::new();
        for (label, root) in self.scan_roots() {
            match VoiceCatalog::scan(&root) {
                Ok(catalog) => {
                    directories.extend(catalog.entries.into_iter().filter_map(|entry| {
                        (entry.database_id == selected.database_id
                            && entry.revision == selected.revision)
                            .then_some(entry.directory)
                    }))
                }
                Err(error) => errors.push(format!("{label} {}：{error}", root.display())),
            }
        }
        directories.sort();
        directories.dedup();
        match directories.len() {
            1 => Ok(directories.pop().expect("one selected directory")),
            0 => {
                let mut message = format!(
                    "Voice {}/{} is not in the configured voice directories.",
                    selected.database_id, selected.revision
                );
                if !errors.is_empty() {
                    message.push('\n');
                    message.push_str(&errors.join("\n"));
                }
                Err(message)
            }
            _ => Err(format!(
                "Voice {}/{} matches multiple files; check the voice directory configuration.",
                selected.database_id, selected.revision
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_folders_merges_legacy_split_paths_and_deduplicates() {
        let dir = std::env::temp_dir().join("rynthvx-unified-folders-test");
        let a = dir.join("a");
        let b = dir.join("b");
        let settings = SynthesisSettings {
            databases: Some(a.clone()),
            sv1_databases: Some(b.clone()),
            r2_ai_flat_databases: Some(a.clone()),
            voice_sources: vec![b.clone(), dir.join("c")],
            ..Default::default()
        };
        assert_eq!(settings.voice_folders(), vec![a, b, dir.join("c")]);
        assert!(
            settings
                .scan_roots()
                .first()
                .is_some_and(|(_, root)| root.ends_with("Voices"))
        );
    }

    #[test]
    fn utau_resampler_quality_defaults_to_high_and_roundtrips() {
        let settings = SynthesisSettings::default();
        assert_eq!(settings.utau_resampler_quality, UtauResamplerQuality::HighQuality);
        let mut value = serde_json::to_value(&settings).unwrap();
        assert_eq!(value["utau_resampler_quality"], serde_json::json!("high_quality"));
        value["utau_resampler_quality"] = serde_json::json!("fast");
        let parsed: SynthesisSettings = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(parsed.utau_resampler_quality, UtauResamplerQuality::Fast);
        // Missing fields in an older settings file keep the default quality.
        value.as_object_mut().unwrap().remove("utau_resampler_quality");
        let legacy: SynthesisSettings = serde_json::from_value(value).unwrap();
        assert_eq!(legacy.utau_resampler_quality, UtauResamplerQuality::HighQuality);
    }

    #[test]
    fn chosen_models_folder_is_used_and_missing_folder_is_ignored() {
        let dir = std::env::temp_dir().join(format!("rynthvx-models-folder-{}", uuid::Uuid::new_v4()));
        let models = dir.join("models");
        std::fs::create_dir_all(&models).unwrap();
        let settings = SynthesisSettings {
            models_folder: Some(models.clone()),
            ..Default::default()
        };
        assert_eq!(settings.resolved_models_folder(), Some(models));
        let missing = SynthesisSettings {
            models_folder: Some(dir.join("does-not-exist")),
            ..Default::default()
        };
        assert_ne!(missing.resolved_models_folder(), Some(dir.join("does-not-exist")), "a stale chosen path must not be returned");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
