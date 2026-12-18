//! Native file and message dialogs. Android uses the Storage Access Framework
//! through `VokalActivity`, then converts document URIs to raw storage paths
//! so the existing Rust file code can read and write shared storage.

use std::path::{Path, PathBuf};

#[cfg(not(target_os = "android"))]
#[derive(Clone, Default)]
pub struct FileDialog {
    inner: rfd::FileDialog,
}

#[cfg(not(target_os = "android"))]
impl FileDialog {
    pub fn new() -> Self {
        Self { inner: rfd::FileDialog::new() }
    }
    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.inner = self.inner.set_title(title);
        self
    }
    pub fn add_filter(mut self, name: &str, extensions: &[&str]) -> Self {
        self.inner = self.inner.add_filter(name, extensions);
        self
    }
    pub fn set_directory(mut self, directory: impl AsRef<Path>) -> Self {
        self.inner = self.inner.set_directory(directory);
        self
    }
    pub fn set_file_name(mut self, name: impl Into<String>) -> Self {
        self.inner = self.inner.set_file_name(name);
        self
    }
    pub fn pick_file(self) -> Option<PathBuf> {
        self.inner.pick_file()
    }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        self.inner.pick_files()
    }
    pub fn pick_folder(self) -> Option<PathBuf> {
        self.inner.pick_folder()
    }
    pub fn save_file(self) -> Option<PathBuf> {
        self.inner.save_file()
    }
}

#[cfg(target_os = "android")]
const KIND_FOLDER: i32 = 0;
#[cfg(target_os = "android")]
const KIND_FILE: i32 = 1;
#[cfg(target_os = "android")]
const KIND_FILES: i32 = 2;
#[cfg(target_os = "android")]
const KIND_SAVE: i32 = 3;

#[cfg(target_os = "android")]
#[derive(Clone, Default)]
pub struct FileDialog {
    title: Option<String>,
    file_name: Option<String>,
    directory: Option<PathBuf>,
}

#[cfg(target_os = "android")]
struct PendingResult {
    paths: Vec<PathBuf>,
    error: Option<String>,
}

#[cfg(target_os = "android")]
static ANDROID_PENDING: std::sync::Mutex<Option<std::sync::mpsc::Sender<PendingResult>>> =
    std::sync::Mutex::new(None);

/// Called from the Android JNI callback with the picker result.
#[cfg(target_os = "android")]
pub fn deliver_android_picker_result(kind: i32, paths: Vec<PathBuf>, error: Option<String>) {
    let sender = ANDROID_PENDING.lock().ok().and_then(|mut guard| guard.take());
    match sender {
        Some(sender) => {
            let _ = sender.send(PendingResult { paths, error });
        }
        None => eprintln!("VokalEdit: Android picker result with no listener (kind {kind})"),
    }
}

#[cfg(target_os = "android")]
pub type AndroidPickerLauncher = fn(i32, &str) -> Result<(), String>;

#[cfg(target_os = "android")]
static ANDROID_LAUNCHER: std::sync::Mutex<Option<AndroidPickerLauncher>> = std::sync::Mutex::new(None);

/// Installs the Android-crate JNI launcher at startup.
#[cfg(target_os = "android")]
pub fn set_android_picker_launcher(launcher: AndroidPickerLauncher) {
    if let Ok(mut guard) = ANDROID_LAUNCHER.lock() {
        *guard = Some(launcher);
    }
}

#[cfg(target_os = "android")]
fn android_pick(kind: i32, file_name: &str) -> Option<Vec<PathBuf>> {
    use std::sync::mpsc;
    use std::time::Duration;
    let launcher = ANDROID_LAUNCHER.lock().ok().and_then(|guard| *guard)?;
    let (sender, receiver) = mpsc::channel();
    {
        let mut guard = ANDROID_PENDING.lock().ok()?;
        if guard.is_some() {
            eprintln!("VokalEdit: An Android file picker is already open");
            return None;
        }
        *guard = Some(sender);
    }
    if let Err(error) = launcher(kind, file_name) {
        eprintln!("VokalEdit: Cannot start Android picker: {error}");
        deliver_android_picker_result(kind, Vec::new(), Some(error));
    }
    match receiver.recv_timeout(Duration::from_secs(900)) {
        Ok(result) => {
            if let Some(error) = result.error {
                eprintln!("VokalEdit: Android picker failed: {error}");
                None
            } else if result.paths.is_empty() {
                None
            } else {
                Some(result.paths)
            }
        }
        Err(_) => {
            if let Ok(mut guard) = ANDROID_PENDING.lock() {
                guard.take();
            }
            eprintln!("VokalEdit: Timed out waiting for the Android file picker");
            None
        }
    }
}

#[cfg(target_os = "android")]
impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
    pub fn add_filter(self, _name: &str, _extensions: &[&str]) -> Self {
        self
    }
    pub fn set_directory(mut self, directory: impl AsRef<Path>) -> Self {
        self.directory = Some(directory.as_ref().to_path_buf());
        self
    }
    pub fn set_file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = Some(name.into());
        self
    }
    pub fn pick_file(self) -> Option<PathBuf> {
        android_pick(KIND_FILE, "").and_then(|paths| paths.into_iter().next())
    }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        android_pick(KIND_FILES, "")
    }
    pub fn pick_folder(self) -> Option<PathBuf> {
        android_pick(KIND_FOLDER, "").and_then(|paths| paths.into_iter().next())
    }
    pub fn save_file(self) -> Option<PathBuf> {
        let name = self.file_name.unwrap_or_else(|| "untitled.rvp".into());
        android_pick(KIND_SAVE, &name).and_then(|paths| paths.into_iter().next())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MessageButtons {
    #[default]
    Ok,
    YesNo,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MessageDialogResult {
    Ok,
    Yes,
    #[default]
    No,
    Cancel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MessageLevel {
    #[default]
    Info,
    Warning,
    Error,
}

#[cfg(not(target_os = "android"))]
pub struct MessageDialog {
    inner: rfd::MessageDialog,
}

#[cfg(not(target_os = "android"))]
impl MessageDialog {
    pub fn new() -> Self {
        Self { inner: rfd::MessageDialog::new() }
    }
    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.inner = self.inner.set_title(title);
        self
    }
    pub fn set_description(mut self, description: impl Into<String>) -> Self {
        self.inner = self.inner.set_description(description);
        self
    }
    pub fn set_buttons(mut self, buttons: MessageButtons) -> Self {
        self.inner = self.inner.set_buttons(match buttons {
            MessageButtons::Ok => rfd::MessageButtons::Ok,
            MessageButtons::YesNo => rfd::MessageButtons::YesNo,
        });
        self
    }
    pub fn set_level(mut self, level: MessageLevel) -> Self {
        self.inner = self.inner.set_level(match level {
            MessageLevel::Info => rfd::MessageLevel::Info,
            MessageLevel::Warning => rfd::MessageLevel::Warning,
            MessageLevel::Error => rfd::MessageLevel::Error,
        });
        self
    }
    pub fn show(self) -> MessageDialogResult {
        match self.inner.show() {
            rfd::MessageDialogResult::Ok => MessageDialogResult::Ok,
            rfd::MessageDialogResult::Yes => MessageDialogResult::Yes,
            rfd::MessageDialogResult::No => MessageDialogResult::No,
            rfd::MessageDialogResult::Cancel => MessageDialogResult::Cancel,
            _ => MessageDialogResult::No,
        }
    }
}

#[cfg(target_os = "android")]
pub struct MessageDialog;

#[cfg(target_os = "android")]
impl MessageDialog {
    pub fn new() -> Self {
        Self
    }
    pub fn set_title(self, _title: impl Into<String>) -> Self {
        self
    }
    pub fn set_description(self, _description: impl Into<String>) -> Self {
        self
    }
    pub fn set_buttons(self, _buttons: MessageButtons) -> Self {
        self
    }
    pub fn set_level(self, _level: MessageLevel) -> Self {
        self
    }
    pub fn show(self) -> MessageDialogResult {
        MessageDialogResult::Yes
    }
}
