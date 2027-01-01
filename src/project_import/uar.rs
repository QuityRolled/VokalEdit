//! UTAU `.uar` project archives (ZIP containers with a `.ust` score and a
//! `wav/` folder). Extraction uses the same safe ZIP reader and limits as the
//! UTAU bank installer, but writes only into a private temporary folder.
use super::native;
use crate::synthesis::install::zip::Archive;
use crate::synthesis::voice::utau_install::validate_entry_name;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

/// Maximum total uncompressed size of one `.uar` project archive (4 GiB).
pub(crate) const MAX_UAR_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 50_000;

pub(crate) const RAR_UNSUPPORTED: &str =
    "RAR arşivleri desteklenmiyor. Lütfen zip kullanın.\nRAR archives are not supported. Use a ZIP archive instead.";
pub(crate) const NO_UST: &str =
    "Bu arşivde UST yok: .uar içinde .ust dosyası bulunamadı.\nThis archive has no UST: no .ust file was found in the .uar archive.";
pub(crate) const UAR_OPENED_NOTICE: &str =
    "Proje .uar arşivinden açıldı; wav/ klasörü geçici çalışma klasörüne çıkarıldı. / Project opened from a .uar archive; the wav/ folder was extracted to a temporary working folder.";

pub(crate) fn is_uar_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("uar"))
}

fn is_rar_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("rar"))
}

pub(crate) fn has_rar_signature(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 7];
    std::io::Read::read_exact(&mut file, &mut magic).is_ok()
        && (magic.starts_with(b"Rar!\x1a\x07") || magic == *b"UAR\x00\x00\x00\x00")
}

fn has_zip_signature(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    std::io::Read::read_exact(&mut file, &mut magic).is_ok()
        && matches!(&magic, b"PK\x03\x04" | b"PK\x05\x06" | b"PK\x07\x08")
}

fn damaged(detail: &str) -> String {
    format!("ZIP arşivi bozuk veya geçersiz: {detail}\nThe ZIP archive is damaged or invalid: {detail}")
}

pub(crate) struct UarProject {
    pub temp_dir: PathBuf,
    pub wav_dir: PathBuf,
    pub ust_name: String,
    pub ust_stem: String,
    pub ust_bytes: Vec<u8>,
    pub resolved_paths: BTreeMap<String, String>,
}

struct TempGuard(Option<PathBuf>);

impl TempGuard {
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for TempGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn decode_ust_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let (text, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    text.into_owned()
}

fn normalize_reference(value: &str) -> String {
    value
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .replace('\\', "/")
}

fn is_absolute_reference(value: &str) -> bool {
    let bytes = value.as_bytes();
    value.starts_with('/')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}

/// Resolve a path written inside a UST to the extracted temporary folder.
/// Original UST text is never rewritten; only this mapping holds temp paths.
fn resolve_reference(
    value: &str,
    temp_dir: &Path,
    ust_dir: &str,
    extracted: &[String],
) -> Option<String> {
    let clean = normalize_reference(value);
    let trimmed_clean = clean.trim_end_matches('/');
    if trimmed_clean.is_empty() || clean.contains('\0') {
        return None;
    }
    let absolute = is_absolute_reference(&clean);
    let basename = trimmed_clean.rsplit('/').next().filter(|name| !name.is_empty())?;
    let mut candidates: Vec<PathBuf> = Vec::new();
    if absolute {
        // An old absolute path from the creator's machine: match the file
        // name inside the extracted archive instead.
        for name in extracted {
            if name.rsplit('/').next() == Some(basename) {
                candidates.push(temp_dir.join(name));
            }
        }
    } else {
        let relative = clean.trim_start_matches("./");
        if relative.is_empty() || relative.split('/').any(|part| part == "..") {
            return None;
        }
        if !ust_dir.is_empty() {
            candidates.push(temp_dir.join(ust_dir).join(relative));
        }
        candidates.push(temp_dir.join(relative));
        // A `wav/...` reference may point at a `wav` folder that is one level
        // above the extracted working root (for example `Project/wav/...`).
        if let Some(first) = extracted.iter().find(|name| {
            let lower = name.to_ascii_lowercase();
            let rel_lower = relative.to_ascii_lowercase();
            lower.ends_with(&format!("/{rel_lower}")) || lower == rel_lower
        }) {
            candidates.push(temp_dir.join(first));
        }
    }
    for candidate in candidates {
        if candidate.exists() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    // A relative `wav/...` output path may not exist yet, but its folder does.
    let relative = clean.trim_start_matches("./");
    if !absolute
        && !relative.split('/').any(|part| part == "..")
        && relative
            .split('/')
            .next()
            .is_some_and(|first| first.eq_ignore_ascii_case("wav"))
    {
        let candidate = if ust_dir.is_empty() {
            temp_dir.join(relative)
        } else {
            let nested = temp_dir.join(ust_dir).join(relative);
            if nested.parent().is_some_and(Path::exists) {
                nested
            } else {
                temp_dir.join(relative)
            }
        };
        if candidate.parent().is_some_and(Path::exists) {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

fn resolve_ust_paths(
    text: &str,
    temp_dir: &Path,
    ust_dir: &str,
    extracted: &[String],
) -> BTreeMap<String, String> {
    let mut resolved = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('[') {
            continue;
        }
        let Some((_, value)) = line.split_once('=') else {
            continue;
        };
        let original = value.trim();
        if original.is_empty() {
            continue;
        }
        if let Some(path) = resolve_reference(original, temp_dir, ust_dir, extracted) {
            resolved.insert(original.to_string(), path);
        }
    }
    resolved
}

fn wav_folder_for(temp_dir: &Path, extracted: &[String]) -> PathBuf {
    for name in extracted {
        let parts: Vec<&str> = name.split('/').collect();
        if let Some(index) = parts.iter().position(|part| part.eq_ignore_ascii_case("wav")) {
            let mut folder = temp_dir.to_path_buf();
            for part in &parts[..=index] {
                folder.push(part);
            }
            return folder;
        }
    }
    temp_dir.join("wav")
}

pub(crate) fn extract(path: &Path) -> Result<UarProject, String> {
    extract_with_options(path, MAX_UAR_BYTES, &std::env::temp_dir())
}

pub(crate) fn extract_with_options(
    path: &Path,
    max_bytes: u64,
    base_dir: &Path,
) -> Result<UarProject, String> {
    if is_rar_path(path) || has_rar_signature(path) {
        return Err(RAR_UNSUPPORTED.into());
    }
    if path.is_dir() {
        return Err(damaged(&format!("{} bir klasör, ZIP arşivi değil", path.display())));
    }
    if !path.is_file() {
        return Err(damaged(&format!("{} bulunamadı", path.display())));
    }
    if !has_zip_signature(path) {
        return Err(damaged("PK imzası yok / missing PK signature"));
    }
    let mut archive = Archive::open(path).map_err(|error| damaged(&error))?;
    if archive.entries.len() > MAX_ENTRIES {
        return Err(format!(
            "Arşivde çok fazla giriş var: {} (sınır {MAX_ENTRIES}).\nArchive has too many entries: {} (limit {MAX_ENTRIES}).",
            archive.entries.len(),
            archive.entries.len()
        ));
    }
    for entry in &archive.entries {
        validate_entry_name(&entry.name)?;
    }
    let total = archive
        .entries
        .iter()
        .try_fold(0u64, |sum, entry| sum.checked_add(entry.size))
        .ok_or_else(|| {
            "Arşiv açıldığında çok büyük.\nArchive is too large after extraction.".to_owned()
        })?;
    if total > max_bytes {
        return Err(format!(
            "Arşiv açıldığında çok büyük: {total} bayt (sınır {max_bytes} bayt).\nArchive is too large after extraction: {total} bytes (limit {max_bytes} bytes)."
        ));
    }
    let mut usts: Vec<(usize, String)> = archive
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            !entry.name.ends_with('/') && entry.name.to_ascii_lowercase().ends_with(".ust")
        })
        .map(|(index, entry)| (index, entry.name.clone()))
        .collect();
    if usts.is_empty() {
        return Err(NO_UST.into());
    }
    // Multiple USTs: open the first one in case-insensitive name order.
    usts.sort_by(|left, right| {
        left.1
            .to_lowercase()
            .cmp(&right.1.to_lowercase())
            .then_with(|| left.1.cmp(&right.1))
    });
    let (_, ust_name) = usts[0].clone();

    let mut selection: Vec<(usize, String)> = Vec::new();
    let mut extracted_names: Vec<String> = Vec::new();
    for (index, entry) in archive.entries.iter().enumerate() {
        if entry.name.ends_with('/') {
            continue;
        }
        let normalized = entry.name.replace('\\', "/");
        if normalized
            .split('/')
            .any(|part| part.eq_ignore_ascii_case("wav"))
        {
            extracted_names.push(normalized.clone());
            selection.push((index, normalized));
        }
    }

    let token = uuid::Uuid::new_v4().simple().to_string();
    let temp_dir = base_dir.join(format!("vokaledit-uar-{}-{}", std::process::id(), token));
    fs::create_dir_all(&temp_dir).map_err(|error| {
        format!("Geçici klasör oluşturulamadı: {error}\nCannot create temporary folder: {error}")
    })?;
    let mut guard = TempGuard(Some(temp_dir.clone()));
    let wav_dir = wav_folder_for(&temp_dir, &extracted_names);
    fs::create_dir_all(&wav_dir).map_err(|error| {
        format!("Geçici klasör oluşturulamadı: {error}\nCannot create temporary folder: {error}")
    })?;
    if !selection.is_empty() {
        let cancel = AtomicBool::new(false);
        let completed = archive
            .extract_selected(
                &temp_dir,
                &selection,
                max_bytes,
                &cancel,
                &mut |_, _| {},
            )
            .map_err(|error| damaged(&error))?;
        if !completed {
            return Err("Arşiv çıkarma işlemi iptal edildi.\nArchive extraction was cancelled.".into());
        }
    }
    let ust_bytes = archive
        .read(&ust_name)
        .map_err(|error| damaged(&error))?;
    let text = decode_ust_text(&ust_bytes);
    let ust_dir = ust_name.rfind('/').map(|index| &ust_name[..index]).unwrap_or("");
    let resolved_paths = resolve_ust_paths(&text, &temp_dir, ust_dir, &extracted_names);
    let ust_stem = ust_name
        .rsplit('/')
        .next()
        .unwrap_or(&ust_name)
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(&ust_name)
        .to_string();
    guard.disarm();
    Ok(UarProject {
        temp_dir,
        wav_dir,
        ust_name,
        ust_stem,
        ust_bytes,
        resolved_paths,
    })
}

pub(crate) fn metadata(extracted: &UarProject, source: &Path) -> Value {
    json!({
        "source": source.to_string_lossy(),
        "tempDir": extracted.temp_dir.to_string_lossy(),
        "wavDir": extracted.wav_dir.to_string_lossy(),
        "ust": extracted.ust_name,
        "resolvedPaths": extracted.resolved_paths,
    })
}

/// Parse the UST chosen from an extracted `.uar` archive.
pub(crate) fn parse_ust(extracted: &UarProject, archive_name: &str) -> Result<Value, String> {
    native::parse_ust_bytes(&extracted.ust_bytes, &extracted.ust_stem, archive_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Crc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-uar-test-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Build a stored ZIP with raw names (flags 0), so Shift-JIS names can be
    /// written without the UTF-8 flag.
    fn zip_raw(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
        let mut output = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = output.len() as u32;
            let mut crc = Crc::new();
            crc.update(data);
            let sum = crc.sum();
            output.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            output.extend_from_slice(&20u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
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
            central.extend_from_slice(&0u16.to_le_bytes());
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

    fn uar_file(dir: &Path, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let raw: Vec<(&[u8], &[u8])> = entries
            .iter()
            .map(|(name, data)| (name.as_bytes(), *data))
            .collect();
        let path = dir.join(name);
        fs::write(&path, zip_raw(&raw)).unwrap();
        path
    }

    fn temp_paths(project: &crate::model::Project) -> PathBuf {
        let metadata = project.extra.get("uar").expect("uar metadata");
        PathBuf::from(metadata.get("tempDir").unwrap().as_str().unwrap())
    }

    #[test]
    fn recognizes_uar_projects() {
        assert!(is_uar_path(Path::new("song.UAR")));
        assert!(super::super::supports(Path::new("song.uar")));
        assert!(!is_uar_path(Path::new("song.ust")));
    }

    #[test]
    fn extracts_wav_folder_resolves_ust_paths_and_keeps_all_ust_fields() {
        let dir = temp_dir("open");
        let ust = "[#VERSION]\r\nUST Version1.2\r\n[#SETTING]\r\nTempo=120.00\r\nTracks=1\r\nProjectName=UarSong\r\nVoiceDir=wav/\r\nOutFile=wav/out.wav\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\nFlags=g-5B20Y10H15h5X99\r\nVolume=80\r\nPan=-20\r\nVelocity=130\r\nModulation=55\r\nEnvelope=0,5,35,0,100,100,0,%,0\r\nSample=wav/take.wav\r\n[#0001]\r\nLength=480\r\nLyric=i\r\nNoteNum=62\r\n[#TRACKEND]\r\n";
        let path = uar_file(
            &dir,
            "song.uar",
            &[
                ("song.ust", ust.as_bytes()),
                ("wav/take.wav", b"RIFF....WAVE"),
                ("wav/another.wav", b"RIFF"),
            ],
        );
        let imported = super::super::convert(&path).expect("open uar");
        let project = imported.project;
        assert_eq!(project.tracks[0].name, "song");
        assert_eq!(project.tracks[0].main_group.notes.len(), 2);
        let note = &project.tracks[0].main_group.notes[0];
        assert_eq!(note.attributes.get("utauFlags").and_then(Value::as_str), Some("g-5B20Y10H15h5X99"));
        assert_eq!(note.attributes.get("utauVolume").and_then(Value::as_f64), Some(80.0));
        assert_eq!(note.attributes.get("utauPan").and_then(Value::as_f64), Some(-20.0));
        assert_eq!(note.attributes.get("utauVelocity").and_then(Value::as_f64), Some(130.0));
        assert_eq!(note.attributes.get("utauModulation").and_then(Value::as_f64), Some(55.0));
        assert!(note.attributes.contains_key("utauEnvelope"));
        assert!(note.attributes.get("utauRawLines").is_some());

        let metadata = project.extra.get("uar").expect("uar metadata");
        let wav_dir = PathBuf::from(metadata.get("wavDir").unwrap().as_str().unwrap());
        assert_eq!(wav_dir.file_name().unwrap(), "wav");
        assert!(wav_dir.join("take.wav").is_file());
        assert!(wav_dir.join("another.wav").is_file());
        let resolved = metadata.get("resolvedPaths").unwrap().as_object().unwrap();
        assert_eq!(
            PathBuf::from(resolved.get("wav/take.wav").unwrap().as_str().unwrap()),
            wav_dir.join("take.wav")
        );
        assert_eq!(
            PathBuf::from(resolved.get("wav/").unwrap().as_str().unwrap()),
            wav_dir
        );
        assert!(resolved.contains_key("wav/out.wav"));

        // Saving or exporting does not keep temporary paths permanently.
        let temp = temp_paths(&project);
        let saved = crate::storage::encode_rvp_bytes(&project).unwrap();
        let saved_text = String::from_utf8(saved).unwrap();
        assert!(!saved_text.contains(&temp.to_string_lossy().to_string()));
        let ust_out = dir.join("exported.ust");
        super::super::vocals::export(project.clone(), &ust_out, "ust_text").unwrap();
        let exported = fs::read_to_string(&ust_out).unwrap();
        assert!(exported.contains("Sample=wav/take.wav"));
        assert!(!exported.contains(&temp.to_string_lossy().to_string()));

        let _ = fs::remove_dir_all(&temp);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn multiple_ust_archives_open_first_sorted() {
        let dir = temp_dir("multiple");
        let a = "[#SETTING]\r\nTempo=120\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\n[#TRACKEND]\r\n";
        let b = "[#SETTING]\r\nTempo=120\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=72\r\n[#TRACKEND]\r\n";
        let path = uar_file(
            &dir,
            "multi.uar",
            &[("b.ust", b.as_bytes()), ("a.ust", a.as_bytes())],
        );
        let imported = super::super::convert(&path).unwrap();
        assert_eq!(imported.project.tracks[0].main_group.notes[0].pitch, 60);
        assert_eq!(
            imported.project.extra["uar"]["ust"].as_str(),
            Some("a.ust")
        );
        let _ = fs::remove_dir_all(temp_paths(&imported.project));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsafe_paths_are_rejected() {
        let dir = temp_dir("unsafe");
        let ust = b"[#SETTING]\r\nTempo=120\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\n[#TRACKEND]\r\n";
        for (name, entry) in [
            ("parent.uar", "../evil.ust"),
            ("nested.uar", "wav/../../evil.ust"),
            ("absolute.uar", "/tmp/evil.ust"),
            ("drive.uar", "C:/evil.ust"),
            ("backslash.uar", "..\\evil.ust"),
        ] {
            let path = uar_file(&dir, name, &[(entry, ust)]);
            let base = dir.join(format!("base-{name}"));
            fs::create_dir_all(&base).unwrap();
            let error = extract_with_options(&path, MAX_UAR_BYTES, &base).err().unwrap();
            assert!(
                error.contains("absolute") || error.contains("unsafe") || error.contains("'..'"),
                "{name}: {error}"
            );
            assert_eq!(fs::read_dir(&base).unwrap().count(), 0, "{name}: no partial folder");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn total_size_limit_is_enforced() {
        let dir = temp_dir("limit");
        let ust = b"[#SETTING]\r\nTempo=120\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\n[#TRACKEND]\r\n";
        let path = uar_file(
            &dir,
            "big.uar",
            &[("song.ust", ust), ("wav/big.wav", b"0123456789")],
        );
        let base = dir.join("base");
        fs::create_dir_all(&base).unwrap();
        let error = extract_with_options(&path, 10, &base).err().unwrap();
        assert!(error.contains("too large"), "{error}");
        assert!(error.contains("limit"), "{error}");
        assert_eq!(fs::read_dir(&base).unwrap().count(), 0, "no partial folder is left");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn archive_without_ust_reports_missing_ust_and_leaves_no_folder() {
        let dir = temp_dir("noust");
        let path = uar_file(
            &dir,
            "bank.uar",
            &[("wav/a.wav", b"RIFF"), ("readme.txt", b"no score")],
        );
        let base = dir.join("base");
        fs::create_dir_all(&base).unwrap();
        let error = extract_with_options(&path, MAX_UAR_BYTES, &base).err().unwrap();
        assert!(error.contains("Bu arşivde UST yok"), "{error}");
        assert!(error.contains("no UST"), "{error}");
        assert_eq!(fs::read_dir(&base).unwrap().count(), 0, "no partial folder is left");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shift_jis_entry_names_are_decoded_and_extracted() {
        let dir = temp_dir("sjis");
        let ust = "[#SETTING]\r\nTempo=120\r\nProjectName=曲\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\nSample=wav/あ.wav\r\n[#TRACKEND]\r\n";
        let ust_name = encoding_rs::SHIFT_JIS.encode("曲.ust").0;
        let wav_name = encoding_rs::SHIFT_JIS.encode("wav/あ.wav").0;
        let bytes = zip_raw(&[
            (ust_name.as_ref(), ust.as_bytes()),
            (wav_name.as_ref(), b"RIFF"),
        ]);
        let path = dir.join("sjis.uar");
        fs::write(&path, bytes).unwrap();
        let imported = super::super::convert(&path).expect("open sjis uar");
        let metadata = imported.project.extra.get("uar").unwrap();
        assert_eq!(metadata.get("ust").and_then(Value::as_str), Some("曲.ust"));
        assert_eq!(imported.project.tracks[0].name, "曲");
        let wav_dir = PathBuf::from(metadata.get("wavDir").unwrap().as_str().unwrap());
        assert!(wav_dir.join("あ.wav").is_file());
        let resolved = metadata
            .get("resolvedPaths")
            .and_then(|value| value.get("wav/あ.wav"))
            .and_then(Value::as_str)
            .expect("resolved Shift-JIS wav path");
        assert!(Path::new(resolved).is_file());
        let _ = fs::remove_dir_all(temp_paths(&imported.project));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rar_and_broken_zip_have_clear_errors() {
        let dir = temp_dir("errors");
        let rar = dir.join("song.rar");
        fs::write(&rar, b"Rar!\x1a\x07\x00junk").unwrap();
        let error = super::super::convert(&rar).err().unwrap();
        assert!(error.contains("RAR"), "{error}");
        assert!(error.contains("desteklenmiyor"), "{error}");
        assert!(error.contains("not supported"), "{error}");

        let broken = dir.join("broken.uar");
        fs::write(&broken, b"not a zip archive").unwrap();
        let error = super::super::convert(&broken).err().unwrap();
        assert!(error.contains("ZIP"), "{error}");
        assert!(error.contains("bozuk") || error.contains("damaged"), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }
}
