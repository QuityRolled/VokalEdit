//! UTAU folder scanning and the persistent UTAU bank list.
//!
//! Scanning is synchronous and walk-based so a background thread can cancel it
//! at any folder boundary. The caller passes a progress callback and an atomic
//! cancel flag.

use super::utau::{UtauBank, UtauBankType};
use crate::model::Project;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
        Arc, Mutex,
    },
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct UtauBankRecord {
    pub name: String,
    pub path: PathBuf,
    pub bank_type: UtauBankType,
    pub sample_count: usize,
    pub alias_count: usize,
    pub languages: Vec<String>,
}

impl UtauBankRecord {
    pub(crate) fn from_bank(bank: &UtauBank) -> Self {
        let info = bank.info();
        Self {
            name: info.name.clone(),
            path: info.path.clone(),
            bank_type: info.bank_type,
            sample_count: info.sample_count,
            alias_count: info.alias_count,
            languages: info.languages.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct UtauScanProgress {
    pub inspected_dirs: usize,
    pub banks_found: usize,
    pub skipped: usize,
    pub current: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct UtauScanResult {
    pub banks: Vec<UtauBankRecord>,
    pub skipped: usize,
    pub cancelled: bool,
    pub inspected_dirs: usize,
}

pub(crate) struct UtauScanJob {
    pub roots: Vec<PathBuf>,
    pub cancel: Arc<AtomicBool>,
    pub progress: Arc<Mutex<UtauScanProgress>>,
    pub receiver: Receiver<UtauScanResult>,
    pub adding_folder: Option<PathBuf>,
}

/// Scan a folder and its subfolders for folders that contain `oto.ini`.
/// Valid banks are returned; folders with a broken/empty `oto.ini` increase
/// `skipped`. Cancellation is checked before each directory and inside the
/// progress callback.
pub(crate) fn scan_folder(
    root: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&UtauScanProgress),
) -> UtauScanResult {
    let mut result = UtauScanResult::default();
    let mut state = UtauScanProgress::default();
    let canonical_root = canonical_key(root);
    let mut stack = vec![canonical_root.clone()];
    while let Some(directory) = stack.pop() {
        if cancel.load(Ordering::Acquire) {
            result.cancelled = true;
            break;
        }
        result.inspected_dirs += 1;
        state.inspected_dirs = result.inspected_dirs;
        state.current = Some(directory.clone());
        progress(&state);
        if cancel.load(Ordering::Acquire) {
            result.cancelled = true;
            break;
        }
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        let candidate = directory.join("oto.ini").is_file();
        if candidate {
            match UtauBank::load(&directory) {
                Ok(bank) => {
                    let record = UtauBankRecord::from_bank(&bank);
                    result.banks.push(record);
                    state.banks_found = result.banks.len();
                }
                Err(_) => {
                    result.skipped += 1;
                    state.skipped = result.skipped;
                }
            }
            progress(&state);
            if cancel.load(Ordering::Acquire) {
                result.cancelled = true;
                break;
            }
        }
        let mut children = Vec::new();
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            children.push(entry.path());
        }
        children.sort();
        stack.extend(children.into_iter().rev());
    }
    result.banks.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.path.cmp(&right.path))
    });
    result
}

pub(crate) fn canonical_key(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

pub(crate) fn same_path(left: &Path, right: &Path) -> bool {
    canonical_key(left) == canonical_key(right)
}

/// Add a scan folder unless the same folder is already stored.
pub(crate) fn add_scan_folder(folders: &mut Vec<PathBuf>, path: &Path) -> bool {
    if folders.iter().any(|existing| same_path(existing, path)) {
        return false;
    }
    folders.push(canonical_key(path));
    true
}

/// Merge scanned records into the persisted list. Existing records are
/// updated by path and duplicate paths are never added twice. Returns how
/// many new records were added.
pub(crate) fn merge_bank_records(
    existing: &mut Vec<UtauBankRecord>,
    found: &[UtauBankRecord],
) -> usize {
    let mut added = 0usize;
    for record in found {
        if let Some(current) = existing
            .iter_mut()
            .find(|current| same_path(&current.path, &record.path))
        {
            *current = record.clone();
        } else if !existing
            .iter()
            .any(|current| same_path(&current.path, &record.path))
        {
            existing.push(record.clone());
            added += 1;
        }
    }
    added
}

/// Replace all records that live under `root` with a fresh scan result.
pub(crate) fn replace_scanned_records(
    existing: &mut Vec<UtauBankRecord>,
    root: &Path,
    found: &[UtauBankRecord],
) {
    let root = canonical_key(root);
    existing.retain(|record| !canonical_key(&record.path).starts_with(&root));
    merge_bank_records(existing, found);
}

/// Load the current metadata of one stored bank folder.
pub(crate) fn load_bank_record(path: &Path) -> Result<UtauBankRecord, String> {
    UtauBank::load(path)
        .map(|bank| UtauBankRecord::from_bank(&bank))
        .map_err(|error| error.to_string())
}

pub(crate) fn scan_to_records(
    roots: &[PathBuf],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&UtauScanProgress),
) -> UtauScanResult {
    let mut combined = UtauScanResult::default();
    let mut state = UtauScanProgress::default();
    for root in roots {
        let result = scan_folder(root, cancel, &mut |current| {
            state.inspected_dirs = combined.inspected_dirs + current.inspected_dirs;
            state.banks_found = combined.banks.len() + current.banks_found;
            state.skipped = combined.skipped + current.skipped;
            state.current = current.current.clone();
            progress(&state);
        });
        combined.inspected_dirs += result.inspected_dirs;
        combined.skipped += result.skipped;
        combined.cancelled |= result.cancelled;
        for record in result.banks {
            if !combined
                .banks
                .iter()
                .any(|existing| same_path(&existing.path, &record.path))
            {
                combined.banks.push(record);
            }
        }
        if combined.cancelled {
            break;
        }
        let _ = progress(&state);
    }
    combined
}

/// A bank path saved in a project that no longer points to a folder with
/// `oto.ini`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InvalidUtauBankPath {
    pub name: String,
    pub path: PathBuf,
}

pub(crate) fn bank_path_valid(path: &Path) -> bool {
    path.is_dir() && path.join("oto.ini").is_file()
}

pub(crate) const UTAU_PATH_KEY: &str = "utauBankPath";

/// Find saved `utauBankPath` values in a project that are missing or no longer
/// valid UTAU banks.
pub(crate) fn invalid_utau_bank_paths(project: &Project) -> Vec<InvalidUtauBankPath> {
    let mut seen = BTreeSet::new();
    let mut invalid = Vec::new();
    for track in &project.tracks {
        if track.is_instrumental() || track.is_instrument() {
            continue;
        }
        for reference in std::iter::once(&track.main_ref).chain(&track.groups) {
            let Some(path) = reference
                .database
                .get(UTAU_PATH_KEY)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|path| !path.is_empty())
            else {
                continue;
            };
            let path = PathBuf::from(path);
            if bank_path_valid(&path) {
                continue;
            }
            if !seen.insert(canonical_key(&path)) {
                continue;
            }
            let name = reference
                .database
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            invalid.push(InvalidUtauBankPath { name, path });
        }
    }
    invalid
}

/// Bilingual warning shown when a project points at a missing UTAU bank.
pub(crate) fn invalid_bank_path_message(path: &Path) -> String {
    format!(
        "Bu projede kayıtlı UTAU banka yolu geçersiz: {}\nThe UTAU bank path saved in this project is invalid: {}\nBaşka bir UTAU bankası seçin. / Select another UTAU bank.",
        path.display(),
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-utau-scan-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_bank(path: &Path, oto: &str, wavs: usize) {
        std::fs::create_dir_all(path).unwrap();
        std::fs::write(path.join("oto.ini"), oto).unwrap();
        for index in 0..wavs {
            std::fs::write(path.join(format!("s{index}.wav")), b"RIFF").unwrap();
        }
    }

    #[test]
    fn scan_finds_nested_banks_detects_types_and_skips_broken_oto() {
        let root = temp_dir("nested");
        make_bank(
            &root.join("Alpha"),
            "a.wav=か,0,0,0,0,0\nb.wav=き,0,0,0,0,0\n",
            2,
        );
        make_bank(
            &root.join("group").join("Beta"),
            "a.wav=a か,0,0,0,0,0\nb.wav=i か,0,0,0,0,0\nc.wav=- か,0,0,0,0,0\nd.wav=か,0,0,0,0,0\n",
            1,
        );
        make_bank(
            &root.join("group").join("deep").join("Gamma"),
            "a.wav=k a,0,0,0,0,0\nb.wav=s a,0,0,0,0,0\nc.wav=a s,0,0,0,0,0\nd.wav=ka,0,0,0,0,0\n",
            1,
        );
        std::fs::create_dir_all(root.join("Broken")).unwrap();
        std::fs::write(root.join("Broken").join("oto.ini"), b"").unwrap();
        std::fs::create_dir_all(root.join("NotABank")).unwrap();
        std::fs::write(root.join("NotABank").join("readme.txt"), b"x").unwrap();

        let cancel = AtomicBool::new(false);
        let mut updates = 0usize;
        let result = scan_folder(&root, &cancel, &mut |_| updates += 1);
        assert!(!result.cancelled);
        assert_eq!(result.skipped, 1);
        assert_eq!(result.banks.len(), 3);
        assert!(updates > 0);
        let alpha = result.banks.iter().find(|bank| bank.name == "Alpha").unwrap();
        assert_eq!(alpha.bank_type, UtauBankType::Cv);
        assert_eq!(alpha.sample_count, 2);
        assert_eq!(alpha.alias_count, 2);
        assert!(alpha.languages.contains(&"japanese".to_owned()));
        let beta = result.banks.iter().find(|bank| bank.name == "Beta").unwrap();
        assert_eq!(beta.bank_type, UtauBankType::Vcv);
        assert_eq!(beta.sample_count, 1);
        assert_eq!(beta.alias_count, 4);
        let gamma = result.banks.iter().find(|bank| bank.name == "Gamma").unwrap();
        assert_eq!(gamma.bank_type, UtauBankType::Cvvc);
        assert_eq!(gamma.alias_count, 4);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_cancel_stops_and_reports_cancelled() {
        let root = temp_dir("cancel");
        make_bank(&root.join("A"), "a.wav=ka,0,0,0,0,0\n", 0);
        let cancel = AtomicBool::new(true);
        let mut updates = 0usize;
        let result = scan_folder(&root, &cancel, &mut |_| updates += 1);
        assert!(result.cancelled);
        assert!(result.banks.is_empty());
        assert_eq!(updates, 0);

        // Cancel from the progress callback after the first directory.
        let cancel = AtomicBool::new(false);
        let result = scan_folder(&root, &cancel, &mut |_| {
            cancel.store(true, Ordering::Release);
        });
        assert!(result.cancelled);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_root_itself_can_be_a_bank_and_duplicate_paths_are_ignored() {
        let root = temp_dir("duplicate");
        make_bank(&root, "a.wav=ka,0,0,0,0,0\n", 0);
        let cancel = AtomicBool::new(false);
        let first = scan_folder(&root, &cancel, &mut |_| {});
        assert_eq!(first.banks.len(), 1);
        let mut banks = Vec::new();
        assert_eq!(merge_bank_records(&mut banks, &first.banks), 1);
        assert_eq!(merge_bank_records(&mut banks, &first.banks), 0);
        assert_eq!(banks.len(), 1);
        let mut folders = Vec::new();
        assert!(add_scan_folder(&mut folders, &root));
        assert!(!add_scan_folder(&mut folders, &root));
        assert!(!add_scan_folder(&mut folders, &root.join(".")));
        assert_eq!(folders.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scanned_banks_persist_with_their_paths_in_settings() {
        let record = UtauBankRecord {
            name: "Persisted".into(),
            path: PathBuf::from("C:/UTAU/Persisted"),
            bank_type: UtauBankType::Vcv,
            sample_count: 12,
            alias_count: 34,
            languages: vec!["japanese".into()],
        };
        let settings = crate::synthesis::settings::SynthesisSettings {
            utau_banks: vec![record.clone()],
            utau_scan_folders: vec![PathBuf::from("C:/UTAU")],
            ..Default::default()
        };
        let encoded = serde_json::to_string(&settings).unwrap();
        assert!(encoded.contains("Persisted"));
        assert!(encoded.contains("utau_scan_folders"));
        let decoded: crate::synthesis::settings::SynthesisSettings =
            serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.utau_banks, vec![record]);
        assert_eq!(decoded.utau_scan_folders, vec![PathBuf::from("C:/UTAU")]);
    }

    #[test]
    fn invalid_project_bank_path_is_reported_with_bilingual_message() {
        let root = temp_dir("project-path");
        let mut project = Project::default();
        let reference = &mut project.tracks[0].main_ref;
        reference.database = serde_json::json!({
            "id": "utau:test",
            "name": "Missing Bank",
            "version": "1",
            UTAU_PATH_KEY: root.join("gone").to_string_lossy(),
        });
        let invalid = invalid_utau_bank_paths(&project);
        assert_eq!(invalid.len(), 1);
        assert_eq!(invalid[0].name, "Missing Bank");
        assert_eq!(invalid[0].path, root.join("gone"));
        let message = invalid_bank_path_message(&invalid[0].path);
        assert!(message.contains("geçersiz"));
        assert!(message.contains("invalid"));

        // A path that exists now is accepted.
        make_bank(&root.join("gone"), "a.wav=ka,0,0,0,0,0\n", 0);
        assert!(invalid_utau_bank_paths(&project).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
