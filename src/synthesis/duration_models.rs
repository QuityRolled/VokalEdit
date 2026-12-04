use std::path::PathBuf;

pub(crate) fn directory() -> Result<PathBuf, String> {
    crate::platform::config_directory().map(|root| root.join("models").join("duration"))
}

pub(crate) fn module_path() -> Result<PathBuf, String> {
    directory().map(|root| root.join("duration_predictor.wasm"))
}
