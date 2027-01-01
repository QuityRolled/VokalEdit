//! Bounded in-process cache for loaded render models.
//!
//! A model is reused when bank, version, language and compute device match.
//! The cache keeps only the newest two entries so old banks are released.

use crate::synthesis::{
    engine::standard::StandardRenderer,
    gpu,
    render_profile,
    voice::standard::StdVoice as VoiceDescriptor,
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
};

pub const DEFAULT_CAPACITY: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelKey {
    pub bank: String,
    pub version: String,
    pub language: String,
    pub device: String,
    pub kind: &'static str,
}

impl ModelKey {
    pub fn new(
        bank: impl Into<String>,
        version: impl Into<String>,
        language: impl Into<String>,
        device: impl Into<String>,
        kind: &'static str,
    ) -> Self {
        Self {
            bank: bank.into(),
            version: version.into(),
            language: language.into(),
            device: device.into(),
            kind,
        }
    }
}

pub struct ModelCache<T> {
    capacity: usize,
    entries: VecDeque<(ModelKey, Arc<T>)>,
    hits: u64,
    loads: u64,
}

impl<T> ModelCache<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: VecDeque::new(),
            hits: 0,
            loads: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn loads(&self) -> u64 {
        self.loads
    }

    pub fn keys(&self) -> impl Iterator<Item = &ModelKey> {
        self.entries.iter().map(|(key, _)| key)
    }

    fn position(&self, key: &ModelKey) -> Option<usize> {
        self.entries.iter().position(|(cached, _)| cached == key)
    }

    /// Returns the cached value for `key`, or loads and stores it. The bool is
    /// true on a cache hit.
    pub fn get_or_load<E>(
        &mut self,
        key: ModelKey,
        load: impl FnOnce() -> Result<T, E>,
    ) -> Result<(Arc<T>, bool), E> {
        if let Some(index) = self.position(&key) {
            self.hits = self.hits.saturating_add(1);
            let entry = self.entries.remove(index).expect("cache index exists");
            let value = Arc::clone(&entry.1);
            self.entries.push_back(entry);
            return Ok((value, true));
        }
        let value = Arc::new(load()?);
        self.loads = self.loads.saturating_add(1);
        if self.capacity == 0 {
            return Ok((value, false));
        }
        while self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back((key, Arc::clone(&value)));
        Ok((value, false))
    }
}

impl<T> Default for ModelCache<T> {
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }
}

type CachedStandard = Arc<Mutex<StandardRenderer>>;

fn standard_cache() -> &'static Mutex<ModelCache<Mutex<StandardRenderer>>> {
    static CACHE: OnceLock<Mutex<ModelCache<Mutex<StandardRenderer>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(ModelCache::new(DEFAULT_CAPACITY)))
}

fn standard_key(descriptor: &VoiceDescriptor) -> ModelKey {
    ModelKey::new(
        descriptor.database_id.clone(),
        descriptor.configuration.version.clone(),
        descriptor.configuration.default_language.clone(),
        gpu::device_key(),
        "standard",
    )
}

/// Returns a cached STD renderer for the same bank, version, language and
/// compute device. The renderer is mutex-protected because two workers that
/// resolve to the same bank must not execute on it at the same time.
pub(crate) fn standard_renderer(descriptor: &VoiceDescriptor) -> Result<CachedStandard, String> {
    let _scope = render_profile::stage("model.load.standard_renderer");
    let key = standard_key(descriptor);
    let mut cache = standard_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (renderer, hit) = cache.get_or_load(key, || {
        StandardRenderer::from_voice(descriptor.clone())
            .map(Mutex::new)
            .map_err(|error| error.to_string())
    })?;
    render_profile::event(
        "model.cache.standard",
        if hit { "status=hit" } else { "status=miss" },
    );
    Ok(renderer)
}

/// Drop every loaded standard renderer. The next worker reload opens the
/// current bank files again (for example after the oto.ini editor saves).
pub(crate) fn invalidate_standard_cache() {
    let mut cache = standard_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *cache = ModelCache::new(DEFAULT_CAPACITY);
}

#[cfg(test)]
pub fn clear_standard_cache() {
    if let Some(mut cache) = standard_cache().try_lock().ok() {
        *cache = ModelCache::new(DEFAULT_CAPACITY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn key(bank: &str, version: &str, language: &str, device: &str) -> ModelKey {
        ModelKey::new(bank, version, language, device, "standard")
    }

    #[test]
    fn same_bank_version_language_and_device_reuses_loaded_model() {
        let mut cache = ModelCache::<String>::new(2);
        let loads = AtomicU64::new(0);
        let mut load = || {
            loads.fetch_add(1, Ordering::Relaxed);
            Ok::<_, &'static str>("model".to_owned())
        };
        let (first, first_hit) = cache.get_or_load(key("bank", "1", "turkish", "Vulkan"), &mut load).unwrap();
        let (second, second_hit) = cache.get_or_load(key("bank", "1", "turkish", "Vulkan"), &mut load).unwrap();
        assert!(!first_hit);
        assert!(second_hit);
        assert_eq!(loads.load(Ordering::Relaxed), 1);
        assert_eq!(cache.loads(), 1);
        assert_eq!(cache.hits(), 1);
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn cache_entry_changes_with_language_version_bank_or_device() {
        let variants = [
            key("bank", "1", "turkish", "Vulkan"),
            key("bank", "2", "turkish", "Vulkan"),
            key("bank", "1", "english", "Vulkan"),
            key("bank", "1", "turkish", "Dx12"),
            key("other", "1", "turkish", "Vulkan"),
        ];
        for (index, variant) in variants.iter().enumerate() {
            for (other_index, other) in variants.iter().enumerate() {
                assert_eq!(*variant == *other, index == other_index);
            }
        }
    }

    #[test]
    fn cache_keeps_only_the_newest_two_models() {
        let mut cache = ModelCache::<String>::new(2);
        for (model, bank) in [("a", "A"), ("b", "B"), ("c", "C")] {
            cache
                .get_or_load(key(bank, "1", "turkish", "Vulkan"), || Ok::<_, &'static str>(model.to_owned()))
                .unwrap();
        }
        assert_eq!(cache.len(), 2);
        let keys: Vec<_> = cache.keys().map(|key| key.bank.as_str()).collect();
        assert_eq!(keys, ["B", "C"]);
        let mut reloaded = false;
        cache
            .get_or_load(key("A", "1", "turkish", "Vulkan"), || {
                reloaded = true;
                Ok::<_, &'static str>("a".to_owned())
            })
            .unwrap();
        assert!(reloaded);
        let keys: Vec<_> = cache.keys().map(|key| key.bank.as_str()).collect();
        assert_eq!(keys, ["C", "A"]);
    }

    #[test]
    fn error_is_not_cached() {
        let mut cache = ModelCache::<String>::new(2);
        let first = cache.get_or_load(key("bank", "1", "turkish", "Vulkan"), || Err::<String, _>("bad"));
        assert!(first.is_err());
        assert!(cache.is_empty());
        let second = cache.get_or_load(key("bank", "1", "turkish", "Vulkan"), || Ok::<_, &'static str>("ok".to_owned()));
        assert!(second.is_ok());
        assert_eq!(cache.loads(), 1);
    }

    #[test]
    fn cached_model_lookup_is_faster_than_cold_load() {
        fn synthetic_load() -> Result<u64, &'static str> {
            let mut acc = 0u64;
            for value in 0..1_000_000u64 {
                acc = acc.wrapping_add(std::hint::black_box(value).rotate_left(7));
            }
            Ok(std::hint::black_box(acc))
        }
        let mut cache = ModelCache::<u64>::new(2);
        let cold_key = key("bank", "1", "turkish", "Vulkan");
        let started = std::time::Instant::now();
        cache.get_or_load(cold_key.clone(), synthetic_load).unwrap();
        let cold = started.elapsed();
        let started = std::time::Instant::now();
        let (_, hit) = cache.get_or_load(cold_key, synthetic_load).unwrap();
        let warm = started.elapsed();
        assert!(hit);
        assert!(warm < cold / 5, "warm lookup {warm:?} must be much faster than cold load {cold:?}");
    }
}
