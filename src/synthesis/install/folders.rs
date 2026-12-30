//! VokalEdit's own install folders inside its data folder. They are scanned alongside the
//! voice and instrument folders the user configures.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// R3 voices: `<voice id>/<revision>/*.dnni`.
    R3Voice,
    /// R2 AI voices from `.sfpk` packages: `<voice name>/info.nofs`.
    R2Voice,
    /// Legacy custom-edition AI voices from `.sfpk` packages: `<voice name>/info.nofs`.
    R2FlatVoice,
    /// UTAU voicebanks: a folder with `oto.ini` and `.wav` samples.
    UtauVoice,
    /// Instruments: `<instrument id>/<revision>/*.dnni`.
    Instrument,
}

impl Kind {
    pub const VOICES: [Self; 4] = [Self::R3Voice, Self::R2Voice, Self::R2FlatVoice, Self::UtauVoice];

    pub fn label(self) -> &'static str {
        match self {
            Self::R3Voice => "R3 AI 2",
            Self::R2Voice => "R2 AI",
            Self::R2FlatVoice => "R2 AI Flat",
            Self::UtauVoice => "UTAU",
            Self::Instrument => "Instruments",
        }
    }

    pub fn is_voice(self) -> bool {
        self != Self::Instrument
    }

    fn relative(self) -> &'static str {
        match self {
            Kind::R3Voice => "Voices/R3 AI 2",
            Kind::R2Voice => "Voices/R2 AI",
            Kind::R2FlatVoice => "Voices/R2 AI Flat",
            Kind::UtauVoice => "Voices/UTAU",
            Kind::Instrument => "Instruments",
        }
    }
}

pub fn root() -> Result<PathBuf, String> {
    #[cfg(test)]
    if let Some(root) = TEST_ROOT.with(|slot| slot.borrow().clone()) {
        return Ok(root);
    }
    crate::platform::config_directory().map(|directory| directory.join("Library"))
}

#[cfg(test)]
std::thread_local! {
    static TEST_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(super) struct TestRootGuard(Option<PathBuf>);

#[cfg(test)]
impl Drop for TestRootGuard {
    fn drop(&mut self) {
        TEST_ROOT.with(|slot| *slot.borrow_mut() = self.0.take());
    }
}

/// Redirects the library root for the current test thread until the guard is dropped.
#[cfg(test)]
pub(super) fn test_root(root: &std::path::Path) -> TestRootGuard {
    let previous = TEST_ROOT.with(|slot| slot.replace(Some(root.to_owned())));
    TestRootGuard(previous)
}

/// The common shared-models folder (`Library/models`), created on demand.
pub fn models_root() -> Result<PathBuf, String> {
    let path = root()?.join("models");
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Cannot create models folder {}: {error}", path.display()))?;
    Ok(path)
}

/// VokalEdit's single default voices folder (`Library/Voices`), created on demand.
pub fn voices_root() -> Result<PathBuf, String> {
    let path = root()?.join("Voices");
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Cannot create library folder {}: {error}", path.display()))?;
    Ok(path)
}

/// VokalEdit's phoneme data folder (`Library/Phonemes`), which may not exist yet.
pub fn phonemes_folder() -> Result<PathBuf, String> {
    root().map(|root| root.join("Phonemes"))
}

/// VokalEdit's phoneme data folder (`Library/Phonemes`), created on demand.
pub fn phonemes_root() -> Result<PathBuf, String> {
    let path = phonemes_folder()?;
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Cannot create library folder {}: {error}", path.display()))?;
    Ok(path)
}

/// Shared pronunciation models and optional R2 Standard f0.dnni.
pub fn pronunciation_models_root() -> Result<PathBuf, String> {
    let path = root()?.join("Pronunciation Models");
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Cannot create library folder {}: {error}", path.display()))?;
    Ok(path)
}

/// Where VokalEdit keeps its room model pack (`Library/rooms.drirpack`).
pub fn room_pack() -> Result<PathBuf, String> {
    root().map(|root| root.join("rooms.drirpack"))
}

/// The install folder for `kind`, created on demand.
pub fn folder(kind: Kind) -> Result<PathBuf, String> {
    let path = root()?.join(kind.relative());
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Cannot create library folder {}: {error}", path.display()))?;
    Ok(path)
}

/// A fresh scratch folder for assembling an install before it is moved into place.
pub(super) fn staging() -> Result<PathBuf, String> {
    let path = root()?.join(".staging").join(uuid::Uuid::new_v4().simple().to_string());
    std::fs::create_dir_all(&path)
        .map_err(|error| format!("Cannot create staging folder {}: {error}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_and_scan_roots_use_the_vokaledit_data_folder() {
        let library = root().unwrap();
        let normalized = library.to_string_lossy().replace('\\', "/");
        assert!(
            normalized.ends_with("VokalEdit/Library"),
            "library root must be under VokalEdit: {}",
            library.display()
        );
        assert!(normalized.ends_with("Library"));
        let voices = root().unwrap().join("Voices");
        assert!(voices.to_string_lossy().replace('\\', "/").ends_with("VokalEdit/Library/Voices"));
        let scan = crate::synthesis::settings::SynthesisSettings::default().scan_roots();
        assert!(
            scan.iter().any(|(_, path)| path.to_string_lossy().replace('\\', "/").ends_with("VokalEdit/Library/Voices")),
            "default voice scan root must be VokalEdit/Library/Voices"
        );
    }
}
