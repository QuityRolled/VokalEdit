use super::App;
pub(crate) use crate::synthesis::voice::utau_install::DuplicateChoice;
use crate::synthesis::voice::{
    scan,
    utau_install::{self, BankInstallOutcome, BankZipPlan, UtauInstallProgress},
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

pub(crate) struct UtauInstallJob {
    pub cancel: Arc<AtomicBool>,
    pub progress: Arc<Mutex<UtauInstallProgress>>,
    pub receiver: mpsc::Receiver<Result<BankInstallOutcome, String>>,
}

pub(crate) struct UtauInstallPrompt {
    pub plan: BankZipPlan,
    pub destination: PathBuf,
}

impl App {
    pub fn installing_utau_bank(&self) -> bool {
        self.utau_install.is_some()
    }

    pub fn utau_install_progress(&self) -> Option<UtauInstallProgress> {
        let job = self.utau_install.as_ref()?;
        job.progress.lock().ok().map(|progress| *progress)
    }

    /// Ask for a ZIP file and start (or prompt for duplicates before) the install.
    pub fn pick_utau_zip(&mut self) {
        if self.utau_scan.is_some() || self.utau_install.is_some() {
            return;
        }
        let Some(path) = crate::platform::dialogs::FileDialog::new()
            .set_title(crate::i18n::t("Install UTAU bank from ZIP"))
            .add_filter(crate::i18n::t("ZIP archive"), &["zip", "rar", "uar"])
            .pick_file()
        else {
            return;
        };
        self.begin_utau_zip_install(path);
    }

    pub fn begin_utau_zip_install(&mut self, path: PathBuf) {
        let plan = match utau_install::inspect_zip(&path) {
            Ok(plan) => plan,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let destination = match self.synthesis.library.settings.utau_install_destination() {
            Ok(destination) => destination,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        if utau_install::target_exists(&destination, &plan.folder_name) {
            self.utau_install_prompt = Some(UtauInstallPrompt { plan, destination });
            return;
        }
        self.start_utau_install_job(plan, destination, DuplicateChoice::Overwrite);
    }

    pub fn resolve_utau_install_prompt(&mut self, choice: DuplicateChoice) {
        let Some(prompt) = self.utau_install_prompt.take() else {
            return;
        };
        if choice == DuplicateChoice::Cancel {
            return;
        }
        self.start_utau_install_job(prompt.plan, prompt.destination, choice);
    }

    fn start_utau_install_job(
        &mut self,
        plan: BankZipPlan,
        destination: PathBuf,
        choice: DuplicateChoice,
    ) {
        if self.utau_install.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(UtauInstallProgress::default()));
        let (sender, receiver) = mpsc::sync_channel(1);
        let context = self.context.clone();
        let thread_cancel = Arc::clone(&cancel);
        let thread_progress = Arc::clone(&progress);
        let spawned = thread::Builder::new()
            .name("utau-bank-install".into())
            .spawn(move || {
                let result = utau_install::extract_zip_bank(
                    &plan,
                    &destination,
                    choice,
                    &thread_cancel,
                    &mut |current| {
                        if let Ok(mut guard) = thread_progress.lock() {
                            *guard = current;
                        }
                        context.request_repaint();
                    },
                );
                let _ = sender.send(result);
                context.request_repaint();
            });
        match spawned {
            Ok(_) => {
                self.utau_install = Some(UtauInstallJob {
                    cancel,
                    progress,
                    receiver,
                });
            }
            Err(_) => {
                self.status = crate::i18n::t("UTAU bank installation could not start.").into();
            }
        }
    }

    pub fn cancel_utau_install(&mut self) {
        if let Some(job) = &self.utau_install {
            job.cancel.store(true, Ordering::Release);
        }
    }

    pub fn poll_utau_install(&mut self) {
        let Some(job) = &self.utau_install else {
            return;
        };
        let result = match job.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.utau_install = None;
                self.error = Some(crate::lformat!("UTAU bank installation failed: worker stopped."));
                return;
            }
        };
        self.utau_install = None;
        match result {
            Ok(BankInstallOutcome::Installed(record)) => {
                let mut banks = self.synthesis.library.settings.utau_banks.clone();
                scan::merge_bank_records(&mut banks, std::slice::from_ref(&record));
                let folders = self.synthesis.library.settings.utau_scan_folders.clone();
                self.synthesis.set_utau_banks(banks, folders);
                self.status = crate::lformat!(
                    "UTAU bank installed: {} ({}, {} aliases)",
                    record.name,
                    record.bank_type.label(),
                    record.alias_count
                );
            }
            Ok(BankInstallOutcome::Cancelled) => {
                self.status = crate::i18n::t("UTAU bank installation cancelled.").into();
            }
            Err(error) => {
                self.error = Some(error);
            }
        }
    }

    pub(crate) fn utau_install_destination_label(&self) -> (String, bool) {
        let settings = &self.synthesis.library.settings;
        if let Some(path) = settings.utau_install_folder.as_ref() {
            (path.display().to_string(), true)
        } else if let Some(path) = settings.utau_scan_folders.first() {
            (path.display().to_string(), false)
        } else {
            (
                crate::i18n::t("Default library folder").to_owned(),
                false,
            )
        }
    }

    pub(crate) fn utau_install_prompt_paths(&self) -> Option<(String, String)> {
        let prompt = self.utau_install_prompt.as_ref()?;
        Some((
            prompt.plan.folder_name.clone(),
            prompt.destination.display().to_string(),
        ))
    }

    pub(crate) fn set_utau_install_folder(&mut self, path: Option<PathBuf>) {
        self.synthesis.set_utau_install_folder(path);
    }

    pub(crate) fn pick_utau_install_folder(&mut self) {
        let start = self
            .synthesis
            .library
            .settings
            .utau_install_folder
            .clone()
            .or_else(|| self.synthesis.library.settings.utau_scan_folders.first().cloned());
        let dialog = crate::platform::dialogs::FileDialog::new()
            .set_title(crate::i18n::t("UTAU install folder"));
        let dialog = match start.as_deref() {
            Some(path) => dialog.set_directory(path),
            None => dialog,
        };
        if let Some(path) = dialog.pick_folder() {
            self.set_utau_install_folder(Some(path));
        }
    }
}
