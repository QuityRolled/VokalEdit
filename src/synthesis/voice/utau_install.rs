//! Install a UTAU voicebank from a ZIP archive.
//!
//! The archive is inspected first: unsafe paths, too large archives and
//! archives without a bank folder (`oto.ini`) are rejected. Extraction runs
//! into a hidden staging folder inside the destination and only moves the
//! finished bank into place, so a cancelled or failed install leaves no
//! partial folder behind.

use super::scan::{load_bank_record, UtauBankRecord};
use super::utau::UtauBank;
use crate::synthesis::install::zip::Archive;
use crate::synthesis::install::{merge_tree, write_error};
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// Maximum total uncompressed size of one installed bank (4 GiB).
pub(crate) const MAX_INSTALL_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 50_000;

/// What to do when the destination already has a folder with the bank name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuplicateChoice {
    Overwrite,
    Rename,
    Cancel,
}

#[derive(Clone, Debug)]
pub struct BankZipPlan {
    pub path: PathBuf,
    pub folder_name: String,
    /// Entry index and the relative path to write inside the bank folder.
    pub entries: Vec<(usize, String)>,
    pub total_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UtauInstallProgress {
    pub done: u64,
    pub total: u64,
}

#[derive(Clone, Debug)]
pub enum BankInstallOutcome {
    Installed(UtauBankRecord),
    Cancelled,
}

/// Shown for `.rar` and `.uar` archives, in Turkish and English.
pub(crate) const UNSUPPORTED_ARCHIVE_MESSAGE: &str =
    "RAR ve UAR arşivleri desteklenmiyor. Lütfen zip kullanın.\nRAR and UAR archives are not supported. Use zip instead.";

fn unsupported_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("rar") || extension.eq_ignore_ascii_case("uar")
        })
}

fn has_rar_signature(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 7];
    file.read_exact(&mut magic).is_ok()
        && (magic.starts_with(b"Rar!\x1a\x07") || magic == *b"UAR\x00\x00\x00\x00")
}

#[allow(dead_code)]
fn has_zip_signature(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).is_ok() && matches!(&magic, b"PK\x03\x04" | b"PK\x05\x06" | b"PK\x07\x08")
}

/// True when `path` is a ZIP archive that could hold a UTAU bank.
#[allow(dead_code)]
pub(crate) fn is_zip_file(path: &Path) -> bool {
    path.is_file() && !unsupported_extension(path) && has_zip_signature(path)
}

/// Validate one ZIP entry name: no absolute paths, no drive prefix and no
/// `..` path components.
pub(crate) fn validate_entry_name(name: &str) -> Result<(), String> {
    if name.contains('\0') {
        return Err(format!("ZIP entry has an invalid path: {name}"));
    }
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(format!("ZIP entry has an absolute path: {name}"));
    }
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("ZIP entry has an absolute path: {name}"));
    }
    let trimmed = normalized.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(format!("ZIP entry has an empty path: {name}"));
    }
    for segment in trimmed.split('/') {
        if segment == ".." {
            return Err(format!("ZIP entry contains '..': {name}"));
        }
    }
    Ok(())
}

/// Make one folder name safe on every platform. Japanese and other Unicode
/// names are kept as they are.
pub(crate) fn safe_folder_name(name: &str) -> Result<String, String> {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_end_matches('.').trim().to_owned();
    if clean.is_empty() || clean == "." || clean == ".." || clean.starts_with('.') {
        return Err("The ZIP bank folder has no usable name.".into());
    }
    Ok(clean)
}

fn inspect_archive(archive: &Archive, path: &Path, max_bytes: u64) -> Result<BankZipPlan, String> {
    if archive.entries.len() > MAX_ENTRIES {
        return Err(format!(
            "The ZIP has too many entries: {} (limit {MAX_ENTRIES}).",
            archive.entries.len()
        ));
    }
    for entry in &archive.entries {
        validate_entry_name(&entry.name)?;
    }
    // Find the top-most folder that contains oto.ini.
    let mut markers: Vec<String> = Vec::new();
    for entry in &archive.entries {
        if entry.name.ends_with('/') {
            continue;
        }
        let last = entry.name.rsplit('/').next().unwrap_or(&entry.name);
        if !last.eq_ignore_ascii_case("oto.ini") {
            continue;
        }
        let prefix = match entry.name.rfind('/') {
            Some(index) => entry.name[..=index].to_owned(),
            None => String::new(),
        };
        if !markers.contains(&prefix) {
            markers.push(prefix);
        }
    }
    markers.sort_by(|left, right| {
        let depth = |value: &str| value.matches('/').count();
        depth(left).cmp(&depth(right)).then_with(|| left.cmp(right))
    });
    let Some(prefix) = markers.into_iter().next() else {
        return Err("The ZIP does not contain a bank folder with oto.ini.".into());
    };
    let folder_name = if prefix.is_empty() {
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        safe_folder_name(&stem)?
    } else {
        let trimmed = prefix.trim_end_matches('/');
        let last = trimmed.rsplit('/').next().unwrap_or(trimmed);
        safe_folder_name(last)?
    };
    let mut entries = Vec::new();
    let mut total_bytes = 0u64;
    for (index, entry) in archive.entries.iter().enumerate() {
        if entry.name.ends_with('/') {
            continue;
        }
        if !entry.name.starts_with(&prefix) {
            continue;
        }
        let relative = entry.name[prefix.len()..].replace('\\', "/");
        if relative.is_empty() {
            continue;
        }
        // Only plain relative components may be written.
        let path = Path::new(&relative);
        if !path.components().all(|component| matches!(component, Component::Normal(_))) {
            return Err(format!("ZIP entry has an unsafe path: {}", entry.name));
        }
        total_bytes = total_bytes
            .checked_add(entry.size)
            .ok_or_else(|| "ZIP size is too large to install.".to_owned())?;
        entries.push((index, relative));
    }
    if entries.is_empty() {
        return Err("The ZIP does not contain a bank folder with oto.ini.".into());
    }
    if total_bytes > max_bytes {
        return Err(format!(
            "The ZIP is too large to install: {total_bytes} bytes (limit {max_bytes} bytes)."
        ));
    }
    Ok(BankZipPlan {
        path: path.to_owned(),
        folder_name,
        entries,
        total_bytes,
    })
}

/// Inspect a ZIP archive and plan the bank folder to extract.
pub(crate) fn inspect_zip(path: &Path) -> Result<BankZipPlan, String> {
    inspect_zip_with_limit(path, MAX_INSTALL_BYTES)
}

pub(crate) fn inspect_zip_with_limit(path: &Path, max_bytes: u64) -> Result<BankZipPlan, String> {
    if unsupported_extension(path) || has_rar_signature(path) {
        return Err(UNSUPPORTED_ARCHIVE_MESSAGE.to_owned());
    }
    if path.is_dir() {
        return Err(format!("{} is a folder, not a ZIP archive.", path.display()));
    }
    if !path.is_file() {
        return Err(format!("Cannot open ZIP archive {}: file is missing.", path.display()));
    }
    let archive = Archive::open(path)
        .map_err(|error| format!("Cannot open ZIP archive {}: {error}", path.display()))?;
    inspect_archive(&archive, path, max_bytes)
}

/// Resolve the destination folder for an install, applying the duplicate
/// folder decision. Returns `None` when the user cancelled.
pub(crate) fn resolve_target(
    destination: &Path,
    folder_name: &str,
    choice: DuplicateChoice,
) -> Option<PathBuf> {
    let base = destination.join(folder_name);
    match choice {
        DuplicateChoice::Cancel => None,
        DuplicateChoice::Overwrite => Some(base),
        DuplicateChoice::Rename => {
            if !base.exists() {
                return Some(base);
            }
            (2..=9999)
                .map(|number| destination.join(format!("{folder_name} ({number})")))
                .find(|candidate| !candidate.exists())
        }
    }
}

/// True when the destination already has a folder with the bank name.
pub(crate) fn target_exists(destination: &Path, folder_name: &str) -> bool {
    destination.join(folder_name).exists()
}

pub(crate) fn extract_zip_bank(
    plan: &BankZipPlan,
    destination: &Path,
    choice: DuplicateChoice,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(UtauInstallProgress),
) -> Result<BankInstallOutcome, String> {
    extract_zip_bank_with_limit(plan, destination, choice, MAX_INSTALL_BYTES, cancel, progress)
}

pub(crate) fn extract_zip_bank_with_limit(
    plan: &BankZipPlan,
    destination: &Path,
    choice: DuplicateChoice,
    max_bytes: u64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(UtauInstallProgress),
) -> Result<BankInstallOutcome, String> {
    let Some(target) = resolve_target(destination, &plan.folder_name, choice) else {
        return Ok(BankInstallOutcome::Cancelled);
    };
    if plan.total_bytes > max_bytes {
        return Err(format!(
            "The ZIP is too large to install: {} bytes (limit {max_bytes} bytes).",
            plan.total_bytes
        ));
    }
    fs::create_dir_all(destination).map_err(|error| {
        format!("Cannot create install folder {}: {error}", destination.display())
    })?;
    let token = uuid::Uuid::new_v4().simple().to_string();
    let staging = destination.join(format!(".utau-install-{token}"));
    fs::create_dir_all(&staging)
        .map_err(|error| format!("Cannot create {}: {error}", staging.display()))?;
    let outcome = (|| -> Result<BankInstallOutcome, String> {
        let mut archive = Archive::open(&plan.path)
            .map_err(|error| format!("Cannot open ZIP archive {}: {error}", plan.path.display()))?;
        let total = plan.total_bytes;
        let completed = archive.extract_selected(
            &staging,
            &plan.entries,
            max_bytes,
            cancel,
            &mut |done, total_now| {
                progress(UtauInstallProgress {
                    done,
                    total: total.max(total_now),
                });
            },
        )?;
        if !completed || cancel.load(Ordering::Acquire) {
            return Ok(BankInstallOutcome::Cancelled);
        }
        // Confirm the extracted folder is a readable bank before moving it in.
        UtauBank::load(&staging)
            .map_err(|error| format!("The extracted UTAU bank is not valid: {error}"))?;
        if target.exists() {
            // Overwrite existing files and keep unrelated files instead of
            // renaming the old folder aside (Access Denied on Windows when a
            // file inside it is open).
            merge_tree(&staging, &target)?;
        } else {
            match fs::rename(&staging, &target) {
                Ok(()) => {}
                Err(error)
                    if error.kind() == std::io::ErrorKind::PermissionDenied && target.exists() =>
                {
                    merge_tree(&staging, &target)?;
                }
                Err(error) => {
                    return Err(write_error(
                        &format!("Cannot move the bank into {}", target.display()),
                        &target,
                        &error,
                    ));
                }
            }
        }
        progress(UtauInstallProgress { done: total, total });
        let record = load_bank_record(&target)?;
        Ok(BankInstallOutcome::Installed(record))
    })();
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Crc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-utau-zip-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Build a stored ZIP with raw entry names, so a test can write Shift-JIS
    /// name bytes without the UTF-8 flag.
    fn zip_raw(entries: &[(&[u8], u16, &[u8])]) -> Vec<u8> {
        let mut output = Vec::new();
        let mut central = Vec::new();
        for (name, flags, data) in entries {
            let offset = output.len() as u32;
            let mut crc = Crc::new();
            crc.update(data);
            let sum = crc.sum();
            output.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            output.extend_from_slice(&20u16.to_le_bytes());
            output.extend_from_slice(&flags.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&sum.to_le_bytes());
            output.extend_from_slice(&(data.len() as u32).to_le_bytes());
            output.extend_from_slice(&(data.len() as u32).to_le_bytes());
            output.extend_from_slice(&(name.len() as u16).to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(name);
            output.extend_from_slice(data);
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&flags.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&sum.to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name);
        }
        let central_offset = output.len() as u32;
        let central_size = central.len() as u32;
        output.extend_from_slice(&central);
        output.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        output.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        output.extend_from_slice(&central_size.to_le_bytes());
        output.extend_from_slice(&central_offset.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output
    }

    fn zip_file(dir: &Path, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let raw: Vec<(&[u8], u16, &[u8])> = entries
            .iter()
            .map(|(name, data)| (name.as_bytes(), 0x800u16, *data))
            .collect();
        let path = dir.join(name);
        fs::write(&path, zip_raw(&raw)).unwrap();
        path
    }

    fn bank_zip(dir: &Path, name: &str, folder: &str) -> PathBuf {
        let oto = b"a.wav=a,0,0,0,0,0\n";
        let entries = [
            (&format!("{folder}/oto.ini")[..], &oto[..]),
            (&format!("{folder}/a.wav")[..], &b"RIFF"[..]),
        ];
        zip_file(dir, name, &entries)
    }

    #[test]
    fn detects_zip_bank_and_topmost_bank_folder() {
        let dir = temp_dir("detect");
        let path = bank_zip(&dir, "Voice.zip", "VoiceBank");
        assert!(is_zip_file(&path));
        let plan = inspect_zip(&path).unwrap();
        assert_eq!(plan.folder_name, "VoiceBank");
        let names: Vec<&str> = plan.entries.iter().map(|(_, name)| name.as_str()).collect();
        assert!(names.contains(&"oto.ini"));
        assert!(names.contains(&"a.wav"));

        // With nested banks, the top-most folder wins.
        let nested = zip_file(
            &dir,
            "nested.zip",
            &[
                ("Outer/Inner/oto.ini", b"a.wav=a,0,0,0,0,0\n"),
                ("Outer/Inner/x.wav", b"RIFF"),
                ("Outer/oto.ini", b"a.wav=a,0,0,0,0,0\n"),
                ("Outer/a.wav", b"RIFF"),
            ],
        );
        let plan = inspect_zip(&nested).unwrap();
        assert_eq!(plan.folder_name, "Outer");
        let names: Vec<&str> = plan.entries.iter().map(|(_, name)| name.as_str()).collect();
        assert!(names.contains(&"oto.ini"));
        assert!(names.contains(&"Inner/oto.ini"));
        assert!(names.iter().all(|name| !name.starts_with("Outer/")));

        // A root-level oto.ini uses the ZIP file name.
        let root = zip_file(
            &dir,
            "RootBank.zip",
            &[("oto.ini", b"a.wav=a,0,0,0,0,0\n"), ("a.wav", b"RIFF")],
        );
        let plan = inspect_zip(&root).unwrap();
        assert_eq!(plan.folder_name, "RootBank");

        // No oto.ini is an error.
        let empty = zip_file(&dir, "empty.zip", &[("readme.txt", b"hi")]);
        let error = inspect_zip(&empty).unwrap_err();
        assert!(error.contains("oto.ini"), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rar_and_uar_are_rejected_with_bilingual_zip_warning() {
        let dir = temp_dir("rar");
        for name in ["bank.rar", "bank.uar"] {
            let path = dir.join(name);
            fs::write(&path, b"Rar!\x1a\x07\x00junk").unwrap();
            let error = inspect_zip(&path).unwrap_err();
            assert_eq!(error, UNSUPPORTED_ARCHIVE_MESSAGE);
            assert!(error.contains("desteklenmiyor"));
            assert!(error.contains("not supported"));
            assert!(error.contains("zip"));
        }
        // A .zip that is not a ZIP archive fails cleanly.
        let broken = dir.join("broken.zip");
        fs::write(&broken, b"not a zip").unwrap();
        assert!(inspect_zip(&broken).is_err());
        assert!(!is_zip_file(&broken));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shift_jis_entry_names_are_decoded_and_extracted() {
        let dir = temp_dir("sjis");
        let oto = "a.wav=あ,0,0,0,0,0\n";
        let folder = "音源";
        let oto_name = encoding_rs::SHIFT_JIS.encode("音源/oto.ini").0;
        let wav_name = encoding_rs::SHIFT_JIS.encode("音源/あ.wav").0;
        let bytes = zip_raw(&[
            (oto_name.as_ref(), 0, oto.as_bytes()),
            (wav_name.as_ref(), 0, b"RIFF"),
        ]);
        let path = dir.join("sjis.zip");
        fs::write(&path, bytes).unwrap();
        let plan = inspect_zip(&path).unwrap();
        assert_eq!(plan.folder_name, folder);
        assert!(
            plan.entries
                .iter()
                .any(|(_, name)| name == "あ.wav")
        );
        let destination = dir.join("dest");
        let cancel = AtomicBool::new(false);
        let outcome =
            extract_zip_bank(&plan, &destination, DuplicateChoice::Overwrite, &cancel, &mut |_| {})
                .unwrap();
        let BankInstallOutcome::Installed(record) = outcome else {
            panic!("expected install");
        };
        assert_eq!(record.name, "音源");
        assert!(destination.join("音源").join("あ.wav").is_file());
        assert!(destination.join("音源").join("oto.ini").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_folder_choice_overwrites_renames_or_cancels() {
        let dir = temp_dir("duplicate");
        let destination = dir.join("dest");
        fs::create_dir_all(destination.join("Bank")).unwrap();
        fs::write(destination.join("Bank").join("old.txt"), b"old").unwrap();
        assert_eq!(
            resolve_target(&destination, "Bank", DuplicateChoice::Overwrite),
            Some(destination.join("Bank"))
        );
        assert_eq!(
            resolve_target(&destination, "Bank", DuplicateChoice::Cancel),
            None
        );
        assert_eq!(
            resolve_target(&destination, "Bank", DuplicateChoice::Rename),
            Some(destination.join("Bank (2)"))
        );
        fs::create_dir_all(destination.join("Bank (2)")).unwrap();
        assert_eq!(
            resolve_target(&destination, "Bank", DuplicateChoice::Rename),
            Some(destination.join("Bank (3)"))
        );

        let path = bank_zip(&dir, "Voice.zip", "Bank");
        let plan = inspect_zip(&path).unwrap();
        let cancel = AtomicBool::new(false);
        // Rename keeps the old folder and writes the new copy.
        let outcome = extract_zip_bank(
            &plan,
            &destination,
            DuplicateChoice::Rename,
            &cancel,
            &mut |_| {},
        )
        .unwrap();
        let BankInstallOutcome::Installed(record) = outcome else {
            panic!("expected install");
        };
        assert_eq!(record.path.file_name().unwrap(), "Bank (3)");
        assert!(destination.join("Bank").join("old.txt").is_file());

        // Overwrite merges into the existing folder: package files replace
        // older copies while unrelated files are kept.
        fs::write(destination.join("Bank").join("oto.ini"), b"old oto").unwrap();
        let outcome = extract_zip_bank(
            &plan,
            &destination,
            DuplicateChoice::Overwrite,
            &cancel,
            &mut |_| {},
        )
        .unwrap();
        assert!(matches!(outcome, BankInstallOutcome::Installed(_)));
        assert!(destination.join("Bank").join("old.txt").is_file());
        assert!(destination.join("Bank").join("oto.ini").is_file());
        assert_ne!(
            fs::read(destination.join("Bank").join("oto.ini")).unwrap(),
            b"old oto"
        );
        assert!(target_exists(&destination, "Bank"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsafe_zip_paths_are_rejected() {
        let dir = temp_dir("unsafe");
        for (name, entry) in [
            ("parent.zip", "../evil/oto.ini"),
            ("parent2.zip", "Bank/../../evil/oto.ini"),
            ("absolute.zip", "/tmp/evil/oto.ini"),
            ("drive.zip", "C:/evil/oto.ini"),
            ("backslash.zip", "..\\evil\\oto.ini"),
        ] {
            let path = zip_file(&dir, name, &[(entry, b"a.wav=a,0,0,0,0,0\n")]);
            let error = inspect_zip(&path).unwrap_err();
            assert!(
                error.contains("unsafe") || error.contains("absolute") || error.contains("'..'"),
                "{name}: {error}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn total_size_limit_is_enforced() {
        let dir = temp_dir("limit");
        let path = zip_file(
            &dir,
            "big.zip",
            &[
                ("Big/oto.ini", b"a.wav=a,0,0,0,0,0\n"),
                ("Big/a.wav", b"0123456789"),
            ],
        );
        let limit = 10;
        let error = inspect_zip_with_limit(&path, limit).unwrap_err();
        assert!(error.contains("too large"), "{error}");
        assert!(error.contains("limit"), "{error}");

        let plan = inspect_zip(&path).unwrap();
        let destination = dir.join("dest");
        let cancel = AtomicBool::new(false);
        let error =
            extract_zip_bank_with_limit(&plan, &destination, DuplicateChoice::Overwrite, limit, &cancel, &mut |_| {})
                .unwrap_err();
        assert!(error.contains("too large"), "{error}");
        assert!(!destination.join("Big").exists(), "no partial folder is left");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancelling_install_removes_partial_folder() {
        let dir = temp_dir("cancel");
        let path = zip_file(
            &dir,
            "cancel.zip",
            &[
                ("Bank/oto.ini", b"a.wav=a,0,0,0,0,0\n"),
                ("Bank/a.wav", b"RIFF"),
                ("Bank/b.wav", b"RIFF"),
            ],
        );
        let plan = inspect_zip(&path).unwrap();
        let destination = dir.join("dest");

        // Cancelled before extraction starts.
        let cancel = AtomicBool::new(true);
        let outcome =
            extract_zip_bank(&plan, &destination, DuplicateChoice::Overwrite, &cancel, &mut |_| {})
                .unwrap();
        assert!(matches!(outcome, BankInstallOutcome::Cancelled));
        assert!(!destination.join("Bank").exists());
        assert_no_staging(&destination);

        // Cancelled after the first progress update.
        let cancel = AtomicBool::new(false);
        let outcome = extract_zip_bank(
            &plan,
            &destination,
            DuplicateChoice::Overwrite,
            &cancel,
            &mut |progress| {
                if progress.done > 0 {
                    cancel.store(true, Ordering::Release);
                }
            },
        )
        .unwrap();
        assert!(matches!(outcome, BankInstallOutcome::Cancelled));
        assert!(!destination.join("Bank").exists());
        assert_no_staging(&destination);
        let _ = fs::remove_dir_all(&dir);
    }

    fn assert_no_staging(destination: &Path) {
        if let Ok(entries) = fs::read_dir(destination) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                assert!(
                    !name.starts_with(".utau-install-"),
                    "staging folder left behind: {name}"
                );
            }
        }
    }
}
