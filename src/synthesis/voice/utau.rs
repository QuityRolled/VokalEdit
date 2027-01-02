//! UTAU voicebank support: `oto.ini` parsing and alias lookup.
//!
//! This first version reads one sample per note. It does not read pitch bends,
//! CVVC aliases or multiple samples.

use std::{
    collections::BTreeMap,
    fs::File,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};

use crate::synthesis::settings::UtauResamplerQuality;

use super::{
    Result, VoiceCatalogEntry, VoiceConfiguration, VoiceError, VoiceFamily,
    standard::{StdResources, StdVoice},
};

#[derive(Clone, Debug, Serialize)]
pub(crate) struct OtoEntry {
    pub filename: String,
    pub alias: String,
    pub offset_ms: f64,
    #[allow(dead_code)]
    pub consonant_ms: f64,
    pub cutoff_ms: f64,
    pub preutterance_ms: f64,
    pub overlap_ms: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct DecodedSample {
    pub samples: Vec<f32>,
    pub rate: u32,
    /// True when every decoded frame is below the audible silence threshold.
    pub silent: bool,
}

/// Read-only summary of a loaded UTAU voicebank for the Bank Info panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UtauBankInfo {
    pub name: String,
    pub path: PathBuf,
    pub sample_count: usize,
    pub alias_count: usize,
    pub presamp_ini: bool,
    pub wordlist_txt: bool,
    pub prefix_map: bool,
    pub multi_sample: bool,
    pub bank_type: UtauBankType,
    pub languages: Vec<String>,
}

/// Alias layout of a UTAU bank, detected from oto.ini aliases.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UtauBankType {
    Cv,
    Vcv,
    Cvvc,
}

impl UtauBankType {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Cv => "CV",
            Self::Vcv => "VCV",
            Self::Cvvc => "CVVC",
        }
    }
}

/// Neighbour notes used to build VCV/CVVC aliases.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct UtauNoteContext<'a> {
    pub lyric: &'a str,
    pub phonemes: &'a str,
    pub previous_lyric: Option<&'a str>,
    pub previous_phonemes: Option<&'a str>,
    pub next_lyric: Option<&'a str>,
    pub next_phonemes: Option<&'a str>,
}

/// Result of resolving one note through the bank's alias layout.
#[derive(Clone, Debug)]
pub(crate) struct ResolvedUtauNote {
    pub alias: String,
    pub filename: String,
    pub offset_ms: f64,
    #[allow(dead_code)]
    pub consonant_ms: f64,
    pub cutoff_ms: f64,
    pub preutterance_ms: f64,
    pub overlap_ms: f64,
    pub mapping: Option<String>,
}

/// Why a UTAU note may render silently or fail. Purely informational; the
/// renderer keeps its own error behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UtauDiagnosisWarning {
    AliasNotFound,
    SampleMissing,
    SampleInvalid,
    SampleSilent,
    RangeEmpty,
}

impl UtauDiagnosisWarning {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::AliasNotFound => "UTAU alias not found for this lyric and pitch",
            Self::SampleMissing => "UTAU sample file is missing",
            Self::SampleInvalid => "UTAU sample could not be decoded",
            Self::SampleSilent => "UTAU sample is silent",
            Self::RangeEmpty => "UTAU offset and cutoff leave no audio",
        }
    }
}

/// Resolved oto.ini data for one lyric and pitch, used by UST export.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UtauNoteDetails {
    pub alias: String,
    pub prefix: String,
    pub suffix: String,
    pub preutterance_ms: f64,
    pub overlap_ms: f64,
}

/// Read-only note resolution report for the Render Diagnosis panel.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UtauNoteDiagnosis {
    pub lyric: String,
    pub alias: Option<String>,
    pub sample: Option<String>,
    pub raw_flags: String,
    pub applied_flags: Vec<String>,
    pub quality: UtauResamplerQuality,
    pub warnings: Vec<UtauDiagnosisWarning>,
    pub detail: Option<String>,
    pub mapping: Option<String>,
}

/// `presamp.ini` / wordlist lyric-to-alias mappings and default prefix/suffix.
#[derive(Clone, Debug, Default)]
pub(crate) struct Presamp {
    aliases: BTreeMap<String, Vec<String>>,
    prefix: String,
    suffix: String,
}

/// One `prefix.map` row: the note name range and the prefix/suffix to apply.
#[derive(Clone, Debug)]
struct PrefixRow {
    pitch: Option<i32>,
    prefix: String,
    suffix: String,
    raw: String,
    explicit: bool,
}

/// `prefix.map`: lyric + note pitch -> prefix/suffix for multi-sample banks.
#[derive(Clone, Debug, Default)]
pub(crate) struct PrefixMap {
    rows: BTreeMap<String, Vec<PrefixRow>>,
}

impl PrefixRow {
    fn candidates(&self, alias: &str) -> Vec<String> {
        let mut values = Vec::new();
        let mut push = |value: String| {
            if !value.trim().is_empty() && !values.contains(&value) {
                values.push(value);
            }
        };
        if self.explicit || !self.prefix.is_empty() || !self.suffix.is_empty() {
            push(format!("{}{}{}", self.prefix, alias, self.suffix));
            if !self.explicit && !self.prefix.is_empty() {
                push(format!("{alias}{}", self.prefix));
            }
        }
        if !self.explicit && !self.raw.is_empty() {
            push(self.raw.clone());
        }
        values
    }
}

impl PrefixMap {
    /// Parse a `prefix.map` body. Rows are `lyric pitch prefix*suffix`
    /// (whitespace, tab or comma separated). Unknown lines are skipped.
    pub(crate) fn parse(bytes: &[u8]) -> Self {
        let text = decode_text(bytes);
        let mut map = BTreeMap::<String, Vec<PrefixRow>>::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty()
                || line.starts_with('#')
                || line.starts_with(';')
                || line.starts_with("//")
            {
                continue;
            }
            let fields: Vec<&str> = line
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|field| !field.is_empty())
                .collect();
            if fields.len() < 3 {
                continue;
            }
            let key = normalize_alias(fields[0]);
            if key.is_empty() {
                continue;
            }
            let pitch = parse_pitch(fields[1]);
            let value = fields[2..].join(" ");
            if value.is_empty() {
                continue;
            }
            let mut row = parse_prefix_value(&value);
            row.pitch = pitch;
            map.entry(key).or_default().push(row);
        }
        Self { rows: map }
    }

    fn select(&self, key: &str, midi: i32) -> Option<&PrefixRow> {
        let normalized = normalize_alias(key);
        let rows = self
            .rows
            .get(&normalized)
            .or_else(|| self.rows.get("*"))?;
        let mut best: Option<(i32, &PrefixRow)> = None;
        for row in rows {
            if let Some(pitch) = row.pitch {
                let distance = (pitch - midi).abs();
                if best.is_none_or(|(current, _)| distance < current) {
                    best = Some((distance, row));
                }
            }
        }
        best.map(|(_, row)| row)
            .or_else(|| rows.iter().find(|row| row.pitch.is_none()))
    }
}

fn parse_pitch(value: &str) -> Option<i32> {
    let value = value.trim();
    if value.is_empty() || matches!(value, "*" | "-") {
        return None;
    }
    if let Ok(number) = value.parse::<i32>() {
        return (0..=127).contains(&number).then_some(number);
    }
    let mut chars = value.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let base = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let mut rest = chars.as_str();
    let mut accidental = 0;
    if let Some(next) = rest.chars().next() {
        if next == '#' {
            accidental = 1;
            rest = &rest[1..];
        } else if matches!(next, 'b' | 'B') {
            accidental = -1;
            rest = &rest[1..];
        }
    }
    let octave: i32 = rest.parse().ok()?;
    let midi = (octave + 1) * 12 + base + accidental;
    (0..=127).contains(&midi).then_some(midi)
}

fn parse_prefix_value(value: &str) -> PrefixRow {
    if let Some((prefix, suffix)) = value.split_once('*') {
        return PrefixRow {
            pitch: None,
            prefix: prefix.trim().to_owned(),
            suffix: suffix.trim().to_owned(),
            raw: value.to_owned(),
            explicit: true,
        };
    }
    if let Some((prefix, suffix)) = value.split_once(',') {
        return PrefixRow {
            pitch: None,
            prefix: prefix.trim().to_owned(),
            suffix: suffix.trim().to_owned(),
            raw: value.to_owned(),
            explicit: true,
        };
    }
    PrefixRow {
        pitch: None,
        prefix: value.to_owned(),
        suffix: String::new(),
        raw: value.to_owned(),
        explicit: false,
    }
}

impl Presamp {
    /// Parse a `presamp.ini` or wordlist body. `[alias]`, `[aliases]`,
    /// `[word]`, `[wordlist]` and `[lyric]` sections map a lyric to one or
    /// more oto.ini aliases. Root lines without a section are read as
    /// wordlist entries (`lyric=alias`, `lyric,alias` or tab/space separated).
    pub(crate) fn parse(bytes: &[u8]) -> Self {
        let text = decode_text(bytes);
        let mut result = Self::default();
        let mut section = String::new();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty()
                || line.starts_with(';')
                || line.starts_with('#')
                || line.starts_with("//")
            {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_lowercase();
                continue;
            }
            let in_alias_section = section.contains("alias")
                || section.contains("word")
                || section.contains("lyric");
            if matches!(section.as_str(), "presamp" | "setting" | "settings" | "option" | "options")
                || section.is_empty()
            {
                if let Some((key, value)) = line.split_once('=') {
                    let key = key.trim();
                    let lower = key.to_lowercase();
                    if matches!(
                        lower.as_str(),
                        "prefix" | "suffix" | "default_prefix" | "default_suffix"
                    ) {
                        let value = value.trim().to_owned();
                        match lower.as_str() {
                            "prefix" | "default_prefix" => result.prefix = value,
                            _ => result.suffix = value,
                        }
                        continue;
                    }
                    if !in_alias_section
                        && !section.is_empty()
                        && matches!(lower.as_str(), "version" | "vowel" | "consonant" | "priority")
                    {
                        continue;
                    }
                }
            }
            if !in_alias_section && section.is_empty() {
                if parse_wordlist_line(line, &mut result.aliases) {
                    continue;
                }
            }
            if in_alias_section || section.is_empty() {
                if let Some((key, value)) = line.split_once('=') {
                    let key = normalize_alias(key);
                    if !key.is_empty() {
                        let values: Vec<String> = value
                            .split([',', '|'])
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .map(str::to_owned)
                            .collect();
                        if !values.is_empty() {
                            result.aliases.entry(key).or_default().extend(values);
                        }
                    }
                }
            }
        }
        result
    }

    pub(crate) fn mapped(&self, lyric: &str) -> Option<&[String]> {
        self.aliases
            .get(&normalize_alias(lyric))
            .map(Vec::as_slice)
    }

    pub(crate) fn apply_default(&self, alias: &str) -> Option<String> {
        if self.prefix.is_empty() && self.suffix.is_empty() {
            return None;
        }
        Some(format!("{}{}{}", self.prefix, alias, self.suffix))
    }
}

fn parse_wordlist_line(line: &str, aliases: &mut BTreeMap<String, Vec<String>>) -> bool {
    for separator in ['=', ',', '\t'] {
        if let Some((key, value)) = line.split_once(separator) {
            let key = normalize_alias(key);
            let values: Vec<String> = value
                .split(['|', ','])
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .collect();
            if key.is_empty() || values.is_empty() {
                return false;
            }
            aliases.entry(key).or_default().extend(values);
            return true;
        }
    }
    if let Some((key, value)) = line.split_once(char::is_whitespace) {
        let key = normalize_alias(key);
        let values: Vec<String> = value
            .split_whitespace()
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect();
        if key.is_empty() || values.is_empty() {
            return false;
        }
        aliases.entry(key).or_default().extend(values);
        return true;
    }
    false
}

fn find_optional(root: &Path, name: &str) -> Option<PathBuf> {
    let direct = root.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let filename = entry.file_name();
        if filename.to_string_lossy().eq_ignore_ascii_case(name) {
            let path = entry.path();
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

#[allow(dead_code)]
fn read_optional(root: &Path, name: &str) -> Option<Vec<u8>> {
    find_optional(root, name).and_then(|path| std::fs::read(path).ok())
}

fn count_wav_files(root: &Path) -> usize {
    let mut count = 0usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                stack.push(entry.path());
            } else if file_type.is_file()
                && entry
                    .path()
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
            {
                count += 1;
            }
        }
    }
    count
}

fn detected_languages(aliases: &BTreeMap<String, OtoEntry>, presamp: Option<&Presamp>) -> Vec<String> {
    let mut has_kana = false;
    let mut has_hangul = false;
    let mut has_han = false;
    let mut has_latin = false;
    let mut scan = |text: &str| {
        for ch in text.chars() {
            if matches!(ch, '\u{3040}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9d}') {
                has_kana = true;
            } else if matches!(ch, '\u{ac00}'..='\u{d7af}' | '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}') {
                has_hangul = true;
            } else if matches!(ch, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}') {
                has_han = true;
            } else if ch.is_ascii_alphabetic() {
                has_latin = true;
            }
        }
    };
    for entry in aliases.values() {
        scan(&entry.alias);
    }
    if let Some(presamp) = presamp {
        for (key, values) in &presamp.aliases {
            scan(key);
            for value in values {
                scan(value);
            }
        }
        scan(&presamp.prefix);
        scan(&presamp.suffix);
    }
    let mut languages = Vec::new();
    if has_kana || (!has_hangul && !has_han && !has_latin) {
        languages.push("japanese".to_owned());
    }
    if has_hangul {
        languages.push("korean".to_owned());
    }
    if has_han {
        languages.push("mandarin".to_owned());
    }
    if has_latin {
        languages.push("english".to_owned());
    }
    // The UTAU renderer always has the Turkish alias adapter available.
    languages.push("turkish".to_owned());
    languages
}

fn format_applied_flags(raw: &str) -> Vec<String> {
    parse_flags(raw)
        .into_iter()
        .map(|(flag, value)| {
            if value == 0.0 {
                flag.to_string()
            } else if value.fract() == 0.0 {
                format!("{flag}{}", value as i64)
            } else {
                format!("{flag}{value}")
            }
        })
        .collect()
}

const MAX_CONFIG_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(crate) struct UtauBank {
    pub root: PathBuf,
    pub name: String,
    aliases: BTreeMap<String, OtoEntry>,
    presamp: Option<Presamp>,
    prefix_map: Option<PrefixMap>,
    samples: Arc<Mutex<BTreeMap<String, Option<Arc<DecodedSample>>>>>,
    info: UtauBankInfo,
    icon_path: Option<PathBuf>,
    portrait_path: Option<PathBuf>,
}

pub(crate) fn is_bank(path: &Path) -> bool {
    path.is_dir() && path.join("oto.ini").is_file()
}

fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    let (text, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    text.into_owned()
}

fn normalize_alias(alias: &str) -> String {
    alias
        .trim()
        .chars()
        .map(normalize_kana)
        .collect::<String>()
        .to_lowercase()
}

fn is_bare_vowel(token: &str) -> bool {
    matches!(token, "a" | "i" | "u" | "e" | "o")
}

fn is_bare_consonant(token: &str) -> bool {
    matches!(
        token,
        "k" | "g" | "s" | "z" | "t" | "d" | "n" | "h" | "b" | "p" | "m" | "y" | "r"
            | "w" | "f" | "v" | "j" | "q" | "c" | "sh" | "ch" | "ts" | "ky" | "gy" | "ny"
            | "hy" | "by" | "py" | "my" | "ry" | "cl"
    )
}

fn contains_kana(token: &str) -> bool {
    token.chars().any(|ch| {
        matches!(ch, '\u{3040}'..='\u{30ff}' | '\u{ff66}'..='\u{ff9f}')
    })
}

/// Detect the alias layout from the aliases that make up the bank.
/// VCV rows are `vowel/N/- + mora`; CVVC rows are `consonant + vowel`
/// transitions or `vowel + consonant` VC endings.
pub(crate) fn detect_bank_type(aliases: &BTreeMap<String, OtoEntry>) -> UtauBankType {
    let mut vcv = 0usize;
    let mut cvvc = 0usize;
    for alias in aliases.values().map(|entry| entry.alias.as_str()) {
        let raw: Vec<&str> = alias.split_whitespace().collect();
        if raw.len() < 2 {
            continue;
        }
        let first = raw[0].to_lowercase();
        let second = raw[1].to_lowercase();
        let first = first.as_str();
        let second = second.as_str();
        if is_bare_vowel(first) || first == "-" {
            if is_bare_consonant(second) {
                cvvc += 1;
            } else {
                vcv += 1;
            }
        } else if first == "n" {
            // `N か` is the VCV ん row; `n か` (lowercase) is the CVVC
            // transition form. `n a`/`a n` are CVVC either way.
            if raw[0] == "N" && !is_bare_consonant(second) && !is_bare_vowel(second) {
                vcv += 1;
            } else {
                cvvc += 1;
            }
        } else if is_bare_consonant(first) || !contains_kana(first) {
            if is_bare_vowel(second) {
                cvvc += 1;
            }
        }
    }
    let total = aliases.len();
    if vcv > cvvc && vcv * 2 >= total {
        UtauBankType::Vcv
    } else if cvvc > vcv && cvvc * 2 >= total {
        UtauBankType::Cvvc
    } else {
        UtauBankType::Cv
    }
}

fn safe_relative(path: &Path) -> bool {
    path.components().all(|component| {
        matches!(component, Component::Normal(_) | Component::CurDir)
    })
}

/// Parse an `oto.ini` body. Unknown or malformed lines are skipped.
pub(crate) fn parse_oto(bytes: &[u8]) -> BTreeMap<String, OtoEntry> {
    let text = decode_text(bytes);
    let mut entries = BTreeMap::new();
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
        let mut alias = fields[0].to_owned();
        if alias.is_empty() {
            alias = Path::new(&filename)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .to_owned();
        }
        if alias.is_empty() {
            continue;
        }
        let number = |index: usize, default: f64| -> Option<f64> {
            match fields.get(index) {
                None => Some(default),
                Some(value) if value.is_empty() => Some(default),
                Some(value) => value.parse::<f64>().ok().filter(|number| number.is_finite()),
            }
        };
        let (Some(offset_ms), Some(consonant_ms), Some(cutoff_ms), Some(preutterance_ms), Some(overlap_ms)) = (
            number(1, 0.0),
            number(2, 0.0),
            number(3, 0.0),
            number(4, 0.0),
            number(5, 0.0),
        ) else {
            continue;
        };
        let key = normalize_alias(&alias);
        entries.entry(key).or_insert(OtoEntry {
            filename,
            alias,
            offset_ms,
            consonant_ms,
            cutoff_ms,
            preutterance_ms,
            overlap_ms,
        });
    }
    entries
}

/// Resolve one `oto.ini` source range in seconds.
///
/// UTAU/OpenUtau semantics: a negative cutoff ends `|cutoff|` ms after the
/// offset; a positive cutoff trims that many ms from the end of the file.
pub(crate) fn oto_range_seconds(offset_ms: f64, cutoff_ms: f64, total: f64) -> (f64, f64) {
    let offset_ms = offset_ms.max(0.0);
    let start = (offset_ms / 1000.0).clamp(0.0, total);
    let end = if cutoff_ms < 0.0 {
        (offset_ms - cutoff_ms) / 1000.0
    } else if cutoff_ms > 0.0 {
        total - cutoff_ms / 1000.0
    } else {
        total
    };
    (start, end.clamp(0.0, total))
}

fn safe_bank_file(root: &Path, value: &str) -> Option<PathBuf> {
    let value = value.trim().trim_matches('"').trim();
    if value.is_empty() {
        return None;
    }
    let relative = Path::new(value);
    if !safe_relative(relative) || relative.is_absolute() {
        return None;
    }
    let path = root.join(relative);
    path.is_file().then_some(path)
}

/// Read `character.txt` (Shift-JIS) and `character.yaml` (UTF-8) artwork paths.
fn bank_artwork(root: &Path, icon_field: &mut Option<String>, portrait_field: &mut Option<String>) {
    if let Ok(bytes) = std::fs::read(root.join("character.txt"))
        && bytes.len() <= MAX_CONFIG_BYTES
    {
        let text = decode_text(&bytes);
        for line in text.lines() {
            let Some((key, value)) = line.trim().split_once('=') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().trim_matches('"').trim();
            if value.is_empty() {
                continue;
            }
            if matches!(key.as_str(), "image" | "icon") && icon_field.is_none() {
                *icon_field = Some(value.to_owned());
            } else if key == "portrait" && portrait_field.is_none() {
                *portrait_field = Some(value.to_owned());
            }
        }
    }
    if let Ok(bytes) = std::fs::read(root.join("character.yaml"))
        && bytes.len() <= MAX_CONFIG_BYTES
    {
        let text = decode_text(&bytes);
        for line in text.lines() {
            let line = line.trim().trim_start_matches('\u{feff}');
            if line.is_empty() || line.starts_with('#') || line.starts_with('-') {
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().trim_matches('"').trim_matches('\'').trim();
            if value.is_empty() {
                continue;
            }
            if matches!(key.as_str(), "portrait" | "image") && portrait_field.is_none() {
                *portrait_field = Some(value.to_owned());
            } else if key == "icon" && icon_field.is_none() {
                *icon_field = Some(value.to_owned());
            }
        }
    }
}

impl UtauBank {
    pub(crate) fn load(root: &Path) -> Result<Self> {
        if !is_bank(root) {
            return Err(VoiceError::new(
                "Select a UTAU voicebank folder that contains oto.ini",
            ));
        }
        let root = root.canonicalize()?;
        let bytes = std::fs::read(root.join("oto.ini"))?;
        if bytes.len() > 32 * 1024 * 1024 {
            return Err(VoiceError::new("oto.ini is too large"));
        }
        let aliases = parse_oto(&bytes);
        if aliases.is_empty() {
            return Err(VoiceError::new("oto.ini contains no usable voice entries"));
        }
        let presamp_file = find_optional(&root, "presamp.ini");
        let wordlist_file = find_optional(&root, "wordlist.txt");
        let prefix_map_file = find_optional(&root, "prefix.map");
        let mut presamp = presamp_file
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .filter(|bytes| bytes.len() <= MAX_CONFIG_BYTES)
            .map(|bytes| Presamp::parse(&bytes));
        if let Some(wordlist) = wordlist_file
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .filter(|bytes| bytes.len() <= MAX_CONFIG_BYTES)
        {
            let parsed = Presamp::parse(&wordlist);
            let target = presamp.get_or_insert_with(Presamp::default);
            for (key, values) in parsed.aliases {
                target.aliases.entry(key).or_default().extend(values);
            }
            if target.prefix.is_empty() {
                target.prefix = parsed.prefix;
            }
            if target.suffix.is_empty() {
                target.suffix = parsed.suffix;
            }
        }
        let prefix_map = prefix_map_file
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .filter(|bytes| bytes.len() <= MAX_CONFIG_BYTES)
            .map(|bytes| PrefixMap::parse(&bytes));
        let name = root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let distinct_samples = aliases
            .values()
            .map(|entry| entry.filename.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let info = UtauBankInfo {
            name: name.clone(),
            path: root.clone(),
            sample_count: count_wav_files(&root),
            alias_count: aliases.len(),
            presamp_ini: presamp_file.is_some(),
            wordlist_txt: wordlist_file.is_some(),
            prefix_map: prefix_map_file.is_some(),
            multi_sample: distinct_samples > 1 || prefix_map.is_some(),
            bank_type: detect_bank_type(&aliases),
            languages: detected_languages(&aliases, presamp.as_ref()),
        };
        let mut icon_field = None;
        let mut portrait_field = None;
        bank_artwork(&root, &mut icon_field, &mut portrait_field);
        let icon_path = icon_field
            .as_deref()
            .and_then(|value| safe_bank_file(&root, value))
            .or_else(|| {
                ["character.bmp", "icon.bmp"]
                    .into_iter()
                    .map(|name| root.join(name))
                    .find(|path| path.is_file())
            });
        let portrait_path = portrait_field
            .as_deref()
            .and_then(|value| safe_bank_file(&root, value))
            .or_else(|| {
                ["character.png", "portrait.png"]
                    .into_iter()
                    .map(|name| root.join(name))
                    .find(|path| path.is_file())
            });
        Ok(Self {
            name,
            root,
            aliases,
            presamp,
            prefix_map,
            samples: Arc::new(Mutex::new(BTreeMap::new())),
            info,
            icon_path,
            portrait_path,
        })
    }

    pub(crate) fn info(&self) -> &UtauBankInfo {
        &self.info
    }

    pub(crate) fn artwork_paths(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        (self.icon_path.clone(), self.portrait_path.clone())
    }

    /// Resolve the oto.ini entry plus prefix/suffix affixes for one note.
    /// Read-only; used by UST export to fill PreUtterance, VoiceOverlap and
    /// the prefix/suffix fields.
    pub(crate) fn note_details(
        &self,
        lyric: &str,
        phonemes: &str,
        turkish: bool,
        midi: i32,
    ) -> Option<UtauNoteDetails> {
        let candidates = alias_candidates(lyric, phonemes, turkish);
        let context = UtauNoteContext { lyric, phonemes, ..Default::default() };
        let entry = self.resolve_note(&candidates, midi, &context)?;
        let (prefix, suffix) = self.selected_affixes(&candidates, midi);
        Some(UtauNoteDetails {
            alias: entry.alias,
            prefix,
            suffix,
            preutterance_ms: entry.preutterance_ms,
            overlap_ms: entry.overlap_ms,
        })
    }

    fn selected_affixes(&self, candidates: &[String], midi: i32) -> (String, String) {
        if let Some(prefix_map) = &self.prefix_map {
            let mut keys = Vec::<String>::new();
            for candidate in candidates {
                let normalized = normalize_alias(candidate);
                if !normalized.is_empty() && !keys.contains(&normalized) {
                    keys.push(normalized);
                }
                if let Some(presamp) = &self.presamp {
                    for (key, values) in &presamp.aliases {
                        if values.iter().any(|value| normalize_alias(value) == normalize_alias(candidate))
                            && !keys.contains(key)
                        {
                            keys.push(key.clone());
                        }
                    }
                }
            }
            for key in keys {
                if let Some(row) = prefix_map.select(&key, midi)
                    && (!row.prefix.is_empty() || !row.suffix.is_empty())
                {
                    return (row.prefix.clone(), row.suffix.clone());
                }
            }
        }
        if let Some(presamp) = &self.presamp
            && (!presamp.prefix.is_empty() || !presamp.suffix.is_empty())
        {
            return (presamp.prefix.clone(), presamp.suffix.clone());
        }
        (String::new(), String::new())
    }

    /// Build a read-only render diagnosis for one note. This never changes
    /// render state and uses the same alias resolution and sample decoding as
    /// the UTAU renderer.
    #[allow(dead_code)]
    pub(crate) fn diagnose_note(
        &self,
        lyric: &str,
        phonemes: &str,
        turkish: bool,
        midi: i32,
        flags_raw: &str,
        quality: UtauResamplerQuality,
    ) -> UtauNoteDiagnosis {
        let context = UtauNoteContext { lyric, phonemes, ..Default::default() };
        self.diagnose_note_in_context(lyric, phonemes, turkish, midi, flags_raw, quality, &context)
    }

    pub(crate) fn diagnose_note_in_context(
        &self,
        lyric: &str,
        phonemes: &str,
        turkish: bool,
        midi: i32,
        flags_raw: &str,
        quality: UtauResamplerQuality,
        context: &UtauNoteContext,
    ) -> UtauNoteDiagnosis {
        let mut warnings = Vec::new();
        let mut detail = None;
        let candidates = alias_candidates(lyric, phonemes, turkish);
        let alias = self.resolve_note(&candidates, midi, context);
        let mut alias_name = None;
        let mut sample_name = None;
        let mut mapping = None;
        if let Some(oto) = alias {
            alias_name = Some(oto.alias.clone());
            sample_name = Some(oto.filename.clone());
            mapping = oto.mapping.clone();
            match self.sample_path(&oto.filename) {
                Err(error) => {
                    let message = error.to_string();
                    if message.contains("missing") {
                        warnings.push(UtauDiagnosisWarning::SampleMissing);
                    } else {
                        warnings.push(UtauDiagnosisWarning::SampleInvalid);
                    }
                    detail = Some(message);
                }
                Ok(_) => match self.sample(&oto.filename) {
                    Err(error) => {
                        warnings.push(UtauDiagnosisWarning::SampleInvalid);
                        detail = Some(error.to_string());
                    }
                    Ok(sample) => {
                        if sample.silent {
                            warnings.push(UtauDiagnosisWarning::SampleSilent);
                        }
                        let total = sample.samples.len() as f64 / f64::from(sample.rate);
                        let (source_start, source_end) =
                            oto_range_seconds(oto.offset_ms, oto.cutoff_ms, total);
                        if source_end <= source_start + 1.0 / f64::from(sample.rate) {
                            warnings.push(UtauDiagnosisWarning::RangeEmpty);
                        }
                    }
                },
            }
        } else {
            warnings.push(UtauDiagnosisWarning::AliasNotFound);
        }
        UtauNoteDiagnosis {
            lyric: lyric.to_owned(),
            alias: alias_name,
            sample: sample_name,
            raw_flags: flags_raw.to_owned(),
            applied_flags: format_applied_flags(flags_raw),
            quality,
            warnings,
            detail,
            mapping,
        }
    }

    pub(crate) fn find_alias(&self, candidates: &[String]) -> Option<&OtoEntry> {
        candidates
            .iter()
            .find_map(|candidate| self.aliases.get(&normalize_alias(candidate)))
    }

    /// Resolve a note's base alias candidates through `presamp.ini`,
    /// `wordlist.txt` and `prefix.map` for the given MIDI pitch. Mappings that
    /// select a missing oto entry fall back to the plain alias candidates.
    pub(crate) fn resolve_alias(&self, candidates: &[String], midi: i32) -> Option<&OtoEntry> {
        let mut ordered = Vec::<String>::new();
        let mut push = |value: String| {
            let normalized = normalize_alias(&value);
            if !normalized.is_empty() && !ordered.iter().any(|item| *item == normalized) {
                ordered.push(normalized);
            }
        };
        let mapped_values: Vec<(usize, Vec<String>)> = candidates
            .iter()
            .enumerate()
            .filter_map(|(index, lyric)| {
                self.presamp
                    .as_ref()
                    .and_then(|presamp| presamp.mapped(lyric))
                    .map(|values| (index, values.to_vec()))
            })
            .collect();
        for (_, values) in &mapped_values {
            for value in values {
                if let Some(default) = self
                    .presamp
                    .as_ref()
                    .and_then(|presamp| presamp.apply_default(value))
                {
                    push(default);
                }
                push(value.clone());
            }
        }
        for candidate in candidates {
            if let Some(values) = self
                .presamp
                .as_ref()
                .and_then(|presamp| presamp.mapped(candidate))
            {
                for value in values {
                    self.push_prefixed(&mut push, value, midi);
                }
            }
        }
        for candidate in candidates {
            self.push_prefixed(&mut push, candidate, midi);
        }
        for candidate in candidates {
            if let Some(default) = self
                .presamp
                .as_ref()
                .and_then(|presamp| presamp.apply_default(candidate))
            {
                push(default);
            }
            push(candidate.clone());
        }
        let normalized: Vec<String> = ordered.into_iter().collect();
        self.find_alias(&normalized)
    }

    /// Resolve a note using the bank's alias layout (CV, VCV or CVVC).
    /// The existing CV/presamp/prefix.map path remains the fallback.
    pub(crate) fn resolve_note(
        &self,
        candidates: &[String],
        midi: i32,
        context: &UtauNoteContext,
    ) -> Option<ResolvedUtauNote> {
        let base = self.resolve_alias(candidates, midi);
        let current = mora_info(context.lyric, context.phonemes);
        let forms = current
            .as_ref()
            .map(|info| info.forms.clone())
            .unwrap_or_else(|| {
                let lyric = context.lyric.trim().to_lowercase();
                (!lyric.is_empty()).then_some(lyric).into_iter().collect()
            });
        let previous = context
            .previous_lyric
            .and_then(|lyric| mora_info(lyric, context.previous_phonemes.unwrap_or("")));
        let next = context
            .next_lyric
            .and_then(|lyric| mora_info(lyric, context.next_phonemes.unwrap_or("")));

        match self.info.bank_type {
            UtauBankType::Cv => self.resolved(base, None),
            UtauBankType::Vcv => {
                let prefix = vcv_prefix(previous.as_ref());
                if let Some(prefix) = prefix {
                    for form in &forms {
                        let alias = format!("{prefix} {form}");
                        if let Some(entry) = self.aliases.get(&normalize_alias(&alias)) {
                            return Some(ResolvedUtauNote {
                                alias: entry.alias.clone(),
                                filename: entry.filename.clone(),
                                offset_ms: entry.offset_ms,
                                consonant_ms: entry.consonant_ms,
                                cutoff_ms: entry.cutoff_ms,
                                preutterance_ms: entry.preutterance_ms,
                                overlap_ms: entry.overlap_ms,
                                mapping: Some(format!(
                                    "VCV: {} → {}",
                                    entry.alias, entry.filename
                                )),
                            });
                        }
                    }
                }
                let mapping = base.map(|entry| {
                    format!("VCV → CV fallback: {} → {}", entry.alias, entry.filename)
                });
                self.resolved(base, mapping)
            }
            UtauBankType::Cvvc => {
                let mut selected: Option<(&OtoEntry, String)> = None;
                if let Some(previous) = previous.as_ref()
                    && let Some(prefix) = previous.consonant.as_deref().filter(|c| !c.is_empty())
                {
                    for form in &forms {
                        let alias = format!("{prefix} {form}");
                        if let Some(entry) = self.aliases.get(&normalize_alias(&alias)) {
                            selected = Some((entry, format!("CVVC: {} → {}", entry.alias, entry.filename)));
                            break;
                        }
                    }
                    if selected.is_none()
                        && let Some(vowel) = current.as_ref().and_then(|info| info.vowel.as_deref())
                    {
                        let alias = format!("{prefix} {vowel}");
                        if let Some(entry) = self.aliases.get(&normalize_alias(&alias)) {
                            selected = Some((entry, format!("CVVC: {} → {}", entry.alias, entry.filename)));
                        }
                    }
                }
                let fallback = base.map(|entry| {
                    (
                        entry,
                        format!("CVVC → CV fallback: {} → {}", entry.alias, entry.filename),
                    )
                });
                let (entry, mut mapping) = selected.or(fallback)?;
                let mut offset_ms = entry.offset_ms;
                let mut cutoff_ms = entry.cutoff_ms;
                if let (Some(current), Some(next)) = (current.as_ref(), next.as_ref())
                    && let (Some(vowel), Some(consonant)) = (
                        current.vowel.as_deref(),
                        next.consonant.as_deref().filter(|c| !c.is_empty()),
                    )
                {
                    let vc_alias = format!("{vowel} {consonant}");
                    if let Some(vc) = self.aliases.get(&normalize_alias(&vc_alias)) {
                        offset_ms = vc.offset_ms;
                        cutoff_ms = vc.cutoff_ms;
                        mapping.push_str(&format!(" · VC: {} → {}", vc.alias, vc.filename));
                    }
                }
                Some(ResolvedUtauNote {
                    alias: entry.alias.clone(),
                    filename: entry.filename.clone(),
                    offset_ms,
                    consonant_ms: entry.consonant_ms,
                    cutoff_ms,
                    preutterance_ms: entry.preutterance_ms,
                    overlap_ms: entry.overlap_ms,
                    mapping: Some(mapping),
                })
            }
        }
    }

    fn resolved(
        &self,
        entry: Option<&OtoEntry>,
        mapping: Option<String>,
    ) -> Option<ResolvedUtauNote> {
        let entry = entry?;
        Some(ResolvedUtauNote {
            alias: entry.alias.clone(),
            filename: entry.filename.clone(),
            offset_ms: entry.offset_ms,
            consonant_ms: entry.consonant_ms,
            cutoff_ms: entry.cutoff_ms,
            preutterance_ms: entry.preutterance_ms,
            overlap_ms: entry.overlap_ms,
            mapping: mapping.or_else(|| {
                (self.info.bank_type == UtauBankType::Cv).then(|| {
                    format!("CV: {} → {}", entry.alias, entry.filename)
                })
            }),
        })
    }

    fn push_prefixed<F: FnMut(String)>(&self, push: &mut F, alias: &str, midi: i32) {
        let Some(prefix_map) = &self.prefix_map else {
            return;
        };
        let mut keys = vec![alias.to_owned()];
        if let Some(presamp) = &self.presamp {
            for (key, values) in &presamp.aliases {
                if values.iter().any(|value| value == alias) {
                    keys.push(key.clone());
                }
            }
        }
        for key in keys {
            if let Some(row) = prefix_map.select(&key, midi) {
                for candidate in row.candidates(alias) {
                    push(candidate);
                }
            }
        }
    }

    fn sample_path(&self, filename: &str) -> Result<PathBuf> {
        let relative = Path::new(filename);
        if relative.is_absolute() || !safe_relative(relative) {
            return Err(VoiceError::new("oto.ini sample path escapes the voicebank"));
        }
        let full = self.root.join(relative);
        if full.is_file() {
            Ok(full)
        } else {
            Err(VoiceError::new(format!(
                "UTAU sample file is missing: {}",
                full.display()
            )))
        }
    }

    pub(crate) fn sample(&self, filename: &str) -> Result<Arc<DecodedSample>> {
        if let Some(cached) = self
            .samples
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(filename)
            .cloned()
        {
            return cached.ok_or_else(|| {
                VoiceError::new(format!("UTAU sample could not be decoded: {filename}"))
            });
        }
        let decoded = self
            .sample_path(filename)
            .and_then(|path| decode_wav(&path))
            .map(Arc::new);
        let stored = decoded.as_ref().ok().cloned();
        self.samples
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(filename.to_owned(), stored);
        decoded
    }
}

pub(crate) fn decode_wav(path: &Path) -> Result<DecodedSample> {
    use symphonia::core::{
        codecs::audio::AudioDecoderOptions,
        formats::{TrackType, probe::Hint},
        io::MediaSourceStream,
    };
    let file = File::open(path)?;
    if file.metadata()?.len() > 256 * 1024 * 1024 {
        return Err(VoiceError::new("UTAU sample file is too large"));
    }
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("wav");
    let mut format = symphonia::default::get_probe()
        .probe(&hint, stream, Default::default(), Default::default())
        .map_err(|error| VoiceError::new(format!("Unsupported UTAU sample: {error}")))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| VoiceError::new("UTAU sample contains no audio"))?;
    let id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or_else(|| VoiceError::new("UTAU sample codec information is missing"))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|error| VoiceError::new(format!("Unsupported UTAU sample codec: {error}")))?;
    let mut spec = None;
    let mut mono = Vec::<f32>::new();
    while let Some(packet) = format.next_packet().map_err(|error| VoiceError::new(error.to_string()))? {
        if packet.track_id != id {
            continue;
        }
        let audio = decoder
            .decode(&packet)
            .map_err(|error| VoiceError::new(format!("UTAU sample decode failed: {error}")))?;
        if audio.samples_interleaved() == 0 {
            continue;
        }
        let channels = audio.spec().channels().count();
        if !(1..=2).contains(&channels) {
            return Err(VoiceError::new(
                "Only mono and stereo UTAU samples are supported",
            ));
        }
        if spec.as_ref().is_some_and(|spec| spec != audio.spec()) {
            return Err(VoiceError::new(
                "UTAU sample changes sample rate or channel count",
            ));
        }
        spec = Some(audio.spec().clone());
        let frames = audio.samples_interleaved() / channels;
        let start = mono.len();
        let end = start
            .checked_add(frames)
            .filter(|end| *end <= 64 * 1024 * 1024)
            .ok_or_else(|| VoiceError::new("UTAU sample exceeds 64 million frames"))?;
        mono.resize(end, 0.0);
        let mut interleaved = vec![0.0; audio.samples_interleaved()];
        audio.copy_to_slice_interleaved(&mut interleaved);
        for frame in 0..frames {
            let value = if channels == 1 {
                interleaved[frame]
            } else {
                (interleaved[frame * 2] + interleaved[frame * 2 + 1]) * 0.5
            };
            mono[start + frame] = value;
        }
    }
    let spec = spec.ok_or_else(|| VoiceError::new("UTAU sample is empty"))?;
    if mono.is_empty() {
        return Err(VoiceError::new("UTAU sample is empty"));
    }
    let silent = mono.iter().all(|sample| sample.abs() < 1e-4);
    Ok(DecodedSample {
        samples: mono,
        rate: spec.rate(),
        silent,
    })
}

/// Parse a UTAU note flags string such as `g-5B10Y15H20h10` into flag values.
/// Unknown flags are ignored. A flag without a number has value `0`.
pub(crate) fn parse_flags(source: &str) -> BTreeMap<char, f64> {
    let mut flags = BTreeMap::new();
    let mut chars = source.chars().peekable();
    while let Some(ch) = chars.next() {
        if !ch.is_ascii_alphabetic() {
            continue;
        }
        let mut number = String::new();
        if chars.peek().is_some_and(|next| matches!(next, '+' | '-' | '.' | '0'..='9')) {
            while let Some(&next) = chars.peek() {
                if matches!(next, '+' | '-' | '.' | '0'..='9') {
                    number.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
        }
        let value = if number.is_empty() {
            0.0
        } else {
            number.parse::<f64>().ok().filter(|value| value.is_finite()).unwrap_or(0.0)
        };
        if matches!(ch, 'g' | 'B' | 'Y' | 'H' | 'h' | 'F' | 'L' | 'b' | 't') {
            flags.insert(ch, value);
        }
    }
    flags
}

/// Convert a Turkish dotted phone name to a common UTAU alias fragment.
fn turkish_fragment(name: &str) -> &str {
    match name {
        "a." => "a",
        "e." => "e",
        "i." => "i",
        "o." => "o",
        "u." => "u",
        "E." => "e",
        "I." => "i",
        "O." => "o",
        "U." => "u",
        "C." => "ch",
        "S." => "sh",
        "c." => "j",
        "j." => "j",
        "g." => "g",
        "k." => "k",
        "h." => "h",
        "y." => "y",
        "ng." => "n",
        "b." => "b",
        "d." => "d",
        "f." => "f",
        "l." => "l",
        "m." => "m",
        "n." => "n",
        "p." => "p",
        "r." => "r",
        "s." => "s",
        "t." => "t",
        "v." => "v",
        "w." => "w",
        "z." => "z",
        other => other.trim_end_matches('.'),
    }
}

#[derive(Clone, Debug, Default)]
struct MoraInfo {
    consonant: Option<String>,
    vowel: Option<String>,
    romaji: String,
    forms: Vec<String>,
}

const KANA_ROMAJI: &[(char, &str)] = &[
    ('あ', "a"), ('い', "i"), ('う', "u"), ('え', "e"), ('お', "o"),
    ('か', "ka"), ('き', "ki"), ('く', "ku"), ('け', "ke"), ('こ', "ko"),
    ('さ', "sa"), ('し', "shi"), ('す', "su"), ('せ', "se"), ('そ', "so"),
    ('た', "ta"), ('ち', "chi"), ('つ', "tsu"), ('て', "te"), ('と', "to"),
    ('な', "na"), ('に', "ni"), ('ぬ', "nu"), ('ね', "ne"), ('の', "no"),
    ('は', "ha"), ('ひ', "hi"), ('ふ', "fu"), ('へ', "he"), ('ほ', "ho"),
    ('ま', "ma"), ('み', "mi"), ('む', "mu"), ('め', "me"), ('も', "mo"),
    ('や', "ya"), ('ゆ', "yu"), ('よ', "yo"),
    ('ら', "ra"), ('り', "ri"), ('る', "ru"), ('れ', "re"), ('ろ', "ro"),
    ('わ', "wa"), ('を', "o"), ('ん', "n"),
    ('が', "ga"), ('ぎ', "gi"), ('ぐ', "gu"), ('げ', "ge"), ('ご', "go"),
    ('ざ', "za"), ('じ', "ji"), ('ず', "zu"), ('ぜ', "ze"), ('ぞ', "zo"),
    ('だ', "da"), ('ぢ', "ji"), ('づ', "zu"), ('で', "de"), ('ど', "do"),
    ('ば', "ba"), ('び', "bi"), ('ぶ', "bu"), ('べ', "be"), ('ぼ', "bo"),
    ('ぱ', "pa"), ('ぴ', "pi"), ('ぷ', "pu"), ('ぺ', "pe"), ('ぽ', "po"),
    ('ゔ', "vu"),
];

fn normalize_kana(ch: char) -> char {
    if ('\u{30a1}'..='\u{30f6}').contains(&ch) {
        char::from_u32(ch as u32 - 0x60).unwrap_or(ch)
    } else {
        ch
    }
}

fn kana_romaji(ch: char) -> Option<&'static str> {
    let ch = normalize_kana(ch);
    KANA_ROMAJI
        .iter()
        .find_map(|(kana, romaji)| (*kana == ch).then_some(*romaji))
}

const YOON_ROMAJI: &[(&str, &str)] = &[
    ("きゃ", "kya"), ("きゅ", "kyu"), ("きょ", "kyo"),
    ("しゃ", "sha"), ("しゅ", "shu"), ("しょ", "sho"),
    ("ちゃ", "cha"), ("ちゅ", "chu"), ("ちょ", "cho"),
    ("にゃ", "nya"), ("にゅ", "nyu"), ("にょ", "nyo"),
    ("ひゃ", "hya"), ("ひゅ", "hyu"), ("ひょ", "hyo"),
    ("みゃ", "mya"), ("みゅ", "myu"), ("みょ", "myo"),
    ("りゃ", "rya"), ("りゅ", "ryu"), ("りょ", "ryo"),
    ("ぎゃ", "gya"), ("ぎゅ", "gyu"), ("ぎょ", "gyo"),
    ("じゃ", "ja"), ("じゅ", "ju"), ("じょ", "jo"),
    ("びゃ", "bya"), ("びゅ", "byu"), ("びょ", "byo"),
    ("ぴゃ", "pya"), ("ぴゅ", "pyu"), ("ぴょ", "pyo"),
];

fn canonical_romaji(romaji: &str) -> String {
    let romaji = romaji.trim().to_lowercase();
    if let Some(rest) = romaji.strip_prefix('l') {
        return format!("r{rest}");
    }
    match romaji.as_str() {
        "si" => "shi".into(),
        "zi" => "ji".into(),
        "ti" => "chi".into(),
        "tu" => "tsu".into(),
        "hu" => "fu".into(),
        "di" => "ji".into(),
        "du" => "zu".into(),
        "wo" => "o".into(),
        _ => romaji,
    }
}

fn romaji_to_kana(romaji: &str) -> Option<String> {
    let canonical = canonical_romaji(romaji);
    KANA_ROMAJI
        .iter()
        .find_map(|(kana, value)| (*value == canonical).then(|| kana.to_string()))
        .or_else(|| {
            YOON_ROMAJI
                .iter()
                .find_map(|(kana, value)| (*value == canonical).then(|| (*kana).to_string()))
        })
}

fn romaji_variants(romaji: &str) -> Vec<String> {
    let original = romaji.trim().to_lowercase();
    let canonical = canonical_romaji(&original);
    if canonical == original {
        vec![original]
    } else {
        vec![original, canonical]
    }
}

fn parse_romaji_mora(text: &str) -> Option<MoraInfo> {
    let text = text.trim().to_lowercase();
    let text = text.trim_matches(|ch: char| !ch.is_ascii_alphabetic());
    if text.is_empty() || text.len() > 3 {
        return None;
    }
    if text == "n" {
        return Some(MoraInfo {
            consonant: Some("n".into()),
            vowel: None,
            romaji: "n".into(),
            forms: vec!["n".into()],
        });
    }
    let last = text.chars().last()?;
    if !matches!(last, 'a' | 'i' | 'u' | 'e' | 'o') {
        return None;
    }
    let consonant = &text[..text.len() - last.len_utf8()];
    Some(MoraInfo {
        consonant: (!consonant.is_empty()).then(|| consonant.to_owned()),
        vowel: Some(last.to_string()),
        romaji: text.to_owned(),
        forms: vec![text.to_owned()],
    })
}

fn parse_kana_mora(text: &str) -> Option<MoraInfo> {
    let kana: Vec<char> = text
        .chars()
        .map(normalize_kana)
        .filter(|ch| matches!(ch, '\u{3041}'..='\u{3096}'))
        .collect();
    let last = *kana.last()?;
    if last == 'っ' {
        return Some(MoraInfo {
            consonant: Some("cl".into()),
            vowel: None,
            romaji: "cl".into(),
            forms: vec!["っ".into()],
        });
    }
    if last == 'ん' {
        return Some(MoraInfo {
            consonant: Some("n".into()),
            vowel: None,
            romaji: "n".into(),
            forms: vec!["ん".into(), "n".into()],
        });
    }
    let (romaji, kana_form) = if matches!(last, 'ゃ' | 'ゅ' | 'ょ') && kana.len() >= 2 {
        let base_char = kana[kana.len() - 2];
        let base = kana_romaji(base_char)?;
        let stripped = base.trim_end_matches(['a', 'i', 'u', 'e', 'o']);
        let yoon = match last {
            'ゃ' => "a",
            'ゅ' => "u",
            _ => "o",
        };
        let romaji = match stripped {
            "sh" | "ch" | "j" => format!("{stripped}{yoon}"),
            _ => format!("{stripped}y{yoon}"),
        };
        (romaji, format!("{base_char}{last}"))
    } else {
        (kana_romaji(last)?.to_owned(), last.to_string())
    };
    let parsed = parse_romaji_mora(&romaji)?;
    Some(MoraInfo {
        consonant: parsed.consonant,
        vowel: parsed.vowel,
        romaji,
        forms: vec![kana_form],
    })
}

fn parse_phonemes_mora(phonemes: &str) -> Option<MoraInfo> {
    let tokens: Vec<String> = phonemes
        .split_whitespace()
        .map(|token| token.to_lowercase())
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.is_empty() {
        return None;
    }
    if let Some(position) = tokens.iter().rposition(|token| is_bare_vowel(token)) {
        let vowel = tokens[position].clone();
        let consonant = position
            .checked_sub(1)
            .map(|index| tokens[index].clone())
            .filter(|token| !is_bare_vowel(token) && token != "cl");
        let romaji = match &consonant {
            Some(consonant) => format!("{consonant}{vowel}"),
            None => vowel.clone(),
        };
        return Some(MoraInfo {
            consonant,
            vowel: Some(vowel),
            romaji,
            forms: Vec::new(),
        });
    }
    let last = tokens.last()?;
    if last == "n" {
        return Some(MoraInfo {
            consonant: Some("n".into()),
            vowel: None,
            romaji: "n".into(),
            forms: Vec::new(),
        });
    }
    parse_romaji_mora(last)
}

fn mora_info(lyric: &str, phonemes: &str) -> Option<MoraInfo> {
    let text = lyric.trim().to_lowercase();
    let mut info = if contains_kana(&text) {
        parse_kana_mora(&text)
    } else {
        parse_romaji_mora(&text)
    };
    if let Some(phonemes) = parse_phonemes_mora(phonemes) {
        match info.as_mut() {
            Some(current) => {
                current.consonant = phonemes.consonant;
                current.vowel = phonemes.vowel;
                if !phonemes.romaji.is_empty() {
                    current.romaji = phonemes.romaji;
                }
            }
            None => info = Some(phonemes),
        }
    }
    let mut info = info?;
    let mut forms = Vec::new();
    let mut push = |form: String| {
        let form = form.trim().to_lowercase();
        if !form.is_empty() && !forms.contains(&form) {
            forms.push(form);
        }
    };
    if !text.is_empty() {
        push(text.clone());
    }
    if !info.romaji.is_empty() {
        for variant in romaji_variants(&info.romaji) {
            push(variant.clone());
            if !contains_kana(&variant)
                && let Some(kana) = romaji_to_kana(&variant)
            {
                push(kana);
            }
        }
    }
    info.forms = forms;
    Some(info)
}

fn vcv_prefix(previous: Option<&MoraInfo>) -> Option<String> {
    let Some(previous) = previous else {
        return Some("-".into());
    };
    if let Some(vowel) = previous.vowel.as_deref() {
        return Some(vowel.to_owned());
    }
    if previous.consonant.as_deref() == Some("n") {
        return Some("n".into());
    }
    None
}

fn contains_turkish_letters(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            ch,
            'ç' | 'ğ' | 'ı' | 'İ' | 'ö' | 'ş' | 'ü' | 'Ç' | 'Ğ' | 'Ö' | 'Ş' | 'Ü'
        )
    })
}

/// Lyric spellings that can map to a UTAU alias: the raw text, romaji/kana
/// variants, and Turkish syllable spellings. Used by both renderers.
pub(crate) fn lyric_forms(lyric: &str, phonemes: &str, turkish: bool) -> Vec<String> {
    let mut forms = Vec::new();
    let mut push = |form: String| {
        let form = form.trim().to_lowercase();
        if !form.is_empty() && !forms.contains(&form) {
            forms.push(form);
        }
    };
    push(lyric.to_owned());
    push(lyric.trim().replace(char::is_whitespace, "_"));
    if let Some(info) = mora_info(lyric, phonemes) {
        for form in info.forms {
            push(form);
        }
    }
    if turkish || contains_turkish_letters(lyric) {
        if let Ok(syllables) = crate::synthesis::score::lyrics::turkish::resolve(lyric) {
            for syllable in syllables {
                let mapped = syllable
                    .iter()
                    .map(|name| turkish_fragment(name))
                    .collect::<String>();
                push(mapped);
                let names = syllable
                    .iter()
                    .map(|name| name.trim_end_matches('.'))
                    .collect::<String>();
                push(names);
            }
        }
    }
    forms
}

/// Alias candidates for one note. Romaji and Turkish spellings are mapped to
/// both romaji and kana alias candidates regardless of the selected language.
pub(crate) fn alias_candidates(lyric: &str, phonemes: &str, turkish: bool) -> Vec<String> {
    let mut candidates = Vec::new();
    let mut push = |value: String| {
        let value = value.trim().to_lowercase();
        if !value.is_empty() && !candidates.contains(&value) {
            candidates.push(value);
        }
    };
    if !phonemes.trim().is_empty() {
        for token in phonemes.split_whitespace() {
            push(token.to_owned());
        }
    }
    for form in lyric_forms(lyric, phonemes, turkish) {
        push(form);
    }
    candidates
}

pub(crate) fn load_voice(path: &Path) -> Result<Option<StdVoice>> {
    if !is_bank(path) {
        return Ok(None);
    }
    let bank = UtauBank::load(path)?;
    let normalized = bank.root.to_string_lossy().into_owned();
    let identity = if cfg!(windows) {
        normalized.to_uppercase()
    } else {
        normalized
    };
    let database_id = format!("utau:{}", super::hex(identity.as_bytes()));
    let name = bank.name.clone();
    let configuration = VoiceConfiguration::standard(
        VoiceFamily::Utau,
        name,
        "1".into(),
        String::new(),
        "japanese".into(),
    );
    Ok(Some(StdVoice {
        profile: bank.root.clone(),
        database_id,
        configuration,
        resources: StdResources::Utau { bank },
    }))
}

pub(crate) fn catalog_entry(path: &Path) -> Result<Option<(VoiceCatalogEntry, Vec<String>)>> {
    let Some(voice) = load_voice(path)? else {
        return Ok(None);
    };
    let mut entry = voice.catalog_entry();
    if let StdResources::Utau { bank } = &voice.resources {
        let (icon, portrait) = bank.artwork_paths();
        entry.icon = icon.and_then(|path| super::VoiceArtwork::from_file(path).ok());
        entry.portrait = portrait.and_then(|path| super::VoiceArtwork::from_file(path).ok());
    }
    Ok(Some((entry, Vec::new())))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utf8_oto_ini_fields_and_skips_unknown_lines() {
        let source = "\u{feff}a.wav=a,10,20,-30,40,5\n\
                      b.wav=ka, 1.5, 2.5, -3.5, 4.5, 0.5, extra=ignored\n\
                      # comment\n\
                      broken line\n\
                      bad.wav=x,not,a,number,1,2\n";
        let entries = parse_oto(source.as_bytes());
        assert_eq!(entries.len(), 2);
        let a = &entries["a"];
        assert_eq!(a.filename, "a.wav");
        assert_eq!(a.alias, "a");
        assert_eq!(
            (
                a.offset_ms,
                a.consonant_ms,
                a.cutoff_ms,
                a.preutterance_ms,
                a.overlap_ms
            ),
            (10.0, 20.0, -30.0, 40.0, 5.0)
        );
        let ka = &entries["ka"];
        assert_eq!(ka.filename, "b.wav");
        assert_eq!(
            (
                ka.offset_ms,
                ka.consonant_ms,
                ka.cutoff_ms,
                ka.preutterance_ms,
                ka.overlap_ms
            ),
            (1.5, 2.5, -3.5, 4.5, 0.5)
        );
    }

    #[test]
    fn parses_shift_jis_oto_ini_aliases() {
        let source = "あ.wav=あ,5,10,-20,15,3\n";
        let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(source);
        assert!(!had_errors);
        let entries = parse_oto(&encoded);
        let entry = entries.get("あ").expect("Shift-JIS alias");
        assert_eq!(entry.filename, "あ.wav");
        assert_eq!(entry.alias, "あ");
        assert_eq!(entry.offset_ms, 5.0);
        assert_eq!(entry.cutoff_ms, -20.0);
    }

    #[test]
    fn parses_presamp_alias_map_and_default_prefix() {
        let source = "[presamp]\nprefix=_\nsuffix=-\n[alias]\na=あ, ア\nka=か\n[vowel]\na\n";
        let presamp = Presamp::parse(source.as_bytes());
        assert_eq!(presamp.mapped("A").unwrap(), &["あ".to_owned(), "ア".to_owned()]);
        assert_eq!(presamp.mapped("ka").unwrap(), &["か".to_owned()]);
        assert!(presamp.mapped("vowel").is_none());
        assert_eq!(presamp.apply_default("あ").as_deref(), Some("_あ-"));
    }

    #[test]
    fn parses_shift_jis_presamp_and_wordlist_mappings() {
        let source = "[alias]\nあいう=あ\n";
        let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(source);
        assert!(!had_errors);
        let presamp = Presamp::parse(&encoded);
        assert_eq!(presamp.mapped("あいう").unwrap(), &["あ".to_owned()]);
        let wordlist = Presamp::parse("ba=ば\n\u{3071}\u{3071}=pan\n".as_bytes());
        assert_eq!(wordlist.mapped("ba").unwrap(), &["ば".to_owned()]);
        assert_eq!(wordlist.mapped("ぱぱ").unwrap(), &["pan".to_owned()]);
    }

    #[test]
    fn parses_prefix_map_pitches_and_prefix_suffix_forms() {
        let map = PrefixMap::parse(
            "# comment\na C3 _*_\na C5 強\na C#4 *弱\n* G4 共通\n".as_bytes(),
        );
        assert_eq!(parse_pitch("C4"), Some(60));
        assert_eq!(parse_pitch("C#4"), Some(61));
        assert_eq!(parse_pitch("Db4"), Some(61));
        assert_eq!(parse_pitch("*"), None);
        let low = map.select("A", 48).unwrap();
        assert_eq!(low.candidates("あ"), vec!["_あ_".to_owned()]);
        let mid = map.select("a", 62).unwrap();
        assert_eq!(mid.candidates("あ"), vec!["あ弱".to_owned()]);
        let other = map.select("unknown", 67).unwrap();
        assert_eq!(
            other.candidates("a"),
            vec!["共通a".to_owned(), "a共通".to_owned(), "共通".to_owned()]
        );
    }

    #[test]
    fn resolve_alias_prefers_presamp_and_prefix_map_with_fallback() {
        let root = std::env::temp_dir().join(format!(
            "vokaledit-utau-resolve-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("oto.ini"),
            "a.wav=あ,0,0,0,10,0\nb.wav=弱あ,0,0,0,10,0\nc.wav=強あ,0,0,0,10,0\nd.wav=プレ,0,0,0,10,0\ne.wav=lone,0,0,0,10,0\n",
        )
        .unwrap();
        std::fs::write(root.join("presamp.ini"), "[alias]\na=プレ\n").unwrap();
        std::fs::write(
            root.join("prefix.map"),
            "a C3 弱\na C5 強\nlone C5 *強\n",
        )
        .unwrap();
        let bank = UtauBank::load(&root).unwrap();
        let lyrics = vec!["a".to_owned()];
        // presamp mapping "a" -> "プレ" wins, regardless of prefix.map rows for "a".
        assert_eq!(bank.resolve_alias(&lyrics, 72).unwrap().alias, "プレ");
        // A mapped alias that has no prefix.map row falls back to its plain alias.
        let lyrics = vec!["lone".to_owned()];
        assert_eq!(bank.resolve_alias(&lyrics, 72).unwrap().alias, "lone");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_alias_applies_prefix_map_by_pitch_when_presamp_has_no_mapping() {
        let root = std::env::temp_dir().join(format!(
            "vokaledit-utau-prefix-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("oto.ini"),
            "a.wav=あ,0,0,0,10,0\nb.wav=弱あ,0,0,0,10,0\nc.wav=強あ,0,0,0,10,0\nd.wav=あ_尾,0,0,0,10,0\n",
        )
        .unwrap();
        std::fs::write(
            root.join("prefix.map"),
            "あ C3 弱\nあ C5 強\nあ G5 *_尾\n",
        )
        .unwrap();
        let bank = UtauBank::load(&root).unwrap();
        let lyrics = vec!["あ".to_owned()];
        assert_eq!(bank.resolve_alias(&lyrics, 48).unwrap().alias, "弱あ");
        assert_eq!(bank.resolve_alias(&lyrics, 72).unwrap().alias, "強あ");
        assert_eq!(bank.resolve_alias(&lyrics, 91).unwrap().alias, "あ_尾");
        // Missing pitch rows still resolve to the plain oto alias.
        std::fs::write(root.join("prefix.map"), "other C3 弱\n").unwrap();
        let bank = UtauBank::load(&root).unwrap();
        assert_eq!(bank.resolve_alias(&lyrics, 48).unwrap().alias, "あ");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_utau_flags_and_ignores_unknown_ones() {
        let flags = parse_flags("g-8B40Y12H20h15F4L-2b30t20X99");
        assert_eq!(flags.get(&'g'), Some(&-8.0));
        assert_eq!(flags.get(&'B'), Some(&40.0));
        assert_eq!(flags.get(&'Y'), Some(&12.0));
        assert_eq!(flags.get(&'H'), Some(&20.0));
        assert_eq!(flags.get(&'h'), Some(&15.0));
        assert_eq!(flags.get(&'F'), Some(&4.0));
        assert_eq!(flags.get(&'L'), Some(&-2.0));
        assert_eq!(flags.get(&'b'), Some(&30.0));
        assert_eq!(flags.get(&'t'), Some(&20.0));
        assert!(!flags.contains_key(&'X'));
        assert_eq!(parse_flags("gh").get(&'h'), Some(&0.0));
        assert!(parse_flags("zz").is_empty() || parse_flags("zz").values().all(|value| *value == 0.0));
    }

    #[test]
    fn rejects_sample_paths_that_escape_the_bank() {
        let root = std::env::temp_dir().join(format!(
            "vokaledit-utau-path-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("oto.ini"), "a.wav=a,0,0,0,0,0\n").unwrap();
        let bank = UtauBank::load(&root).unwrap();
        assert!(bank.sample_path("../a.wav").is_err());
        assert!(bank.sample_path("/a.wav").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn temp_bank(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "vokaledit-utau-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write_tone(path: &Path, amplitude: f32) {
        let rate = 44_100u32;
        let count = rate as usize / 2;
        let samples = (0..count)
            .map(|index| {
                amplitude
                    * (2.0 * std::f32::consts::PI * 440.0 * index as f32 / rate as f32).sin()
            })
            .collect::<Vec<_>>();
        let audio = crate::synthesis::audio::RenderedAudio::new(
            rate,
            0.0,
            crate::synthesis::audio::ChannelLayout::Mono,
            samples,
        )
        .unwrap();
        crate::synthesis::audio::save_wav(path, &audio).unwrap();
    }

    #[test]
    fn sample_decode_is_cached_as_shared_float_buffer() {
        let root = temp_bank("sample-cache");
        write_tone(&root.join("a.wav"), 0.3);
        std::fs::write(root.join("oto.ini"), "a.wav=あ,0,10,20,15,5\n").unwrap();
        let bank = UtauBank::load(&root).unwrap();
        let first = bank.sample("a.wav").unwrap();
        let second = bank.sample("a.wav").unwrap();
        assert!(Arc::ptr_eq(&first, &second), "sample decode must be cached and shared");
        assert!(!first.samples.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reports_bank_info_with_samples_config_and_languages() {
        let root = temp_bank("info");
        write_tone(&root.join("a.wav"), 0.3);
        std::fs::create_dir_all(root.join("nested")).unwrap();
        write_tone(&root.join("nested").join("b.wav"), 0.3);
        std::fs::write(
            root.join("oto.ini"),
            "a.wav=あ,0,10,20,15,5\nnested/b.wav=弱いあ,0,10,-20,15,5\n",
        )
        .unwrap();
        std::fs::write(root.join("presamp.ini"), "[alias]\nあ=あ\n").unwrap();
        std::fs::write(root.join("wordlist.txt"), "a=あ\n").unwrap();
        std::fs::write(root.join("prefix.map"), "あ C4 *弱\n").unwrap();
        let bank = UtauBank::load(&root).unwrap();
        let info = bank.info();
        assert_eq!(info.name, root.file_name().unwrap().to_string_lossy());
        assert_eq!(info.path, root.canonicalize().unwrap());
        assert_eq!(info.sample_count, 2);
        assert_eq!(info.alias_count, 2);
        assert!(info.presamp_ini);
        assert!(info.wordlist_txt);
        assert!(info.prefix_map);
        assert!(info.multi_sample);
        assert!(info.languages.contains(&"japanese".to_owned()));
        assert!(info.languages.contains(&"turkish".to_owned()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn diagnosis_resolves_alias_file_flags_and_warns_for_missing_alias() {
        let root = temp_bank("diagnosis");
        write_tone(&root.join("a.wav"), 0.3);
        std::fs::write(root.join("oto.ini"), "a.wav=あ,0,10,20,15,5\n").unwrap();
        let bank = UtauBank::load(&root).unwrap();
        assert!(!bank.info().multi_sample);
        assert!(!bank.info().presamp_ini);
        let report = bank.diagnose_note(
            "あ",
            "",
            false,
            60,
            "g-8B40Y12H20h15X99",
            UtauResamplerQuality::HighQuality,
        );
        assert_eq!(report.alias.as_deref(), Some("あ"));
        assert_eq!(report.sample.as_deref(), Some("a.wav"));
        assert_eq!(report.quality, UtauResamplerQuality::HighQuality);
        assert_eq!(report.applied_flags, vec!["B40", "H20", "Y12", "g-8", "h15"]);
        assert!(report.warnings.is_empty(), "unexpected warnings: {:?}", report.warnings);
        let missing = bank.diagnose_note("missing", "", false, 60, "", UtauResamplerQuality::Fast);
        assert_eq!(missing.alias, None);
        assert_eq!(missing.warnings, vec![UtauDiagnosisWarning::AliasNotFound]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn diagnosis_warns_for_missing_silent_and_invalid_samples_and_empty_range() {
        let root = temp_bank("warnings");
        write_tone(&root.join("tone.wav"), 0.3);
        write_tone(&root.join("silent.wav"), 0.0);
        std::fs::write(root.join("broken.wav"), b"not a wav file").unwrap();
        std::fs::write(
            root.join("oto.ini"),
            "tone.wav=tone,0,10,20,15,5\nmissing.wav=missing,0,10,20,15,5\nsilent.wav=silent,0,10,20,15,5\nbroken.wav=broken,0,10,20,15,5\ntone.wav=empty,500,0,200,15,5\n",
        )
        .unwrap();
        let bank = UtauBank::load(&root).unwrap();
        let missing = bank.diagnose_note("missing", "", false, 60, "", UtauResamplerQuality::Fast);
        assert_eq!(missing.sample.as_deref(), Some("missing.wav"));
        assert!(missing.warnings.contains(&UtauDiagnosisWarning::SampleMissing));
        let silent = bank.diagnose_note("silent", "", false, 60, "", UtauResamplerQuality::Fast);
        assert!(silent.warnings.contains(&UtauDiagnosisWarning::SampleSilent));
        let broken = bank.diagnose_note("broken", "", false, 60, "", UtauResamplerQuality::Fast);
        assert!(broken.warnings.contains(&UtauDiagnosisWarning::SampleInvalid));
        let empty = bank.diagnose_note("empty", "", false, 60, "", UtauResamplerQuality::Fast);
        assert!(empty.warnings.contains(&UtauDiagnosisWarning::RangeEmpty));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_bank_type_from_oto_alias_majority() {
        let cv = parse_oto(b"a.wav=ka,0,0,0,0,0\nb.wav=ki,0,0,0,0,0\n");
        assert_eq!(detect_bank_type(&cv), UtauBankType::Cv);
        let vcv = parse_oto(
            b"a.wav=a ka,0,0,0,0,0\nb.wav=i ka,0,0,0,0,0\nc.wav=- ka,0,0,0,0,0\nd.wav=n ka,0,0,0,0,0\ne.wav=ka,0,0,0,0,0\n",
        );
        assert_eq!(detect_bank_type(&vcv), UtauBankType::Vcv);
        let cvvc = parse_oto(
            b"a.wav=k a,0,0,0,0,0\nb.wav=s a,0,0,0,0,0\nc.wav=a s,0,0,0,0,0\nd.wav=ka,0,0,0,0,0\n",
        );
        assert_eq!(detect_bank_type(&cvvc), UtauBankType::Cvvc);
        // A single VCV alias in a mostly CV bank stays CV.
        let mixed = parse_oto(
            b"a.wav=a ka,0,0,0,0,0\nb.wav=ka,0,0,0,0,0\nc.wav=ki,0,0,0,0,0\nd.wav=ku,0,0,0,0,0\ne.wav=ke,0,0,0,0,0\n",
        );
        assert_eq!(detect_bank_type(&mixed), UtauBankType::Cv);
    }

    #[test]
    fn vcv_alias_uses_previous_vowel_start_and_n_then_falls_back_to_cv() {
        let root = temp_bank("vcv");
        std::fs::write(
            root.join("oto.ini"),
            "a.wav=a か,1,2,-100,20,5\n\
b.wav=- か,1,3,-101,21,6\n\
c.wav=N か,1,4,-102,22,7\n\
d.wav=i か,1,5,-103,23,8\n\
e.wav=か,1,6,-104,24,9\n\
f.wav=き,1,7,-105,25,10\n",
        )
        .unwrap();
        let bank = UtauBank::load(&root).unwrap();
        assert_eq!(bank.info().bank_type, UtauBankType::Vcv);
        let candidates = alias_candidates("か", "", false);

        let previous = UtauNoteContext { lyric: "か", phonemes: "", previous_lyric: Some("あ"), ..Default::default() };
        let resolved = bank.resolve_note(&candidates, 60, &previous).unwrap();
        assert_eq!(resolved.alias, "a か");
        assert_eq!(resolved.filename, "a.wav");
        assert!(resolved.mapping.unwrap().starts_with("VCV: a か"));

        let start = UtauNoteContext { lyric: "か", phonemes: "", ..Default::default() };
        let resolved = bank.resolve_note(&candidates, 60, &start).unwrap();
        assert_eq!(resolved.alias, "- か");
        assert_eq!(resolved.filename, "b.wav");

        let after_n = UtauNoteContext { lyric: "か", phonemes: "", previous_lyric: Some("ん"), ..Default::default() };
        let resolved = bank.resolve_note(&candidates, 60, &after_n).unwrap();
        assert_eq!(resolved.alias, "N か");
        assert_eq!(resolved.filename, "c.wav");

        let fallback = UtauNoteContext { lyric: "き", phonemes: "", previous_lyric: Some("あ"), ..Default::default() };
        let resolved = bank.resolve_note(&alias_candidates("き", "", false), 60, &fallback).unwrap();
        assert_eq!(resolved.alias, "き");
        assert_eq!(resolved.filename, "f.wav");
        assert!(resolved.mapping.unwrap().contains("CV fallback"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cvvc_uses_transition_alias_and_applies_note_end_vc_range() {
        let root = temp_bank("cvvc");
        std::fs::write(
            root.join("oto.ini"),
            "ka_a.wav=k a,10,0,-100,20,5\n\
na_ka.wav=n か,11,0,-110,21,6\n\
sa_a.wav=s a,12,0,-120,22,7\n\
vc_s.wav=a s,100,0,-250,30,9\n\
ka.wav=か,13,0,-130,23,8\n\
ki.wav=き,14,0,-140,24,9\n",
        )
        .unwrap();
        let bank = UtauBank::load(&root).unwrap();
        assert_eq!(bank.info().bank_type, UtauBankType::Cvvc);

        let transition = UtauNoteContext {
            lyric: "a",
            phonemes: "",
            previous_lyric: Some("ka"),
            ..Default::default()
        };
        let resolved = bank
            .resolve_note(&alias_candidates("a", "", false), 60, &transition)
            .unwrap();
        assert_eq!(resolved.alias, "k a");
        assert_eq!(resolved.filename, "ka_a.wav");
        assert!(resolved.mapping.unwrap().starts_with("CVVC: k a"));

        let n_transition = UtauNoteContext {
            lyric: "か",
            phonemes: "",
            previous_lyric: Some("na"),
            ..Default::default()
        };
        let resolved = bank
            .resolve_note(&alias_candidates("か", "", false), 60, &n_transition)
            .unwrap();
        assert_eq!(resolved.alias, "n か");
        assert_eq!(resolved.filename, "na_ka.wav");

        let fallback = UtauNoteContext {
            lyric: "き",
            phonemes: "",
            previous_lyric: Some("ka"),
            ..Default::default()
        };
        let resolved = bank
            .resolve_note(&alias_candidates("き", "", false), 60, &fallback)
            .unwrap();
        assert_eq!(resolved.alias, "き");
        assert!(resolved.mapping.unwrap().contains("CV fallback"));

        let with_vc = UtauNoteContext {
            lyric: "か",
            phonemes: "",
            previous_lyric: Some("ka"),
            next_lyric: Some("さ"),
            ..Default::default()
        };
        let resolved = bank
            .resolve_note(&alias_candidates("か", "", false), 60, &with_vc)
            .unwrap();
        assert_eq!(resolved.filename, "ka_a.wav");
        assert_eq!(resolved.offset_ms, 100.0);
        assert_eq!(resolved.cutoff_ms, -250.0);
        assert!(resolved.mapping.unwrap().contains("VC: a s"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn turkish_and_other_lyrics_keep_cv_behavior_on_non_vcv_banks() {
        let root = temp_bank("turkish-regression");
        std::fs::write(
            root.join("oto.ini"),
            "a.wav=a la,0,0,0,10,0\n\
la.wav=la,0,0,0,11,0\n\
ka.wav=ka,0,0,0,12,0\n\
ki.wav=ki,0,0,0,13,0\n\
merhaba.wav=merhaba,0,0,0,14,0\n",
        )
        .unwrap();
        let bank = UtauBank::load(&root).unwrap();
        assert_eq!(bank.info().bank_type, UtauBankType::Cv);
        let context = UtauNoteContext {
            lyric: "la",
            phonemes: "",
            previous_lyric: Some("a"),
            ..Default::default()
        };
        let resolved = bank
            .resolve_note(&alias_candidates("la", "", true), 60, &context)
            .unwrap();
        assert_eq!(resolved.alias, "la");
        assert_eq!(resolved.filename, "la.wav");
        let resolved = bank
            .resolve_note(&alias_candidates("merhaba", "", true), 60, &context)
            .unwrap();
        assert_eq!(resolved.alias, "merhaba");
        assert_eq!(resolved.filename, "merhaba.wav");
        let _ = std::fs::remove_dir_all(&root);

        // Turkish words on a VCV bank also resolve to their plain CV alias.
        let vcv = temp_bank("turkish-vcv");
        std::fs::write(
            vcv.join("oto.ini"),
            "a.wav=a か,0,0,0,0,0\n\
b.wav=i か,0,0,0,0,0\n\
c.wav=- か,0,0,0,0,0\n\
d.wav=N か,0,0,0,0,0\n\
merhaba.wav=merhaba,0,0,0,15,0\n",
        )
        .unwrap();
        let bank = UtauBank::load(&vcv).unwrap();
        assert_eq!(bank.info().bank_type, UtauBankType::Vcv);
        let resolved = bank
            .resolve_note(&alias_candidates("merhaba", "", true), 60, &context)
            .unwrap();
        assert_eq!(resolved.alias, "merhaba");
        assert_eq!(resolved.filename, "merhaba.wav");
        let _ = std::fs::remove_dir_all(&vcv);
    }

    #[test]
    fn oto_cutoff_uses_utau_offset_and_end_semantics() {
        let (start, end) = oto_range_seconds(0.0, 75.179, 0.6);
        assert!((start - 0.0).abs() < 1e-9);
        assert!((end - (0.6 - 0.075179)).abs() < 1e-9);
        let (start, end) = oto_range_seconds(100.0, -250.0, 2.0);
        assert!((start - 0.1).abs() < 1e-9);
        assert!((end - 0.35).abs() < 1e-9);
        let (_, end) = oto_range_seconds(0.0, 0.0, 0.6);
        assert!((end - 0.6).abs() < 1e-9);
    }

    #[test]
    fn romaji_lyrics_resolve_kana_aliases_in_the_bank_aliases() {
        for lyric in ["la", "li", "lu", "le", "lo", "ra", "ri", "ru", "re", "ro"] {
            let expected = match lyric {
                "la" | "ra" => "ら",
                "li" | "ri" => "り",
                "lu" | "ru" => "る",
                "le" | "re" => "れ",
                _ => "ろ",
            };
            let candidates = alias_candidates(lyric, "", false);
            assert!(
                candidates.iter().any(|candidate| candidate == expected),
                "{lyric} candidates did not include {expected}: {candidates:?}"
            );
        }
        assert!(alias_candidates("çok", "", false).contains(&"chok".to_owned()));
        let forms = alias_candidates("güzel", "", false);
        assert!(forms.contains(&"gyu".to_owned()), "{forms:?}");
        assert!(forms.contains(&"zel".to_owned()), "{forms:?}");
    }

    #[test]
    fn utau_catalog_reads_shift_jis_character_txt_and_yaml_artwork() {
        let root = temp_bank("artwork");
        write_tone(&root.join("a.wav"), 0.3);
        std::fs::write(root.join("oto.ini"), "a.wav=ら,0,10,20,15,5\n").unwrap();
        let mut icon = Vec::new();
        let bitmap = image::RgbImage::from_fn(100, 100, |x, y| {
            image::Rgb([(x * 2) as u8, (y * 2) as u8, 128])
        });
        image::DynamicImage::ImageRgb8(bitmap)
            .write_to(
                &mut std::io::Cursor::new(&mut icon),
                image::ImageFormat::Bmp,
            )
            .unwrap();
        std::fs::write(root.join("Rei.bmp"), &icon).unwrap();
        let mut portrait = Vec::new();
        let image = image::RgbaImage::from_fn(200, 300, |x, y| {
            image::Rgba([(x % 255) as u8, (y % 255) as u8, 200, 255])
        });
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut portrait),
                image::ImageFormat::Png,
            )
            .unwrap();
        std::fs::write(root.join("Adachi Rei.png"), &portrait).unwrap();
        let (text, _, errors) = encoding_rs::SHIFT_JIS.encode("name=足立レイ\nimage=Rei.bmp\n");
        assert!(!errors);
        std::fs::write(root.join("character.txt"), text.as_ref()).unwrap();
        std::fs::write(
            root.join("character.yaml"),
            "portrait: Adachi Rei.png\ndefault_phonemizer: JapanesePresampPhonemizer\n",
        )
        .unwrap();

        let bank = UtauBank::load(&root).unwrap();
        let (icon_path, portrait_path) = bank.artwork_paths();
        assert_eq!(
            icon_path.as_deref().and_then(std::path::Path::file_name),
            Some(std::ffi::OsStr::new("Rei.bmp"))
        );
        assert_eq!(
            portrait_path.as_deref().and_then(std::path::Path::file_name),
            Some(std::ffi::OsStr::new("Adachi Rei.png"))
        );
        let (entry, _) = catalog_entry(&root).unwrap().unwrap();
        let icon = entry.icon.expect("BMP icon artwork must be loaded");
        let portrait = entry.portrait.expect("PNG portrait artwork must be loaded");
        let png_size = |artwork: &crate::synthesis::voice::VoiceArtwork| match artwork {
            crate::synthesis::voice::VoiceArtwork::File { bytes, uri, .. } => {
                assert!(
                    bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
                    "artwork must be encoded as PNG"
                );
                assert!(uri.ends_with(".png"));
                (
                    u32::from_be_bytes(bytes[16..20].try_into().unwrap()),
                    u32::from_be_bytes(bytes[20..24].try_into().unwrap()),
                )
            }
            _ => panic!("expected file artwork"),
        };
        assert_eq!(png_size(&icon), (100, 100));
        assert_eq!(png_size(&portrait), (200, 300));
        let _ = std::fs::remove_dir_all(&root);
    }
}
