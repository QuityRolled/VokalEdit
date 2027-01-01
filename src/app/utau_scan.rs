use super::App;
use crate::synthesis::voice::scan::{
    self, UtauBankRecord, UtauScanJob, UtauScanProgress, UtauScanResult,
};
use std::{path::Path, path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, thread};

impl App {
    pub fn utau_scan_progress(&self) -> Option<UtauScanProgress> {
        let job = self.utau_scan.as_ref()?;
        job.progress.lock().ok().map(|progress| progress.clone())
    }

    pub fn start_utau_scan(&mut self, root: PathBuf, add_folder: bool) {
        self.start_utau_scan_roots(vec![root.clone()], add_folder.then_some(root));
    }

    fn start_utau_scan_roots(&mut self, roots: Vec<PathBuf>, adding_folder: Option<PathBuf>) {
        if self.utau_scan.is_some() || roots.is_empty() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(UtauScanProgress::default()));
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let context = self.context.clone();
        let thread_cancel = Arc::clone(&cancel);
        let thread_progress = Arc::clone(&progress);
        let thread_roots = roots.clone();
        let spawned = thread::Builder::new()
            .name("utau-bank-scan".into())
            .spawn(move || {
                let result = scan::scan_to_records(&thread_roots, &thread_cancel, &mut |current| {
                    if let Ok(mut guard) = thread_progress.lock() {
                        *guard = current.clone();
                    }
                    context.request_repaint();
                });
                let _ = sender.send(result);
                context.request_repaint();
            });
        match spawned {
            Ok(_) => {
                self.utau_scan = Some(UtauScanJob {
                    roots,
                    cancel,
                    progress,
                    receiver,
                    adding_folder,
                });
            }
            Err(_) => {
                self.status = crate::i18n::t("UTAU scan could not start.").into();
            }
        }
    }

    pub fn rescan_utau_banks(&mut self) {
        if self.utau_scan.is_some() {
            return;
        }
        let settings = &self.synthesis.library.settings;
        let roots = if settings.utau_scan_folders.is_empty() {
            settings.utau_banks.iter().map(|bank| bank.path.clone()).collect()
        } else {
            settings.utau_scan_folders.clone()
        };
        self.start_utau_scan_roots(roots, None);
    }

    pub fn cancel_utau_scan(&mut self) {
        if let Some(job) = &self.utau_scan {
            job.cancel.store(true, Ordering::Release);
        }
    }

    pub fn poll_utau_scan(&mut self) {
        let Some(job) = &self.utau_scan else {
            return;
        };
        let result: Option<Result<UtauScanResult, std::sync::mpsc::TryRecvError>> =
            match job.receiver.try_recv() {
                Ok(result) => Some(Ok(result)),
                Err(error @ std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(error)),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            };
        let Some(result) = result else {
            return;
        };
        let job = self.utau_scan.take().expect("scan job exists");
        let result = match result {
            Ok(result) => result,
            Err(_) => {
                self.status = crate::i18n::t("UTAU scan could not start.").into();
                return;
            }
        };
        if result.cancelled {
            self.status = crate::i18n::t("UTAU scan cancelled.").into();
            return;
        }
        let mut banks = self.synthesis.library.settings.utau_banks.clone();
        let mut folders = self.synthesis.library.settings.utau_scan_folders.clone();
        if let Some(folder) = &job.adding_folder {
            scan::add_scan_folder(&mut folders, folder);
        }
        for root in &job.roots {
            let root_key = scan::canonical_key(root);
            banks.retain(|bank| !scan::canonical_key(&bank.path).starts_with(&root_key));
        }
        scan::merge_bank_records(&mut banks, &result.banks);
        self.synthesis.set_utau_banks(banks, folders);
        self.status = crate::lformat!(
            "UTAU scan finished: {} banks, {} skipped",
            result.banks.len(),
            result.skipped
        );
    }

    pub fn rescan_utau_bank(&mut self, path: &Path) {
        match scan::load_bank_record(path) {
            Ok(updated) => {
                let mut banks = self.synthesis.library.settings.utau_banks.clone();
                if let Some(current) = banks.iter_mut().find(|bank| scan::same_path(&bank.path, path)) {
                    *current = updated;
                    let folders = self.synthesis.library.settings.utau_scan_folders.clone();
                    self.synthesis.set_utau_banks(banks, folders);
                }
            }
            Err(error) => {
                self.status = crate::lformat!("Could not rescan UTAU bank: {}", error);
            }
        }
    }

    pub fn remove_utau_bank(&mut self, path: &Path) {
        let banks: Vec<UtauBankRecord> = self
            .synthesis
            .library
            .settings
            .utau_banks
            .iter()
            .filter(|bank| !scan::same_path(&bank.path, path))
            .cloned()
            .collect();
        if banks.len() == self.synthesis.library.settings.utau_banks.len() {
            return;
        }
        let folders = self.synthesis.library.settings.utau_scan_folders.clone();
        self.synthesis.set_utau_banks(banks, folders);
    }

    pub(super) fn prepare_restore_remembered_utau(&mut self) {
        self.restore_remembered_utau = true;
        self.poll_restore_remembered_utau();
    }

    pub(super) fn poll_restore_remembered_utau(&mut self) {
        if !self.restore_remembered_utau || self.synthesis.library.is_scanning() {
            return;
        }
        if self.project_has_explicit_voice() {
            self.restore_remembered_utau = false;
            return;
        }
        let Some(selection) = self.synthesis.library.settings.selected_voice.clone() else {
            self.restore_remembered_utau = false;
            return;
        };
        let loadable_utau = self
            .synthesis
            .library
            .entry(&selection)
            .is_some_and(|entry| {
                entry.family == Some(crate::synthesis::voice::VoiceFamily::Utau)
                    && entry.availability.is_loadable()
            });
        if !loadable_utau {
            self.restore_remembered_utau = false;
            return;
        }
        self.restore_remembered_utau = false;
        self.load_voice_product(selection);
    }

    pub(super) fn on_project_loaded_utau(&mut self) {
        self.restore_remembered_utau = false;
        if let Some(selection) = self.voice_selection() {
            let directory = self
                .synthesis
                .library
                .entry(&selection)
                .filter(|entry| entry.family == Some(crate::synthesis::voice::VoiceFamily::Utau))
                .map(|entry| entry.directory.clone());
            if let Some(directory) = directory {
                self.editor.set_utau_bank_path(Some(&directory));
                self.synthesis.remember_selected_voice(Some(selection));
                return;
            }
        }
        if !self.project_has_explicit_voice() {
            self.prepare_restore_remembered_utau();
        }
    }

    fn project_has_explicit_voice(&self) -> bool {
        self.editor
            .project
            .tracks
            .iter()
            .filter(|track| !track.is_instrument() && !track.is_instrumental())
            .flat_map(|track| track.references())
            .any(|reference| {
                ["name", "id"].iter().any(|key| {
                    reference
                        .database
                        .get(key)
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|value| !value.is_empty())
                })
            })
    }
}
