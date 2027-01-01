use super::*;
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex, OnceLock,
};

enum Event {
    Progress { downloaded: u64, total: u64 },
    Done(Result<Done, String>),
}

enum Done {
    UpToDate { latest: String },
    Available {
        version: String,
        writable: bool,
        asset_name: String,
        asset_url: String,
        asset_size: u64,
        sums_url: String,
        notes: String,
    },
    Ready { version: String, archive: PathBuf },
    Skipped,
}

#[derive(Clone, Debug)]
struct PendingUpdate {
    version: String,
    writable: bool,
    asset_name: String,
    asset_url: String,
    asset_size: u64,
    sums_url: String,
}

pub(super) struct State {
    phase: Phase,
    rx: Option<Receiver<Event>>,
    manual: bool,
    auto_download: bool,
    auto_started: bool,
    started_at: Option<Instant>,
    work_root: Option<PathBuf>,
    target: Option<PathBuf>,
    pending: Option<PendingUpdate>,
    cancel: Option<Arc<AtomicBool>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            rx: None,
            manual: false,
            auto_download: false,
            auto_started: false,
            started_at: None,
            work_root: None,
            target: None,
            pending: None,
            cancel: None,
        }
    }
}

/// A manual check never downloads. Only an automatic check may download
/// without asking, and only while the automatic update setting is enabled.
pub(super) fn download_allowed_on_check(manual: bool, auto_update: bool) -> bool {
    !manual && auto_update
}

fn next_work_root() -> PathBuf {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let stamp = format!(
        "{}-{}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    std::env::temp_dir().join("VokalEdit-update").join(stamp)
}

impl State {
    #[allow(dead_code)]
    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }

    pub fn request_check(&mut self, auto_update: bool) {
        if matches!(self.phase, Phase::Ready { .. }) {
            return;
        }
        self.start(false, auto_update);
    }

    pub fn request_manual_check(&mut self) {
        if matches!(self.phase, Phase::Ready { .. }) {
            return;
        }
        self.start(true, false);
    }

    /// Called once per frame. Starts the delayed automatic check and collects
    /// background results without blocking the UI thread.
    pub fn tick(&mut self, auto_update: bool, allow_auto: bool) {
        if allow_auto && !self.auto_started && self.rx.is_none() {
            let start = *self.started_at.get_or_insert_with(Instant::now);
            if start.elapsed() >= Duration::from_secs(3) {
                self.auto_started = true;
                self.start(false, auto_update);
            }
        }
        let Some(rx) = self.rx.as_ref() else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(Event::Progress { downloaded, total }) => {
                    if let Phase::Downloading {
                        version,
                        asset_name,
                        started,
                        ..
                    } = &self.phase
                    {
                        self.phase = Phase::Downloading {
                            version: version.clone(),
                            asset_name: asset_name.clone(),
                            downloaded,
                            total,
                            started: *started,
                        };
                    }
                }
                Ok(Event::Done(result)) => {
                    self.rx = None;
                    self.handle_done(result);
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.rx = None;
                    self.handle_done(Err("updater stopped unexpectedly".into()));
                    break;
                }
            }
        }
    }

    fn start(&mut self, manual: bool, auto_update: bool) {
        if self.rx.is_some() {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            if manual {
                self.phase = Phase::Error("Cannot locate the running executable".into());
            }
            return;
        };
        let Some(target) = exe.parent().map(Path::to_path_buf) else {
            if manual {
                self.phase = Phase::Error("Cannot locate the install folder".into());
            }
            return;
        };
        let work_root = next_work_root();
        if let Err(error) = fs::create_dir_all(&work_root) {
            if manual {
                self.phase = Phase::Error(error.to_string());
            }
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.manual = manual;
        self.auto_download = download_allowed_on_check(manual, auto_update);
        self.pending = None;
        self.cancel = None;
        self.work_root = Some(work_root.clone());
        self.target = Some(target.clone());
        self.phase = Phase::Checking;
        let current = env!("CARGO_PKG_VERSION").to_owned();
        let platform = Platform::current();
        thread::Builder::new()
            .name("vokaledit-updater".into())
            .spawn(move || {
                let client = CurlClient;
                // Checks never download. Downloads start only in begin_download()
                // after the prompt is confirmed, or from an automatic check when
                // the automatic update setting is enabled.
                let result = perform_update_check(
                    &client,
                    &current,
                    platform,
                    &work_root,
                    false,
                    &target,
                    &mut |_, _| {},
                );
                let done = match result {
                    Ok(CheckOutcome::UpToDate { latest }) => Ok(Done::UpToDate { latest }),
                    Ok(CheckOutcome::Skipped) => Ok(Done::Skipped),
                    Ok(CheckOutcome::Available {
                        version,
                        writable,
                        asset_name,
                        asset_url,
                        asset_size,
                        sums_url,
                        notes,
                        ..
                    }) => Ok(Done::Available {
                        version,
                        writable,
                        asset_name,
                        asset_url,
                        asset_size,
                        sums_url,
                        notes,
                    }),
                    Err(error) => Err(error),
                };
                let _ = tx.send(Event::Done(done));
            })
            .ok();
    }

    /// Starts the verified download for the version that the last check found.
    /// This is the only path that starts a download after a manual check.
    fn begin_download(&mut self) {
        if self.rx.is_some() {
            return;
        }
        let Some(pending) = self.pending.clone() else {
            return;
        };
        if !pending.writable {
            self.phase = Phase::Error(
                "Install folder is not writable. Move VokalEdit to a folder you can write to, then try again."
                    .into(),
            );
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            self.phase = Phase::Error("Cannot locate the running executable".into());
            return;
        };
        let Some(target) = exe.parent().map(Path::to_path_buf) else {
            self.phase = Phase::Error("Cannot locate the install folder".into());
            return;
        };
        if !check_target_writable(&target) {
            self.phase = Phase::Error(
                "Install folder is not writable. Move VokalEdit to a folder you can write to, then try again."
                    .into(),
            );
            return;
        }
        let work_root = next_work_root();
        if let Err(error) = fs::create_dir_all(&work_root) {
            self.phase = Phase::Error(error.to_string());
            return;
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.rx = Some(rx);
        self.cancel = Some(Arc::clone(&cancel));
        self.work_root = Some(work_root.clone());
        self.target = Some(target);
        self.phase = Phase::Downloading {
            version: pending.version.clone(),
            asset_name: pending.asset_name.clone(),
            downloaded: 0,
            total: pending.asset_size,
            started: Instant::now(),
        };
        thread::Builder::new()
            .name("vokaledit-updater-download".into())
            .spawn(move || {
                let client = CurlClient;
                let result = download_and_verify(
                    &client,
                    &pending.asset_name,
                    &pending.asset_url,
                    pending.asset_size,
                    &pending.sums_url,
                    &work_root,
                    &mut |downloaded, total| {
                        let _ = tx.send(Event::Progress { downloaded, total });
                    },
                    &cancel,
                )
                .map(|archive| Done::Ready {
                    version: pending.version.clone(),
                    archive,
                });
                let _ = tx.send(Event::Done(result));
            })
            .ok();
    }

    fn handle_done(&mut self, result: Result<Done, String>) {
        let manual = self.manual;
        let work_root = self.work_root.take();
        let target = self.target.take();
        self.cancel = None;
        match result {
            Ok(Done::UpToDate { latest }) => {
                crate::logging::log("updater", &format!("up to date (latest v{latest})"));
                self.pending = None;
                self.phase = Phase::UpToDate { latest, manual };
                if let Some(root) = work_root {
                    let _ = fs::remove_dir_all(root);
                }
            }
            Ok(Done::Skipped) => {
                crate::logging::log("updater", "latest release has no usable asset; skipped");
                self.pending = None;
                self.phase = Phase::Idle;
                if let Some(root) = work_root {
                    let _ = fs::remove_dir_all(root);
                }
            }
            Ok(Done::Available {
                version,
                writable,
                asset_name,
                asset_url,
                asset_size,
                sums_url,
                notes,
            }) => {
                crate::logging::log(
                    "updater",
                    &format!("update v{version} available (writable={writable})"),
                );
                self.pending = writable.then(|| PendingUpdate {
                    version: version.clone(),
                    writable,
                    asset_name: asset_name.clone(),
                    asset_url,
                    asset_size,
                    sums_url,
                });
                self.phase = Phase::Available {
                    version,
                    writable,
                    asset_name,
                    asset_size,
                    notes,
                };
                if let Some(root) = work_root {
                    let _ = fs::remove_dir_all(root);
                }
                // Automatic startup checks keep the existing silent download
                // behaviour while the automatic update setting is enabled.
                // Manual checks always stop at the confirmation prompt.
                if !manual && self.auto_download && writable {
                    self.begin_download();
                }
            }
            Ok(Done::Ready { version, archive }) => {
                let root = archive.parent().map(Path::to_path_buf).or(work_root);
                match (target, root) {
                    (Some(target), Some(root)) => {
                        crate::logging::log(
                            "updater",
                            &format!("update v{version} downloaded; waiting for restart"),
                        );
                        self.work_root = Some(root);
                        self.target = Some(target);
                        self.phase = Phase::Ready { version };
                    }
                    (_, root) => {
                        if let Some(root) = root {
                            let _ = fs::remove_dir_all(root);
                        }
                        let error = "missing update paths".to_string();
                        crate::logging::log("updater", &format!("could not prepare update helper: {error}"));
                        self.phase = if manual {
                            Phase::Error(error)
                        } else {
                            Phase::Idle
                        };
                    }
                }
            }
            Err(error) => {
                crate::logging::log("updater", &format!("update check failed: {error}"));
                if let Some(root) = work_root {
                    let _ = fs::remove_dir_all(root);
                }
                self.phase = if manual {
                    Phase::Error(error)
                } else {
                    Phase::Idle
                };
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct UpdateSettings {
    pub(super) auto_update: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self { auto_update: true }
    }
}

pub(super) fn load_update_settings(path: &Path) -> UpdateSettings {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(super) fn save_update_settings(path: &Path, settings: &UpdateSettings) -> Result<(), String> {
    crate::settings_store::save(path, settings)
}

pub fn auto_update_enabled() -> bool {
    crate::settings_store::path("updater.json")
        .map(|path| load_update_settings(&path).auto_update)
        .unwrap_or(true)
}

pub fn set_auto_update(enabled: bool) -> Result<(), String> {
    let path = crate::settings_store::path("updater.json")?;
    save_update_settings(&path, &UpdateSettings { auto_update: enabled })
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::default()))
}

fn spawn_poller() {
    thread::Builder::new()
        .name("vokaledit-update-poller".into())
        .spawn(|| loop {
            thread::sleep(Duration::from_millis(100));
            let mut state = state().lock().unwrap_or_else(|error| error.into_inner());
            state.tick(false, false);
            if !state.busy() {
                break;
            }
        })
        .ok();
}

/// Current phase and busy flag for the Settings UI.
pub fn current() -> (Phase, bool) {
    let state = state().lock().unwrap_or_else(|error| error.into_inner());
    (state.phase.clone(), state.busy())
}

/// Starts a background automatic check. Safe to call from the UI thread.
/// New versions download without a prompt only when `auto_update` is enabled.
pub fn request_check(auto_update: bool) {
    let started = {
        let mut state = state().lock().unwrap_or_else(|error| error.into_inner());
        if matches!(state.phase, Phase::Ready { .. }) || state.busy() {
            false
        } else {
            state.request_check(auto_update);
            true
        }
    };
    if started {
        spawn_poller();
    }
}

/// Manual "Check for Updates": checks only and never downloads before the user
/// confirms the update prompt with "Update now".
pub fn request_manual_check() {
    let started = {
        let mut state = state().lock().unwrap_or_else(|error| error.into_inner());
        if matches!(state.phase, Phase::Ready { .. }) || state.busy() {
            false
        } else {
            state.request_manual_check();
            true
        }
    };
    if started {
        spawn_poller();
    }
}

/// Starts the download after the user pressed "Update now".
pub fn start_download() {
    let started = {
        let mut state = state().lock().unwrap_or_else(|error| error.into_inner());
        if state.busy() {
            false
        } else if matches!(state.phase, Phase::Available { writable: true, .. })
            && state.pending.is_some()
        {
            state.manual = true;
            state.begin_download();
            state.busy()
        } else {
            false
        }
    };
    if started {
        spawn_poller();
    }
}

/// Cancels an active download and closes the update window.
pub fn cancel_download() {
    let mut state = state().lock().unwrap_or_else(|error| error.into_inner());
    if !matches!(state.phase, Phase::Downloading { .. }) {
        return;
    }
    if let Some(cancel) = state.cancel.take() {
        cancel.store(true, Ordering::Relaxed);
    }
    state.rx = None;
    state.pending = None;
    if let Some(root) = state.work_root.take() {
        let _ = fs::remove_dir_all(root);
    }
    state.target = None;
    state.phase = Phase::Idle;
    crate::logging::log("updater", "update download cancelled");
}

/// Closes the prompt, ready, up-to-date or error window without changing the setting.
pub fn dismiss() {
    let mut state = state().lock().unwrap_or_else(|error| error.into_inner());
    if matches!(
        state.phase,
        Phase::Available { .. }
            | Phase::Ready { .. }
            | Phase::UpToDate { .. }
            | Phase::Error(_)
            | Phase::Idle
    ) {
        state.phase = Phase::Idle;
        state.pending = None;
        state.cancel = None;
        if let Some(root) = state.work_root.take() {
            let _ = fs::remove_dir_all(root);
        }
        state.target = None;
    }
}

/// Starts the helper that replaces the app files and relaunches VokalEdit.
/// Called only after the user confirms Restart and any unsaved-project prompt
/// has been resolved, so a cancelled save never closes the editor.
pub fn start_restart_apply() -> Result<(), String> {
    let mut state = state().lock().unwrap_or_else(|error| error.into_inner());
    if !matches!(state.phase, Phase::Ready { .. }) {
        return Err("Update is not ready to install".into());
    }
    let root = state.work_root.clone().ok_or_else(|| "missing update folder".to_string());
    let target = state.target.clone().ok_or_else(|| "missing install folder".to_string());
    let (root, target) = match (root, target) {
        (Ok(root), Ok(target)) => (root, target),
        (root, target) => {
            let error = root.err().or_else(|| target.err()).unwrap_or_else(|| "missing update paths".into());
            if let Some(path) = state.work_root.take() {
                let _ = fs::remove_dir_all(path);
            }
            state.target = None;
            state.phase = Phase::Error(error.clone());
            return Err(error);
        }
    };
    match super::apply::spawn_apply_update(&root, &target) {
        Ok(()) => {
            crate::logging::log("updater", "update helper started; closing editor for restart");
            Ok(())
        }
        Err(error) => {
            crate::logging::log("updater", &format!("could not start update helper: {error}"));
            if let Some(root) = state.work_root.take() {
                let _ = fs::remove_dir_all(root);
            }
            state.target = None;
            state.phase = Phase::Error(error.clone());
            Err(error)
        }
    }
}

/// Schedules the quiet startup check a few seconds after launch.
pub fn start_auto_check() {
    let _ = thread::Builder::new()
        .name("vokaledit-auto-update".into())
        .spawn(|| {
            thread::sleep(Duration::from_secs(3));
            request_check(auto_update_enabled());
        });
}
