use super::PhoneConversion;
use crate::synthesis::voice::{Result, VoiceError};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

impl PhoneConversion {
    /// Conversion data stays external, alongside other user-installed models.
    pub fn discover(directory: &Path, explicit: Option<&Path>) -> Result<Arc<Self>> {
        let mut candidates = Vec::new();
        if let Some(path) = explicit {
            candidates.push(path.to_owned());
        } else {
            candidates.push(directory.join("phoneme-conversion.bin"));
            if let Ok(executable) = std::env::current_exe()
                && let Some(parent) = executable.parent()
            {
                candidates.push(parent.join("models/phoneme-conversion.bin"));
                candidates.push(parent.join("data/models/phoneme-conversion.bin"));
            }
            if let Ok(config) = crate::platform::config_directory() {
                candidates.push(config.join("models/phoneme-conversion.bin"));
            }
        }
        let path = candidates
            .into_iter()
            .find(|path| path.is_file())
            .ok_or_else(|| VoiceError::new(crate::i18n::t("PHONE_CONVERSION_REQUIRED")))?;
        let metadata =
            std::fs::metadata(&path).map_err(|error| VoiceError::new(error.to_string()))?;
        type CacheKey = (PathBuf, u64, Option<std::time::SystemTime>);
        static CACHE: OnceLock<Mutex<HashMap<CacheKey, Arc<PhoneConversion>>>> = OnceLock::new();
        let key = (path.clone(), metadata.len(), metadata.modified().ok());
        let mut cache = CACHE
            .get_or_init(Default::default)
            .lock()
            .map_err(|_| VoiceError::new("Phoneme conversion cache is unavailable"))?;
        if let Some(conversion) = cache.get(&key) {
            return Ok(Arc::clone(conversion));
        }
        let conversion = Arc::new(Self::load(&path)?);
        cache.retain(|(old_path, _, _), _| old_path != &path);
        cache.insert(key, Arc::clone(&conversion));
        Ok(conversion)
    }
}
