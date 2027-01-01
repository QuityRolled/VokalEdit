//! Editable raw `oto.ini` document model.
//!
//! Unlike [`super::utau::parse_oto`], this model keeps row order, duplicate
//! aliases and trailing columns so the in-app editor can rewrite a bank
//! without losing information.

use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OtoEncoding {
    Utf8,
    Utf8Bom,
    ShiftJis,
}

impl OtoEncoding {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 (BOM)",
            Self::ShiftJis => "Shift-JIS",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OtoRow {
    pub filename: String,
    pub alias: String,
    pub offset_ms: f64,
    pub consonant_ms: f64,
    pub cutoff_ms: f64,
    pub preutterance_ms: f64,
    pub overlap_ms: f64,
    pub extra: Vec<String>,
}

impl OtoRow {
    #[allow(dead_code)]
    pub(crate) fn empty() -> Self {
        Self {
            filename: String::new(),
            alias: String::new(),
            offset_ms: 0.0,
            consonant_ms: 0.0,
            cutoff_ms: 0.0,
            preutterance_ms: 0.0,
            overlap_ms: 0.0,
            extra: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct OtoDocument {
    pub encoding: OtoEncoding,
    pub rows: Vec<OtoRow>,
}

/// One row-level validation problem. Labels are English message keys that the
/// UI translates with `i18n::t`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OtoIssue {
    MissingFilename,
    MissingSample(String),
    UnreadableSample(String),
    NonFinite(&'static str),
    EmptyRange,
    DuplicateAlias(String),
}

impl OtoIssue {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::MissingFilename => "File name is empty",
            Self::MissingSample(_) => "Sample file is missing",
            Self::UnreadableSample(_) => "Sample file could not be decoded",
            Self::NonFinite(_) => "Numeric value is not valid",
            Self::EmptyRange => "Offset and cutoff leave no audio",
            Self::DuplicateAlias(_) => "Alias is used more than once",
        }
    }
}

pub(crate) fn detect_encoding(bytes: &[u8]) -> OtoEncoding {
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        OtoEncoding::Utf8Bom
    } else if std::str::from_utf8(bytes).is_ok() {
        OtoEncoding::Utf8
    } else {
        OtoEncoding::ShiftJis
    }
}

fn decode(bytes: &[u8], encoding: OtoEncoding) -> String {
    match encoding {
        OtoEncoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        OtoEncoding::Utf8Bom => {
            let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
            String::from_utf8_lossy(bytes).into_owned()
        }
        OtoEncoding::ShiftJis => encoding_rs::SHIFT_JIS.decode(bytes).0.into_owned(),
    }
}

pub(crate) fn encode_rows(rows: &[OtoRow], encoding: OtoEncoding) -> Result<Vec<u8>, String> {
    let mut text = String::new();
    for row in rows {
        let filename = row.filename.trim().replace('\\', "/");
        let mut fields: Vec<String> = Vec::with_capacity(6 + row.extra.len());
        fields.push(row.alias.trim().to_owned());
        for value in [
            row.offset_ms,
            row.consonant_ms,
            row.cutoff_ms,
            row.preutterance_ms,
            row.overlap_ms,
        ] {
            if !value.is_finite() {
                return Err("Numeric value is not valid".into());
            }
            fields.push(format_number(value));
        }
        fields.extend(row.extra.iter().map(|value| value.trim().to_owned()));
        text.push_str(&filename);
        text.push('=');
        text.push_str(&fields.join(","));
        text.push('\n');
    }
    match encoding {
        OtoEncoding::Utf8 | OtoEncoding::Utf8Bom => {
            let mut bytes = Vec::with_capacity(text.len() + 3);
            if encoding == OtoEncoding::Utf8Bom {
                bytes.extend_from_slice(&[0xef, 0xbb, 0xbf]);
            }
            bytes.extend_from_slice(text.as_bytes());
            Ok(bytes)
        }
        OtoEncoding::ShiftJis => {
            let (bytes, _, had_errors) = encoding_rs::SHIFT_JIS.encode(&text);
            if had_errors {
                return Err("Text contains characters that Shift-JIS cannot encode".into());
            }
            Ok(bytes.into_owned())
        }
    }
}

fn format_number(value: f64) -> String {
    let text = format!("{value}");
    if text == "-0" { "0".to_owned() } else { text }
}

pub(crate) fn parse_rows(text: &str) -> Vec<OtoRow> {
    let mut rows = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((filename, rest)) = line.split_once('=') else {
            continue;
        };
        let filename = filename.trim().replace('\\', "/");
        if filename.is_empty() {
            continue;
        }
        let fields: Vec<&str> = rest.split(',').map(str::trim).collect();
        if fields.is_empty() {
            continue;
        }
        let alias = fields[0].to_owned();
        let number = |index: usize| -> Option<f64> {
            match fields.get(index) {
                None => Some(0.0),
                Some(value) if value.is_empty() => Some(0.0),
                Some(value) => value.parse::<f64>().ok().filter(|number| number.is_finite()),
            }
        };
        let (
            Some(offset_ms),
            Some(consonant_ms),
            Some(cutoff_ms),
            Some(preutterance_ms),
            Some(overlap_ms),
        ) = (number(1), number(2), number(3), number(4), number(5))
        else {
            continue;
        };
        rows.push(OtoRow {
            filename,
            alias,
            offset_ms,
            consonant_ms,
            cutoff_ms,
            preutterance_ms,
            overlap_ms,
            extra: fields.iter().skip(6).map(|value| (*value).to_owned()).collect(),
        });
    }
    rows
}

pub(crate) fn find_oto_path(root: &Path) -> Option<PathBuf> {
    let direct = root.join("oto.ini");
    if direct.is_file() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().eq_ignore_ascii_case("oto.ini") {
            let path = entry.path();
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

pub(crate) fn load_document(root: &Path) -> Result<OtoDocument, String> {
    let path = find_oto_path(root)
        .ok_or_else(|| "This folder has no oto.ini file".to_owned())?;
    let bytes = std::fs::read(&path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if bytes.len() > 32 * 1024 * 1024 {
        return Err("oto.ini is too large".into());
    }
    let encoding = detect_encoding(&bytes);
    let rows = parse_rows(&decode(&bytes, encoding));
    Ok(OtoDocument { encoding, rows })
}

fn normalized_alias(row: &OtoRow) -> String {
    let alias = row.alias.trim();
    if !alias.is_empty() {
        return alias.to_lowercase();
    }
    Path::new(&row.filename)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

fn safe_relative(filename: &str) -> bool {
    let normalized = filename.replace('\\', "/");
    let path = Path::new(&normalized);
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

/// Resolve a bank-relative sample path, matching component names
/// case-insensitively so oto.ini files written on Windows still validate.
fn resolve_sample(root: &Path, filename: &str) -> Option<PathBuf> {
    if !safe_relative(filename) {
        return None;
    }
    let normalized = filename.replace('\\', "/");
    let mut current = root.to_path_buf();
    for part in normalized.split('/').filter(|part| !part.is_empty() && *part != ".") {
        let direct = current.join(part);
        if direct.exists() {
            current = direct;
            continue;
        }
        let entries = std::fs::read_dir(&current).ok()?;
        let mut found = None;
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().eq_ignore_ascii_case(part) {
                found = Some(entry.path());
                break;
            }
        }
        current = found?;
    }
    current.is_file().then_some(current)
}

pub(crate) fn validate_rows(root: &Path, rows: &[OtoRow]) -> Vec<Vec<OtoIssue>> {
    let mut issues = vec![Vec::new(); rows.len()];
    let mut aliases: HashMap<String, Vec<usize>> = HashMap::new();
    // filename (lowercase) -> missing (true = file found, false = missing), duration
    let mut sample_info: HashMap<String, (bool, Option<f64>)> = HashMap::new();

    for (index, row) in rows.iter().enumerate() {
        if row.filename.trim().is_empty() {
            issues[index].push(OtoIssue::MissingFilename);
        }
        for (field, value) in [
            ("offset", row.offset_ms),
            ("consonant", row.consonant_ms),
            ("cutoff", row.cutoff_ms),
            ("preutterance", row.preutterance_ms),
            ("overlap", row.overlap_ms),
        ] {
            if !value.is_finite() {
                issues[index].push(OtoIssue::NonFinite(field));
            }
        }
        let alias = normalized_alias(row);
        if !alias.is_empty() {
            aliases.entry(alias).or_default().push(index);
        }
        if row.filename.trim().is_empty() {
            continue;
        }
        let key = row.filename.replace('\\', "/").to_lowercase();
        let sample = sample_info.entry(key).or_insert_with(|| {
            let Some(path) = resolve_sample(root, &row.filename) else {
                return (false, None);
            };
            (true, wav_duration_seconds(&path))
        });
        if !sample.0 {
            issues[index].push(OtoIssue::MissingSample(row.filename.clone()));
            continue;
        }
        let Some(total) = sample.1 else {
            issues[index].push(OtoIssue::UnreadableSample(row.filename.clone()));
            continue;
        };
        let numeric_ok = row.offset_ms.is_finite() && row.cutoff_ms.is_finite();
        if numeric_ok && total > 0.0 {
            let start = (row.offset_ms.max(0.0) / 1000.0).min(total);
            let end = if row.cutoff_ms < 0.0 {
                (total + row.cutoff_ms / 1000.0).clamp(0.0, total)
            } else if row.cutoff_ms > 0.0 {
                (row.cutoff_ms / 1000.0).clamp(0.0, total)
            } else {
                total
            };
            if end - start <= 1.0 / 48_000.0 {
                issues[index].push(OtoIssue::EmptyRange);
            }
        }
    }

    for (index, row) in rows.iter().enumerate() {
        let alias = normalized_alias(row);
        if alias.is_empty() {
            continue;
        }
        if let Some(indices) = aliases.get(&alias)
            && indices.len() > 1
            && indices.contains(&index)
        {
            issues[index].push(OtoIssue::DuplicateAlias(alias));
        }
    }
    issues
}

/// Read the duration from a PCM WAV header without decoding the whole sample.
/// Compressed or unusual WAV files fall back to the full decoder.
fn wav_duration_seconds(path: &Path) -> Option<f64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 12];
    file.read_exact(&mut head).ok()?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return super::utau::decode_wav(path)
            .ok()
            .filter(|sample| sample.rate > 0)
            .map(|sample| sample.samples.len() as f64 / f64::from(sample.rate));
    }
    let mut byte_rate = None;
    let mut chunk = [0u8; 8];
    loop {
        if file.read_exact(&mut chunk).is_err() {
            return None;
        }
        let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as u64;
        match &chunk[0..4] {
            b"fmt " => {
                let skip = size.min(64) as i64;
                let mut fmt = vec![0u8; skip as usize];
                file.read_exact(&mut fmt).ok()?;
                if fmt.len() >= 12 {
                    byte_rate = Some(u32::from_le_bytes([fmt[8], fmt[9], fmt[10], fmt[11]]));
                }
                if size > skip as u64 {
                    file.seek(SeekFrom::Current((size - skip as u64) as i64)).ok()?;
                }
                if size % 2 == 1 {
                    file.seek(SeekFrom::Current(1)).ok()?;
                }
            }
            b"data" => {
                let rate = byte_rate.filter(|rate| *rate > 0)?;
                if size == 0 || size == 0xFFFF_FFFF {
                    let pos = file.stream_position().ok()?;
                    let len = file.metadata().ok()?.len();
                    return Some((len - pos) as f64 / f64::from(rate));
                }
                return Some(size as f64 / f64::from(rate));
            }
            _ => {
                file.seek(SeekFrom::Current(size as i64 + size as i64 % 2)).ok()?;
            }
        }
    }
}

pub(crate) fn has_issues(issues: &[Vec<OtoIssue>]) -> bool {
    issues.iter().any(|row| !row.is_empty())
}

/// Backup the existing file to `oto.ini.bak`, then write the edited rows in
/// the original encoding. Validation runs before any file is touched.
pub(crate) fn save_document(
    root: &Path,
    rows: &[OtoRow],
    encoding: OtoEncoding,
) -> Result<(), String> {
    let issues = validate_rows(root, rows);
    if has_issues(&issues) {
        return Err("Fix the highlighted rows before saving".into());
    }
    let bytes = encode_rows(rows, encoding)?;
    let path = find_oto_path(root).unwrap_or_else(|| root.join("oto.ini"));
    let original = std::fs::read(&path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let backup_dir = path.parent().unwrap_or(root);
    crate::storage::atomic_write(&backup_dir.join("oto.ini.bak"), &original)?;
    crate::storage::atomic_write(&path, &bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-oto-editor-{name}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 16-bit mono PCM WAV, `millis` long at 8 kHz.
    fn wav_bytes(millis: usize) -> Vec<u8> {
        let rate = 8_000u32;
        let frames = rate as usize * millis / 1000;
        let data_len = (frames * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for index in 0..frames {
            let value = ((index as f32 * 0.25).sin() * 8000.0) as i16;
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn parse_encode_parse_roundtrip_keeps_rows_and_extra_columns() {
        let document = "\
a.wav=a,120,40,-300,100,20\n\
b.wav=,500.5,25.25,-1000,80,15,keep,me\n";
        let rows = parse_rows(document);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].alias, "a");
        assert_eq!(rows[1].alias, "");
        assert_eq!(rows[1].extra, vec!["keep", "me"]);
        let encoded = encode_rows(&rows, OtoEncoding::Utf8).unwrap();
        let again = parse_rows(&String::from_utf8(encoded).unwrap());
        assert_eq!(rows, again);
    }

    #[test]
    fn save_writes_backup_and_new_file_in_original_utf8() {
        let root = temp_dir("save");
        std::fs::write(root.join("a.wav"), wav_bytes(1000)).unwrap();
        let original = b"a.wav=a,0,48,-1000,70,15\n";
        std::fs::write(root.join("oto.ini"), original).unwrap();
        let mut document = load_document(&root).unwrap();
        assert_eq!(document.encoding, OtoEncoding::Utf8);
        document.rows[0].cutoff_ms = -800.0;
        document.rows[0].preutterance_ms = 55.0;
        save_document(&root, &document.rows, document.encoding).unwrap();
        assert_eq!(std::fs::read(root.join("oto.ini.bak")).unwrap(), original);
        let saved = std::fs::read_to_string(root.join("oto.ini")).unwrap();
        assert!(saved.contains("a.wav=a,0,48,-800,55,15"));
        let reloaded = load_document(&root).unwrap();
        assert_eq!(reloaded.rows[0].cutoff_ms, -800.0);
        assert_eq!(reloaded.rows[0].preutterance_ms, 55.0);
    }

    #[test]
    fn validation_reports_duplicate_alias_missing_wav_and_empty_range() {
        let root = temp_dir("validation");
        std::fs::write(root.join("a.wav"), wav_bytes(1000)).unwrap();
        let rows = vec![
            OtoRow { filename: "a.wav".into(), alias: "ka".into(), offset_ms: 0.0, consonant_ms: 0.0, cutoff_ms: 0.0, preutterance_ms: 0.0, overlap_ms: 0.0, extra: vec![] },
            OtoRow { filename: "a.wav".into(), alias: " KA ".into(), offset_ms: 900.0, consonant_ms: 0.0, cutoff_ms: 100.0, preutterance_ms: 0.0, overlap_ms: 0.0, extra: vec![] },
            OtoRow { filename: "missing.wav".into(), alias: "ma".into(), offset_ms: 0.0, consonant_ms: 0.0, cutoff_ms: 0.0, preutterance_ms: 0.0, overlap_ms: 0.0, extra: vec![] },
        ];
        let issues = validate_rows(&root, &rows);
        assert!(issues[0].iter().any(|issue| matches!(issue, OtoIssue::DuplicateAlias(alias) if alias == "ka")));
        assert!(issues[1].iter().any(|issue| matches!(issue, OtoIssue::DuplicateAlias(_))));
        assert!(issues[1].iter().any(|issue| matches!(issue, OtoIssue::EmptyRange)));
        assert!(issues[2].iter().any(|issue| matches!(issue, OtoIssue::MissingSample(name) if name == "missing.wav")));
        assert!(save_document(&root, &rows, OtoEncoding::Utf8).is_err());
        assert!(!root.join("oto.ini.bak").exists());
    }

    #[test]
    fn validation_reports_non_finite_numbers() {
        let root = temp_dir("nonfinite");
        let rows = vec![OtoRow { offset_ms: f64::NAN, ..OtoRow::empty() }];
        let issues = validate_rows(&root, &rows);
        assert!(issues[0].iter().any(|issue| matches!(issue, OtoIssue::NonFinite("offset"))));
        assert!(issues[0].iter().any(|issue| matches!(issue, OtoIssue::MissingFilename)));
    }

    #[test]
    fn shift_jis_encoding_and_bytes_are_preserved() {
        let root = temp_dir("shiftjis");
        std::fs::write(root.join("a.wav"), wav_bytes(1000)).unwrap();
        let original_text = "a.wav=か,10,0,-900,50,10\n";
        let (original_bytes, _, had_errors) = encoding_rs::SHIFT_JIS.encode(original_text);
        assert!(!had_errors);
        let original_bytes = original_bytes.into_owned();
        std::fs::write(root.join("oto.ini"), &original_bytes).unwrap();

        let mut document = load_document(&root).unwrap();
        assert_eq!(document.encoding, OtoEncoding::ShiftJis);
        assert_eq!(document.rows[0].alias, "か");
        document.rows[0].alias = "き".into();
        save_document(&root, &document.rows, document.encoding).unwrap();

        assert_eq!(std::fs::read(root.join("oto.ini.bak")).unwrap(), original_bytes);
        let saved = std::fs::read(root.join("oto.ini")).unwrap();
        assert!(std::str::from_utf8(&saved).is_err());
        let (decoded, _, had_errors) = encoding_rs::SHIFT_JIS.decode(&saved);
        assert!(!had_errors);
        assert!(decoded.contains("a.wav=き,10,0,-900,50,10"));
    }

    #[test]
    fn utf8_bom_is_preserved() {
        let root = temp_dir("utf8bom");
        std::fs::write(root.join("a.wav"), wav_bytes(500)).unwrap();
        let mut original = vec![0xef, 0xbb, 0xbf];
        original.extend_from_slice(b"a.wav=a,0,0,0,0,0\n");
        std::fs::write(root.join("oto.ini"), &original).unwrap();
        let document = load_document(&root).unwrap();
        assert_eq!(document.encoding, OtoEncoding::Utf8Bom);
        save_document(&root, &document.rows, document.encoding).unwrap();
        let saved = std::fs::read(root.join("oto.ini")).unwrap();
        assert!(saved.starts_with(&[0xef, 0xbb, 0xbf]));
    }

    #[test]
    fn render_reader_sees_saved_alias_and_cutoff() {
        let root = temp_dir("render-reads-saved");
        std::fs::write(root.join("a.wav"), wav_bytes(1000)).unwrap();
        std::fs::write(root.join("oto.ini"), "a.wav=old,0,40,-900,80,15\n").unwrap();
        let mut document = load_document(&root).unwrap();
        document.rows[0].alias = "new".into();
        document.rows[0].cutoff_ms = -700.0;
        save_document(&root, &document.rows, document.encoding).unwrap();

        // The renderer's parser reads the file from disk after a reload.
        let bytes = std::fs::read(root.join("oto.ini")).unwrap();
        let aliases = super::super::utau::parse_oto(&bytes);
        let entry = aliases.get("new").expect("new alias is loaded");
        assert_eq!(entry.cutoff_ms, -700.0);
        assert_eq!(entry.consonant_ms, 40.0);
        assert!(!aliases.contains_key("old"));
        let bank = super::super::utau::UtauBank::load(&root).unwrap();
        assert_eq!(bank.info().alias_count, 1);
    }
}
