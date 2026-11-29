mod host_math;
mod invocation;

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};
use wasmi::{Engine, Module};

struct CachedModule {
    modified: Option<SystemTime>,
    bytes: u64,
    module: Arc<Module>,
}

pub(crate) fn evaluate(path: &Path, input: &[u8]) -> Result<Vec<u8>, String> {
    if input.len() > 16 * 1024 * 1024 {
        return Err("Optional module request exceeds 16 MiB".into());
    }
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedModule>>> = OnceLock::new();
    let engine = ENGINE.get_or_init(Engine::default);
    let metadata = fs::metadata(path)
        .map_err(|error| format!("Cannot read optional module {}: {error}", path.display()))?;
    let modified = metadata.modified().ok();
    let module = {
        let mut cache = CACHE
            .get_or_init(Default::default)
            .lock()
            .map_err(|_| "Optional module cache is unavailable")?;
        if let Some(cached) = cache.get(path)
            && cached.modified == modified
            && cached.bytes == metadata.len()
        {
            Arc::clone(&cached.module)
        } else {
            let bytes = fs::read(path).map_err(|error| error.to_string())?;
            let module =
                Arc::new(Module::new(engine, &bytes[..]).map_err(|error| {
                    format!("Invalid optional module {}: {error}", path.display())
                })?);
            if let Some(import) = module
                .imports()
                .find(|import| !host_math::supports(import.module(), import.name()))
            {
                return Err(format!(
                    "Unsupported optional module import: {}.{}",
                    import.module(),
                    import.name()
                ));
            }
            cache.insert(
                path.to_owned(),
                CachedModule {
                    modified,
                    bytes: metadata.len(),
                    module: Arc::clone(&module),
                },
            );
            module
        }
    };
    let model_path = path.with_extension("json");
    let model = match fs::read(&model_path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(format!(
                "Cannot read module data {}: {error}",
                model_path.display()
            ));
        }
    };
    invocation::run(engine, &module, input, model.as_deref())
        .map_err(|error| format!("Optional module {}: {error}", path.display()))
}
