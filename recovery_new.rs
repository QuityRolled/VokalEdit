use super::App;
use crate::ui;
use eframe::egui::Context;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Snapshot interval for the configurable autosave setting; `None` when autosave is off.
pub fn autosave_interval(minutes: u32) -> Option<Duration> {
    match minutes {
        0 => None,
        minutes => Some(Duration::from_secs(u64::from(minutes) * 60)),
    }
}

/// File name of the recovery snapshot for one session.
pub fn snapshot_file_name(session_id: &str) -> String {
    format!("recovery-{session_id}.rvp")
}

const LOCK_FILE: &str = "session.lock";
const SNAPSHOT_PREFIX: &str = "recovery-";
const SNAPSHOT_EXTENSION: &str = "rvp";

pub struct RecoveryState {
    session_id: String,
    active_file: Option<PathBuf>,
    last_revision: u64,
    last_check: Instant,
    standalone: bool,
    /// Snapshot found at startup that was left by an unclean exit.
    pending_restore: Option<PathBuf>,
}

impl Default for RecoveryState {
    fn default() -> Self {
        Self {
            session_id: uuid::Uuid::new_v4().to_string(),
            active_file: None,
            last_revision: 0,
            last_check: Instant::now(),
            standalone: false,
            pending_restore: None,
        }
    }
}

fn is_snapshot(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(SNAPSHOT_PREFIX) && name.ends_with(&format!(".{SNAPSHOT_EXTENSION}")))
}

fn newest_snapshot(directory: &Path) -> Option<PathBuf> {
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(directory).ok()?.flatten() {
        let path = entry.path();
        if !is_snapshot(&path) {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        if newest.as_ref().is_none_or(|(time, _)| modified > *time) {
            newest = Some((modified, path));
        }
    }
    newest.map(|(_, path)| path)
}

fn remove_snapshots(directory: &Path) {
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_snapshot(&path) {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl RecoveryState {
    pub fn directory() -> Result<PathBuf, String> {
        rynthvx::platform::config_directory().map(|dir| dir.join("recovery"))
    }

    /// Sets up recovery for this session. A leftover session lock means the last run
    /// closed uncleanly, so its newest snapshot is offered for restore on startup.
    pub fn start(standalone: bool) -> Self {
        let mut state = Self { standalone, ..Self::default() };
        if !standalone {
            return state;
        }
        let Ok(directory) = Self::directory() else { return state };
        if std::fs::create_dir_all(&directory).is_err() {
            return state;
        }
        let lock = directory.join(LOCK_FILE);
        if lock.exists() {
            state.pending_restore = newest_snapshot(&directory);
        } else {
            remove_snapshots(&directory);
        }
        let _ = std::fs::write(&lock, format!("{}\n{}", state.session_id, std::process::id()));
        state
    }

    /// Removes the session lock so the next start knows this exit was clean.
    pub fn mark_clean_exit(&mut self) {
        if !self.standalone {
            return;
        }
        if let Ok(directory) = Self::directory() {
            let _ = std::fs::remove_file(directory.join(LOCK_FILE));
        }
    }

    pub fn clear(&mut self) {
        if let Some(path) = self.active_file.take() {
            let _ = std::fs::remove_file(path);
        }
        self.last_revision = 0;
    }

    fn snapshot_path(&self) -> Result<PathBuf, String> {
        Self::directory().map(|dir| dir.join(snapshot_file_name(&self.session_id)))
    }
}

impl App {
    /// Creates (if needed) and opens the auto-recovery directory in the system file manager.
    pub fn open_recovery_folder(&mut self) {
        let result = RecoveryState::directory().and_then(|path| {
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            let command = if cfg!(windows) {
                "explorer.exe"
            } else if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            };
            std::process::Command::new(command)
                .arg(path)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(())
        });
        if let Err(error) = result {
            self.error = Some(error);
        }
    }

    /// Captures the current window geometry into preferences so it survives a restart.
    pub(super) fn capture_window_state(&mut self, ctx: &Context) {
        if self.host.is_plugin() {
            return;
        }
        let (inner_rect, outer_rect, maximized, monitor_size) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.inner_rect,
                viewport.outer_rect,
                viewport.maximized,
                viewport.monitor_size,
            )
        });
        let window = &mut self.preferences.window;
        if let Some(maximized) = maximized {
            window.maximized = maximized;
        }
        if maximized != Some(true) {
            if let Some(inner) = inner_rect
                && inner.width() > 0.0
                && inner.height() > 0.0
            {
                window.inner_size = Some([inner.width().round(), inner.height().round()]);
            }
            if let Some(outer) = outer_rect {
                window.position = Some([outer.min.x.round(), outer.min.y.round()]);
            }
        }
        if let Some(monitor) = monitor_size
            && monitor.x > 0.0
            && monitor.y > 0.0
        {
            window.monitor_size = Some([monitor.x.round(), monitor.y.round()]);
        }
    }

    /// Offers to restore a recovery snapshot left behind by an unclean exit.
    pub(super) fn recovery_prompt(&mut self, ctx: &Context) {
        let Some(path) = self.recovery.pending_restore.clone() else { return };
        let message = crate::lformat!(
            "VokalEdit closed without saving the last project. Restore the autosaved copy from {}?",
            path.display()
        );
        match ui::prompt::confirm(
            ctx,
            "restore-recovery",
            crate::i18n::t("Restore Autosaved Project"),
            &message,
            crate::i18n::t("Discard"),
            crate::i18n::t("Restore"),
            false,
        ) {
            Some(true) => {
                self.recovery.pending_restore = None;
                match crate::storage::load_with_meta(&path) {
                    Ok(loaded) => {
                        let _ = std::fs::remove_file(&path);
                        self.apply_loaded_project(loaded.project, None, false);
                        self.status = crate::i18n::t("Project restored from autosave").into();
                    }
                    Err(error) => {
                        self.error = Some(error);
                    }
                }
            }
            Some(false) => {
                self.recovery.pending_restore = None;
                let _ = std::fs::remove_file(&path);
            }
            None => {}
        }
    }

    /// Periodically writes an `.rvp` recovery snapshot for dirty sessions and removes it once clean.
    pub(super) fn poll_recovery(&mut self, ctx: &Context) {
        self.capture_window_state(ctx);
        if !self.editor.dirty() {
            self.recovery.clear();
            return;
        }
        let Some(interval) = autosave_interval(self.preferences.autosave_interval_minutes) else {
            return;
        };
        if self.editor.is_editing() || self.recovery.last_check.elapsed() < interval {
            return;
        }
        self.recovery.last_check = Instant::now();
        if self.recovery.active_file.is_some() && self.recovery.last_revision == self.editor.revision {
            return;
        }
        let Ok(path) = self.recovery.snapshot_path() else {
            return;
        };
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_err()
        {
            return;
        }
        let project = self.project_for_save();
        if crate::storage::save(&path, &project).is_ok() {
            self.recovery.active_file = Some(path);
            self.recovery.last_revision = self.editor.revision;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autosave_interval_maps_options_and_off() {
        assert_eq!(autosave_interval(0), None);
        assert_eq!(autosave_interval(5), Some(Duration::from_secs(300)));
        assert_eq!(autosave_interval(10), Some(Duration::from_secs(600)));
    }

    #[test]
    fn snapshot_names_are_unique_per_session() {
        let first = snapshot_file_name("abc");
        assert_eq!(first, "recovery-abc.rvp");
        assert!(first.starts_with(SNAPSHOT_PREFIX) && first.ends_with(&format!(".{SNAPSHOT_EXTENSION}")));
        assert!(is_snapshot(Path::new(&first)));
        assert!(!is_snapshot(Path::new("session.lock")));
        assert_ne!(first, snapshot_file_name("def"));
    }
}
