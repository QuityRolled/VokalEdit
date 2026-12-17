//! Native file and message dialogs. Android has no desktop dialog backend, so
//! it falls back to the app's own storage folder instead.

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
#[derive(Clone, Default)]
pub struct FileDialog {
    file_name: Option<String>,
    directory: Option<PathBuf>,
}

#[cfg(target_os = "android")]
impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set_title(self, _title: impl Into<String>) -> Self {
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
        None
    }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        None
    }
    /// Android has no native folder dialog yet. Select the app storage folder.
    pub fn pick_folder(self) -> Option<PathBuf> {
        let folder = self
            .directory
            .clone()
            .filter(|path| path.is_dir())
            .or_else(crate::platform::android_storage_directory)?;
        let _ = std::fs::create_dir_all(&folder);
        Some(folder)
    }
    /// Save into the app storage folder. `save_file` never shows a chooser.
    pub fn save_file(self) -> Option<PathBuf> {
        let folder = self
            .directory
            .clone()
            .filter(|path| path.is_dir())
            .or_else(crate::platform::android_storage_directory)?;
        let _ = std::fs::create_dir_all(&folder);
        let name = self.file_name.unwrap_or_else(|| "untitled.rvp".into());
        Some(folder.join(name))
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
