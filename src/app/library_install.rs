use super::App;
use eframe::egui::Context;
use rynthvx::synthesis::install::{self, InstallOptions, InstallProgress, Installed, VoicebankInspection};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

/// One finished install outcome shown in the library banner.
pub struct InstallOutcome {
    pub name: String,
    pub voice: bool,
    pub messages: Vec<String>,
}

/// A voicebank package with bundled neural models, waiting for the user's choice.
#[derive(Clone)]
pub struct ModelPrompt {
    pub path: PathBuf,
    pub inspection: VoicebankInspection,
}

enum InstallEvent {
    Progress(InstallProgress),
    Finished(Vec<Result<Installed, String>>),
}

/// Banks dropped onto the voice or instrument manager, or installed from the voicebank button,
/// installed on a background thread.
#[derive(Default)]
pub struct LibraryInstall {
    job: Option<Receiver<InstallEvent>>,
    pub progress: Option<InstallProgress>,
    /// Outcome of the last finished install, one line per installed item or failure.
    pub results: Vec<Result<InstallOutcome, String>>,
    /// The shared chooser dialog is open (package file or extracted folder).
    pub choose: bool,
    /// Bundled models were found; ask before extracting them into the common models folder.
    pub prompt: Option<ModelPrompt>,
}

impl LibraryInstall {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}

impl App {
    pub(super) fn install_library_files(&mut self, paths: Vec<PathBuf>, ctx: &Context) {
        self.start_library_install(paths, false, ctx);
    }

    /// Starts installing a picked voicebank. Bundled models are offered first.
    pub fn begin_voicebank_install(&mut self, path: PathBuf, ctx: &Context) {
        if self.library_install.busy() {
            return;
        }
        match install::inspect_voicebank(&path) {
            Ok(inspection) if !inspection.models.is_empty() => {
                self.library_install.results.clear();
                self.library_install.prompt = Some(ModelPrompt { path, inspection });
            }
            Ok(_) => self.start_library_install(vec![path], false, ctx),
            Err(error) => {
                self.library_install.results = vec![Err(error)];
            }
        }
    }

    pub fn confirm_voicebank_models(&mut self, extract: bool, ctx: &Context) {
        let Some(prompt) = self.library_install.prompt.take() else {
            return;
        };
        self.start_library_install(vec![prompt.path], extract, ctx);
    }

    fn start_library_install(&mut self, paths: Vec<PathBuf>, extract_models: bool, ctx: &Context) {
        if self.library_install.busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        let options = InstallOptions { extract_models };
        match std::thread::Builder::new().name("library-install".into()).spawn(move || {
            let progress_tx = tx.clone();
            let progress_wake = wake.clone();
            let mut send = move |progress: InstallProgress| {
                let _ = progress_tx.send(InstallEvent::Progress(progress));
                progress_wake.request_repaint();
            };
            let mut outcomes = Vec::new();
            for path in &paths {
                outcomes.extend(install::install_many(path, options, &mut send));
            }
            drop(send);
            let _ = tx.send(InstallEvent::Finished(outcomes));
            wake.request_repaint();
        }) {
            Ok(_) => {
                self.library_install.results.clear();
                self.library_install.progress = Some(InstallProgress {
                    fraction: 0.0,
                    label: crate::i18n::t("Installing…").to_owned(),
                });
                self.library_install.job = Some(rx);
            }
            Err(error) => self.library_install.results = vec![Err(error.to_string())],
        }
    }

    pub(super) fn poll_library_install(&mut self) {
        loop {
            let Some(job) = self.library_install.job.as_ref() else {
                return;
            };
            let event = match job.try_recv() {
                Ok(event) => event,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.library_install.job = None;
                    self.library_install.progress = None;
                    self.library_install.results = vec![Err("The install stopped unexpectedly.".into())];
                    return;
                }
            };
            match event {
                InstallEvent::Progress(progress) => {
                    self.library_install.progress = Some(progress);
                }
                InstallEvent::Finished(outcomes) => {
                    self.library_install.job = None;
                    self.library_install.progress = None;
                    let voices = outcomes.iter().flatten().any(|installed| installed.kind.is_voice());
                    let instruments = outcomes.iter().flatten().any(|installed| !installed.kind.is_voice());
                    self.library_install.results = outcomes
                        .into_iter()
                        .map(|outcome| {
                            outcome.map(|installed| InstallOutcome {
                                name: installed.name,
                                voice: installed.kind.is_voice(),
                                messages: installed.messages,
                            })
                        })
                        .collect();
                    if voices {
                        self.synthesis.rescan_voices();
                    }
                    if instruments {
                        self.synthesis.rescan_instruments();
                    }
                    return;
                }
            }
        }
    }
}
