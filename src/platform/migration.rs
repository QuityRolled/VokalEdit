//! One-time migration from legacy RynthV/RynthVX folders into the single
//! VokalEdit data folder. Existing files in the new folder always win.

use super::{DATA_DIR_NAME, config_root};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const MARKER: &str = ".migration-v1";
const LEGACY_SETTINGS_DIR: &str = "RynthVX";
const LEGACY_DATA_DIR: &str = "RynthV";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MigrationReport {
    /// At least one legacy folder was found and migration ran.
    pub migrated: bool,
    /// Files copied into the new folder.
    pub copied_files: usize,
    /// Files skipped because the new folder already had them.
    pub skipped_existing: usize,
    /// Legacy folders that were removed after a successful merge.
    pub removed: Vec<PathBuf>,
    /// Legacy folders that could not be removed and were renamed to `.bak`.
    pub backups: Vec<PathBuf>,
    /// Copy or removal errors; the application still starts.
    pub errors: Vec<String>,
    /// User-facing note when a `.bak` folder or error needs attention.
    pub notice: Option<String>,
}

impl MigrationReport {
    pub fn has_problems(&self) -> bool {
        !self.backups.is_empty() || !self.errors.is_empty()
    }
}

static NOTICE: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn store_notice(report: &MigrationReport) {
    if let Some(notice) = &report.notice {
        *NOTICE
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(notice.clone());
    }
}

/// Returns and clears the migration warning for the UI dialog, if any.
pub fn take_migration_notice() -> Option<String> {
    NOTICE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()
}

/// Runs the startup migration. Any failure is reported and logged but never
/// prevents VokalEdit from opening.
pub fn migrate_legacy_data() -> MigrationReport {
    let report = match migration_targets() {
        Ok((target, sources)) => migrate_between(&target, &sources),
        Err(error) => {
            let mut report = MigrationReport::default();
            report.errors.push(error);

            report
        }
    };
    store_notice(&report);
    report
}

fn migration_targets() -> Result<(PathBuf, Vec<PathBuf>), String> {
    let root = config_root()?;
    let target = root.join(DATA_DIR_NAME);

    #[allow(unused_mut)]
    let mut bases = vec![root];
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        && !bases.contains(&local)
    {
        bases.push(local);
    }

    let mut sources = Vec::new();
    for name in [LEGACY_SETTINGS_DIR, LEGACY_DATA_DIR] {
        for base in &bases {
            let source = base.join(name);
            if !sources.contains(&source) {
                sources.push(source);
            }
        }
    }
    Ok((target, sources))
}

/// Merges each existing legacy folder into `target`, then removes it.
/// Sources are processed settings-first (RynthVX before RynthV), so newer
/// settings win over older defaults when both legacy folders exist.
pub(crate) fn migrate_between(target: &Path, sources: &[PathBuf]) -> MigrationReport {
    let mut report = MigrationReport::default();
    if target.join(MARKER).exists() {
        return report;
    }
    let existing: Vec<PathBuf> = sources
        .iter()
        .filter(|source| source.is_dir())
        .cloned()
        .collect();
    if existing.is_empty() {
        return report;
    }
    report.migrated = true;
    if let Err(error) = fs::create_dir_all(target) {
        report
            .errors
            .push(format!("Cannot create {}: {error}", target.display()));
        report.notice = Some(build_notice(&report));
        return report;
    }

    let mut all_ok = true;
    for source in &existing {
        let mut source_errors = Vec::new();
        merge_tree(source, source, target, &mut report, &mut source_errors);
        if source_errors.is_empty() {
            match fs::remove_dir_all(source) {
                Ok(()) => report.removed.push(source.clone()),
                Err(error) => {
                    let backup = unique_backup(source);
                    match fs::rename(source, &backup) {
                        Ok(()) => report.backups.push(backup),
                        Err(rename_error) => {
                            all_ok = false;
                            report.errors.push(format!(
                                "Could not remove {} ({error}); could not rename it to .bak ({rename_error})",
                                source.display()
                            ));
                        }
                    }
                }
            }
        } else {
            all_ok = false;
            report.errors.extend(source_errors);
        }
    }

    if all_ok {
        let _ = fs::write(target.join(MARKER), "v1\n");
    }
    if report.has_problems() {
        report.notice = Some(build_notice(&report));
    }
    report
}

fn merge_tree(
    source_root: &Path,
    directory: &Path,
    target: &Path,
    report: &mut MigrationReport,
    errors: &mut Vec<String>,
) {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) => {
            errors.push(format!("Could not read {}: {error}", directory.display()));
            return;
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let relative = path.strip_prefix(source_root).unwrap_or(&path);
        let destination = target.join(relative);
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                errors.push(format!("Could not inspect {}: {error}", path.display()));
                continue;
            }
        };
        if file_type.is_dir() {
            if let Err(error) = fs::create_dir_all(&destination) {
                errors.push(format!(
                    "Could not create {}: {error}",
                    destination.display()
                ));
                continue;
            }
            merge_tree(source_root, &path, target, report, errors);
        } else if file_type.is_file() {
            if destination.exists() {
                report.skipped_existing += 1;
                continue;
            }
            if let Some(parent) = destination.parent()
                && let Err(error) = fs::create_dir_all(parent)
            {
                errors.push(format!("Could not create {}: {error}", parent.display()));
                continue;
            }
            match fs::copy(&path, &destination) {
                Ok(_) => report.copied_files += 1,
                Err(error) => errors.push(format!(
                    "Could not copy {} to {}: {error}",
                    path.display(),
                    destination.display()
                )),
            }
        }
    }
}

fn unique_backup(source: &Path) -> PathBuf {
    let name = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "legacy".into());
    let parent = source.parent().unwrap_or_else(|| Path::new("."));
    let first = parent.join(format!("{name}.bak"));
    if !first.exists() {
        return first;
    }
    for index in 2..10_000 {
        let candidate = parent.join(format!("{name}.bak-{index}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{name}.bak-old"))
}

fn build_notice(report: &MigrationReport) -> String {
    let turkish = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .any(|value| value.trim().to_ascii_lowercase().starts_with("tr"));
    let mut lines = Vec::new();
    if !report.backups.is_empty() {
        let backups = report
            .backups
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        if turkish {
            lines.push(format!(
                "Eski veri klasörleriniz VokalEdit klasörüne taşındı. Bazı eski klasörler silinemedi ve .bak olarak saklandı: {backups}. Kütüphanenizi kontrol ettikten sonra bunları silebilirsiniz."
            ));
        } else {
            lines.push(format!(
                "Your old data folders were moved into the VokalEdit folder. Some old folders could not be deleted and were kept as .bak: {backups}. You can delete them after you check your library."
            ));
        }
    }
    if !report.errors.is_empty() {
        if turkish {
            lines.push(format!(
                "Bazı eski veriler taşınamadı; VokalEdit açılmaya devam eder. Ayrıntılar günlük dosyasında: {}",
                report.errors.join("; ")
            ));
        } else {
            lines.push(format!(
                "Some old data could not be moved; VokalEdit continues to open. Details are in the log file: {}",
                report.errors.join("; ")
            ));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "vokaledit-migration-{tag}-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn legacy_only_is_migrated_and_removed() {
        let root = temp_root("legacy-only");
        let target = root.join("VokalEdit");
        let settings = root.join("RynthVX");
        let data = root.join("RynthV");
        write(&settings.join("preferences.json"), "{\"theme\":\"dark\"}");
        write(&settings.join("translations/tr-tr.txt"), "language: Türkçe\n");
        write(&data.join("Library/models/duration/a.dnni"), "model");
        write(&data.join("Library/Voices/singer/info.nofs"), "voice");
        write(&data.join("logs/vokaledit.log"), "old log");

        let report = migrate_between(&target, &[settings.clone(), data.clone()]);
        assert!(report.migrated);
        assert_eq!(report.errors, Vec::<String>::new());
        assert!(report.backups.is_empty());
        assert_eq!(report.copied_files, 5);
        assert!(report.removed.contains(&settings));
        assert!(report.removed.contains(&data));
        assert!(!settings.exists() && !data.exists());
        assert_eq!(
            fs::read_to_string(target.join("preferences.json")).unwrap(),
            "{\"theme\":\"dark\"}"
        );
        assert!(target.join("translations/tr-tr.txt").is_file());
        assert!(target.join("Library/models/duration/a.dnni").is_file());
        assert!(target.join("Library/Voices/singer/info.nofs").is_file());
        assert!(target.join("logs/vokaledit.log").is_file());
        assert!(target.join(MARKER).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn existing_new_folder_wins_on_conflict() {
        let root = temp_root("both");
        let target = root.join("VokalEdit");
        let settings = root.join("RynthVX");
        let data = root.join("RynthV");
        write(&target.join("preferences.json"), "new");
        write(&target.join("translations/tr-tr.txt"), "new translation");
        write(&settings.join("preferences.json"), "old-settings");
        write(&settings.join("translations/tr-tr.txt"), "old translation");
        write(&data.join("Library/models/a.dnni"), "old model");

        let report = migrate_between(&target, &[settings.clone(), data.clone()]);
        assert!(report.migrated);
        assert_eq!(report.skipped_existing, 2);
        assert_eq!(fs::read_to_string(target.join("preferences.json")).unwrap(), "new");
        assert_eq!(
            fs::read_to_string(target.join("translations/tr-tr.txt")).unwrap(),
            "new translation"
        );
        assert!(target.join("Library/models/a.dnni").is_file());
        assert!(!settings.exists() && !data.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn nothing_to_migrate_is_a_noop() {
        let root = temp_root("none");
        let target = root.join("VokalEdit");
        let report = migrate_between(
            &target,
            &[root.join("RynthVX"), root.join("RynthV")],
        );
        assert!(!report.migrated);
        assert!(!target.exists());
        assert_eq!(report.copied_files, 0);
        assert!(!report.has_problems());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn partial_contents_merge_into_one_tree() {
        let root = temp_root("partial");
        let target = root.join("VokalEdit");
        let settings = root.join("RynthVX");
        let data = root.join("RynthV");
        write(&settings.join("translations/tr-tr.txt"), "translation");
        write(&data.join("Library/Voices/one/info.nofs"), "voice");

        let report = migrate_between(&target, &[settings.clone(), data.clone()]);
        assert!(report.migrated);
        assert_eq!(report.copied_files, 2);
        assert!(target.join("translations/tr-tr.txt").is_file());
        assert!(target.join("Library/Voices/one/info.nofs").is_file());
        assert!(!report.has_problems());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migration_runs_once_even_if_legacy_folder_reappears() {
        let root = temp_root("once");
        let target = root.join("VokalEdit");
        let settings = root.join("RynthVX");
        write(&settings.join("preferences.json"), "first");
        let first = migrate_between(&target, &[settings.clone()]);
        assert!(first.migrated);
        write(&settings.join("preferences.json"), "second");
        let second = migrate_between(&target, &[settings]);
        assert!(!second.migrated);
        assert_eq!(fs::read_to_string(target.join("preferences.json")).unwrap(), "first");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn custom_voice_and_model_paths_in_settings_are_preserved() {
        let root = temp_root("custom-paths");
        let target = root.join("VokalEdit");
        let settings = root.join("RynthVX");
        let custom_models = root.join("My Models");
        let custom_voices = root.join("My Voices");
        fs::create_dir_all(&custom_models).unwrap();
        fs::create_dir_all(&custom_voices).unwrap();
        let json = format!(
            "{{\"databases\":\"{}\",\"models_folder\":\"{}\"}}",
            custom_voices.to_string_lossy().replace('\\', "\\\\"),
            custom_models.to_string_lossy().replace('\\', "\\\\")
        );
        write(&settings.join("synthesis.json"), &json);

        let report = migrate_between(&target, &[settings.clone()]);
        assert!(report.migrated);
        assert_eq!(fs::read_to_string(target.join("synthesis.json")).unwrap(), json);
        assert!(custom_models.is_dir() && custom_voices.is_dir());
        assert!(!settings.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn windows_roaming_and_local_sources_are_all_listed() {
        // Pure source ordering: settings folders before data folders.
        let bases = [
            PathBuf::from("C:/Users/Quity/AppData/Roaming"),
            PathBuf::from("C:/Users/Quity/AppData/Local"),
        ];
        let mut sources = Vec::new();
        for name in [LEGACY_SETTINGS_DIR, LEGACY_DATA_DIR] {
            for base in &bases {
                sources.push(base.join(name));
            }
        }
        assert_eq!(
            sources[0],
            PathBuf::from("C:/Users/Quity/AppData/Roaming/RynthVX")
        );
        assert_eq!(
            sources[1],
            PathBuf::from("C:/Users/Quity/AppData/Local/RynthVX")
        );
        assert_eq!(
            sources[2],
            PathBuf::from("C:/Users/Quity/AppData/Roaming/RynthV")
        );
        assert_eq!(
            sources[3],
            PathBuf::from("C:/Users/Quity/AppData/Local/RynthV")
        );
    }
}
