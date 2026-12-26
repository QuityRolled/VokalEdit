use super::*;
use serde::{Deserialize, Serialize};
use std::sync::{atomic::{AtomicU64, Ordering}, Mutex, OnceLock};

enum Event {
    Progress { downloaded: u64, total: u64 },
    Done(Result<Done, String>),
}

enum Done {
    UpToDate { latest: String },
    Available { version: String, writable: bool },
    Ready { version: String, archive: PathBuf },
    Skipped,
}

pub struct State {
    phase: Phase,
    rx: Option<Receiver<Event>>,
    manual: bool,
    auto_started: bool,
    started_at: Option<Instant>,
    work_root: Option<PathBuf>,
    target: Option<PathBuf>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            rx: None,
            manual: false,
            auto_started: false,
            started_at: None,
            work_root: None,
            target: None,
        }
    }
}

impl State {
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
        self.start(true, auto_update);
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
                    if let Phase::Downloading { version, .. } = &self.phase {
                        self.phase = Phase::Downloading {
                            version: version.clone(),
                            downloaded,
                            total,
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

    fn start(&mut self, manual: bool, allow_download: bool) {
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
        let work_root = std::env::temp_dir().join("VokalEdit-update").join(stamp);
        if let Err(error) = fs::create_dir_all(&work_root) {
            if manual {
                self.phase = Phase::Error(error.to_string());
            }
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.manual = manual;
        self.work_root = Some(work_root.clone());
        self.target = Some(target.clone());
        self.phase = Phase::Checking;
        let current = env!("CARGO_PKG_VERSION").to_owned();
        let platform = Platform::current();
        thread::Builder::new()
            .name("vokaledit-updater".into())
            .spawn(move || {
                let client = CurlClient;
                let result = perform_update_check(
                    &client,
                    &current,
                    platform,
                    &work_root,
                    allow_download,
                    &target,
                    &mut |downloaded, total| {
                        let _ = tx.send(Event::Progress { downloaded, total });
                    },
                );
                let done = match result {
                    Ok(CheckOutcome::UpToDate { latest }) => Ok(Done::UpToDate { latest }),
                    Ok(CheckOutcome::Skipped) => Ok(Done::Skipped),
                    Ok(CheckOutcome::Available {
                        version,
                        writable: _,
                        downloaded: Some(downloaded),
                    }) => Ok(Done::Ready {
                        version,
                        archive: downloaded.archive,
                    }),
                    Ok(CheckOutcome::Available {
                        version,
                        writable,
                        downloaded: None,
                    }) => Ok(Done::Available { version, writable }),
                    Err(error) => Err(error),
                };
                let _ = tx.send(Event::Done(done));
            })
            .ok();
    }

    fn handle_done(&mut self, result: Result<Done, String>) {
        let manual = self.manual;
        let work_root = self.work_root.take();
        let target = self.target.take();
        match result {
            Ok(Done::UpToDate { latest }) => {
                crate::logging::log("updater", &format!("up to date (latest v{latest})"));
                self.phase = Phase::UpToDate { latest };
                if let Some(root) = work_root {
                    let _ = fs::remove_dir_all(root);
                }
            }
            Ok(Done::Skipped) => {
                crate::logging::log("updater", "latest release has no usable asset; skipped");
                self.phase = Phase::Idle;
                if let Some(root) = work_root {
                    let _ = fs::remove_dir_all(root);
                }
            }
            Ok(Done::Available { version, writable }) => {
                crate::logging::log(
                    "updater",
                    &format!("update v{version} available (writable={writable})"),
                );
                self.phase = Phase::Available { version, writable };
                if let Some(root) = work_root {
                    let _ = fs::remove_dir_all(root);
                }
            }
            Ok(Done::Ready { version, archive }) => {
                let root = archive.parent().map(Path::to_path_buf).or(work_root);
                let launched = target
                    .as_deref()
                    .zip(root.as_deref())
                    .ok_or_else(|| "missing update paths".to_string())
                    .and_then(|(target, root)| super::apply::spawn_apply_update(root, target));
                match launched {
                    Ok(()) => {
                        crate::logging::log(
                            "updater",
                            &format!("update v{version} downloaded; helper will apply it after exit"),
                        );
                        self.phase = Phase::Ready { version };
                    }
                    Err(error) => {
                        crate::logging::log("updater", &format!("could not start update helper: {error}"));
                        if let Some(root) = root {
                            let _ = fs::remove_dir_all(root);
                        }
                        if manual {
                            self.phase = Phase::Error(error);
                        } else {
                            self.phase = Phase::Idle;
                        }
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

/// Current phase and busy flag for the Settings UI.
pub fn current() -> (Phase, bool) {
    let state = state().lock().unwrap_or_else(|error| error.into_inner());
    (state.phase.clone(), state.busy())
}

/// Starts a background check. Safe to call from the UI thread.
pub fn request_check(auto_update: bool) {
    let started = {
        let mut state = state().lock().unwrap_or_else(|error| error.into_inner());
        if matches!(state.phase, Phase::Ready { .. }) || state.busy() {
            false
        } else {
            state.start(true, auto_update);
            true
        }
    };
    if !started {
        return;
    }
    thread::spawn(|| loop {
        thread::sleep(Duration::from_millis(100));
        let mut state = state().lock().unwrap_or_else(|error| error.into_inner());
        state.tick(false, false);
        if !state.busy() {
            break;
        }
    });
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

