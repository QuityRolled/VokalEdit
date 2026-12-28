//! Turkish lyric frontend backed by deterministic SynthV Flat tables.
//!
//! The conversion has four fixed layers:
//! 1. Turkish spelling -> ASCII key (`ç` -> `ch`, `ş` -> `sh`, `ı` -> `eu`,
//!    `ö` -> `oe`, `ü` -> `ue`, `ğ` is silent, `â/î/û` become `a/i/u`).
//! 2. ASCII key -> phoneme name with longest-match graphemes.
//! 3. Phoneme name -> token from the selected bank's own phone table.
//! 4. No word-specific overrides and no language override.
//!
//! Missing table names fall back to a safe bank-table alias when one exists.
//! Otherwise a clear error becomes a normal note error instead of a crash.

use crate::model::{Language, PhonemeCatalog};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub(super) const PHONEME_NAMES: [&str; 45] = [
    "a.", "b.", "c.", "C.", "d.", "e.", "E.", "f.", "g.", "h.", "I.", "i.", "j.", "k.",
    "l.", "m.", "n.", "ng.", "o.", "O.", "p.", "r.", "rr.", "s.", "S.", "t.", "th.",
    "ts.", "u.", "U.", "v.", "w.", "y.", "z.", "by.", "dy.", "gy.", "hy.", "ky.", "ly.",
    "my.", "ny.", "py.", "ry.", "ty.",
];

const GRAPHEMES: &[(&str, &str)] = &[
    ("a", "a."), ("e", "e."), ("i", "i."), ("o", "o."), ("u", "u."), ("E", "E."),
    ("ae", "E."), ("eu", "I."), ("oe", "O."), ("ue", "U."),
    ("b", "b."), ("c", "c."), ("ch", "C."), ("d", "d."), ("f", "f."), ("g", "g."),
    ("h", "h."), ("j", "j."), ("k", "k."), ("l", "l."), ("m", "m."), ("n", "n."),
    ("ng", "ng."), ("p", "p."), ("r", "r."), ("rr", "rr."), ("s", "s."), ("sh", "S."),
    ("t", "t."), ("th", "th."), ("ts", "ts."), ("v", "v."), ("w", "w."), ("y", "y."),
    ("z", "z."),
    ("by", "by."), ("dy", "dy."), ("gy", "gy."), ("hy", "hy."), ("ky", "ky."),
    ("ly", "ly."), ("my", "my."), ("ny", "ny."), ("py", "py."), ("ry", "ry."),
    ("ty", "ty."),
];

fn grapheme_at(key: &str, index: usize) -> Option<(&'static str, &'static str)> {
    if index < key.len() {
        let first = key.as_bytes()[index];
        if index + 1 < key.len() {
            let second = key.as_bytes()[index + 1];
            for &(grapheme, phoneme) in GRAPHEMES {
                if grapheme.len() == 2 && grapheme.as_bytes() == [first, second] {
                    return Some((grapheme, phoneme));
                }
            }
        }
        for &(grapheme, phoneme) in GRAPHEMES {
            if grapheme.len() == 1 && grapheme.as_bytes()[0] == first {
                return Some((grapheme, phoneme));
            }
        }
    }
    None
}

/// Layer 1: Turkish spelling -> ASCII key.
pub(super) fn key(text: &str) -> String {
    let mut output = String::new();
    for character in text.chars() {
        let lower = match character {
            'İ' => 'i',
            'I' => 'ı',
            _ => character.to_lowercase().next().unwrap_or(character),
        };
        match lower {
            'ç' => output.push_str("ch"),
            'ş' => output.push_str("sh"),
            'ı' => output.push_str("eu"),
            'ö' => output.push_str("oe"),
            'ü' => output.push_str("ue"),
            'ğ' => {}
            'â' => output.push('a'),
            'î' => output.push('i'),
            'û' => output.push('u'),
            'a'..='z' if lower != 'q' && lower != 'x' => output.push(lower),
            _ => {}
        }
    }
    output
}

/// Layer 2: ASCII key -> dotted phoneme names with longest-match graphemes.
pub(super) fn phonemes(key: &str) -> Vec<&'static str> {
    let mut output = Vec::new();
    let mut index = 0;
    while index < key.len() {
        if let Some((grapheme, phoneme)) = grapheme_at(key, index) {
            output.push(phoneme);
            index += grapheme.len();
        } else {
            index += 1;
        }
    }
    output
}

fn is_vowel(phoneme: &str) -> bool {
    matches!(phoneme, "a." | "e." | "E." | "I." | "i." | "o." | "O." | "u." | "U.")
}

fn syllables(phonemes: &[&'static str]) -> Vec<Vec<&'static str>> {
    let vowels: Vec<usize> = phonemes
        .iter()
        .enumerate()
        .filter_map(|(index, phoneme)| is_vowel(phoneme).then_some(index))
        .collect();
    if vowels.is_empty() {
        return if phonemes.is_empty() {
            Vec::new()
        } else {
            vec![phonemes.to_vec()]
        };
    }
    let mut output = Vec::with_capacity(vowels.len());
    let mut onset = 0;
    for (position, &vowel) in vowels.iter().enumerate() {
        let end = match vowels.get(position + 1) {
            Some(&next) => {
                let cluster = next - vowel - 1;
                vowel + 1 + cluster.saturating_sub(1)
            }
            None => phonemes.len(),
        };
        output.push(phonemes[onset..end].to_vec());
        onset = end;
    }
    output
}

/// Convert one word or lyric to dotted phoneme syllables.
pub(super) fn resolve(lyrics: &str) -> Result<Vec<Vec<String>>, String> {
    let mut output = Vec::new();
    for word in lyrics.split_whitespace() {
        let names = phonemes(&key(word));
        for syllable in syllables(&names) {
            output.push(syllable.into_iter().map(str::to_owned).collect());
        }
    }
    if output.is_empty() {
        return Err("Turkish lyrics contain no synthesizable phonemes".into());
    }
    Ok(output)
}

/// One row of a bank phone table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub name: String,
    pub token: String,
    pub class: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Table {
    entries: HashMap<String, Entry>,
}

fn aliases(name: &str) -> &'static [&'static str] {
    match name {
        "E." => &["ae."],
        "I." => &["eu.", "M."],
        "O." => &["oe.", "9."],
        "U." => &["ue."],
        "C." => &["ch."],
        "S." => &["sh."],
        "c." => &["jh."],
        "j." => &["zh."],
        "by." => &["b."],
        "dy." => &["d."],
        "gy." => &["g."],
        "hy." => &["h."],
        "ky." => &["k."],
        "ly." => &["l."],
        "my." => &["m."],
        "ny." => &["n."],
        "py." => &["p."],
        "ry." => &["r."],
        "ty." => &["t."],
        _ => &[],
    }
}

impl Table {
    fn from_entries(entries: impl IntoIterator<Item = Entry>) -> Self {
        let mut table = Self::default();
        for entry in entries {
            table.entries.entry(entry.name.clone()).or_insert(entry);
        }
        table
    }

    fn parse_value(value: &serde_json::Value) -> Option<Self> {
        let rows = value.get("phonemes")?.as_array()?;
        let mut entries = Vec::new();
        for row in rows {
            let name = row.get("name")?.as_str()?;
            let token = row.get("token")?.as_str()?;
            let class = row
                .get("type")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown");
            entries.push(Entry {
                name: name.to_owned(),
                token: token.to_owned(),
                class: class.to_owned(),
            });
        }
        (!entries.is_empty()).then(|| Self::from_entries(entries))
    }

    /// Parse a SynthV Flat phone table (`{"phonemes":[...]}` or a bank-keyed
    /// collection such as `phones-all.json`).
    pub(super) fn from_json(source: &str, bank: Option<&str>) -> Result<Self, String> {
        let value: serde_json::Value =
            serde_json::from_str(source).map_err(|error| format!("Invalid phone table JSON: {error}"))?;
        if let Some(table) = Self::parse_value(&value) {
            return Ok(table);
        }
        for key in bank.into_iter().chain(["en", "jp", "es", "mndrn", "cntns", "kr"]) {
            if let Some(table) = value.get(key).and_then(Self::parse_value) {
                return Ok(table);
            }
        }
        Err("Phone table has no phoneme list".into())
    }

    /// Build a table from the installed phoneme catalogue for one voice language.
    pub(super) fn from_catalog(catalog: &PhonemeCatalog, target: Language) -> Self {
        let mut entries = Vec::new();
        for entry in catalog.for_language(target).filter(|entry| entry.language == Some(target)) {
            entries.push(Entry {
                name: entry.symbol.clone(),
                token: entry.xsampa.clone(),
                class: entry.category.clone(),
            });
        }
        for entry in catalog.for_language(target).filter(|entry| entry.language.is_none()) {
            entries.push(Entry {
                name: entry.symbol.clone(),
                token: entry.xsampa.clone(),
                class: entry.category.clone(),
            });
        }
        Self::from_entries(entries)
    }

    fn lookup(&self, name: &str) -> Option<&Entry> {
        if let Some(entry) = self.entries.get(name) {
            return Some(entry);
        }
        for alias in aliases(name) {
            if let Some(entry) = self.entries.get(*alias) {
                return Some(entry);
            }
        }
        if let Some(base) = name.strip_suffix('.') {
            if let Some(entry) = self.entries.get(base) {
                return Some(entry);
            }
        }
        None
    }

    pub(super) fn token(&self, name: &str) -> Option<&str> {
        self.lookup(name).map(|entry| entry.token.as_str())
    }

    pub(super) fn class(&self, name: &str) -> Option<&str> {
        self.lookup(name).map(|entry| entry.class.as_str())
    }

    pub(super) fn name_for_token(&self, token: &str) -> Option<&str> {
        self.entries
            .values()
            .find(|entry| entry.token == token)
            .map(|entry| entry.name.as_str())
    }

    pub(super) fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Turkish table state for one frontend. The table belongs to the selected
/// bank language so no token is written into the source code.
pub(super) struct Turkish {
    table: Table,
    target: Language,
}

fn bank_files(directory: &Path, target: Language) -> Vec<PathBuf> {
    let short = match target {
        Language::English => "en",
        Language::Japanese => "jp",
        Language::Spanish => "es",
        Language::Mandarin => "mndrn",
        Language::Cantonese => "cntns",
        Language::Korean => "kr",
        _ => target.id(),
    };
    let mut names = vec![
        format!("{}-phones.txt", target.phone_set()),
        format!("{}.txt", target.phone_set()),
        format!("{}-phones.txt", target.id()),
        format!("{}.txt", target.id()),
        format!("{short}.txt"),
        format!("{short}-phones.txt"),
    ];
    names.sort();
    names.dedup();
    names.into_iter().map(|name| directory.join(name)).collect()
}

fn load_table(directory: &Path, target: Language, catalog: &PhonemeCatalog) -> Table {
    let short = match target {
        Language::English => "en",
        Language::Japanese => "jp",
        Language::Spanish => "es",
        Language::Mandarin => "mndrn",
        Language::Cantonese => "cntns",
        Language::Korean => "kr",
        _ => target.id(),
    };
    for path in bank_files(directory, target) {
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(table) = Table::from_json(&source, Some(short)) {
            if !table.is_empty() {
                return table;
            }
        }
    }
    Table::from_catalog(catalog, target)
}

impl Turkish {
    pub(super) fn load(directory: &Path, target: Language, catalog: &PhonemeCatalog) -> Self {
        Self {
            table: load_table(directory, target, catalog),
            target,
        }
    }

    pub(super) fn target(&self) -> Language {
        self.target
    }

    pub(super) fn table(&self) -> &Table {
        &self.table
    }

    /// Resolve to the bank's own system names (the table `name` column).
    pub(super) fn resolve_symbols(&self, lyrics: &str) -> Result<Vec<Vec<String>>, String> {
        let mut output = Vec::new();
        for word in lyrics.split_whitespace() {
            let names = phonemes(&key(word));
            for syllable in syllables(&names) {
                let mut mapped = Vec::with_capacity(syllable.len());
                for name in syllable {
                    let entry = self.table.lookup(name).ok_or_else(|| {
                        format!(
                            "Turkish phoneme {name} is missing from the {} phone table",
                            self.target.label()
                        )
                    })?;
                    mapped.push(entry.name.clone());
                }
                output.push(mapped);
            }
        }
        if output.is_empty() {
            return Err("Turkish lyrics contain no synthesizable phonemes".into());
        }
        Ok(output)
    }

    /// Resolve to the bank table's token column.
    pub(super) fn resolve_tokens(&self, lyrics: &str) -> Result<Vec<Vec<String>>, String> {
        let mut output = Vec::new();
        for word in lyrics.split_whitespace() {
            let names = phonemes(&key(word));
            for syllable in syllables(&names) {
                let mut mapped = Vec::with_capacity(syllable.len());
                for name in syllable {
                    let entry = self.table.lookup(name).ok_or_else(|| {
                        format!(
                            "Turkish phoneme {name} is missing from the {} phone table",
                            self.target.label()
                        )
                    })?;
                    mapped.push(entry.token.clone());
                }
                output.push(mapped);
            }
        }
        if output.is_empty() {
            return Err("Turkish lyrics contain no synthesizable phonemes".into());
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKENS: &[(&str, &str, &str)] = &[
        ("a.", "a", "vowel"), ("e.", "e", "vowel"), ("E.", "ARP_ae", "vowel"),
        ("I.", "i\\", "vowel"), ("i.", "i", "vowel"), ("o.", "o", "vowel"),
        ("O.", "9", "vowel"), ("u.", "u", "vowel"), ("U.", "y", "vowel"),
        ("b.", "p", "stop"), ("c.", "ts`", "affricate"), ("C.", "ts\\h", "affricate"),
        ("d.", "t", "stop"), ("f.", "f", "fricative"), ("g.", "k", "stop"),
        ("h.", "x", "aspirate"), ("j.", "ARP_zh", "fricative"), ("k.", "kh", "stop"),
        ("l.", "l", "liquid"), ("m.", "m", "nasal"), ("n.", "n", "nasal"),
        ("ng.", "N", "nasal"), ("p.", "ph", "stop"), ("r.", "r", "liquid"),
        ("rr.", "rr", "trill"), ("s.", "s", "fricative"), ("S.", "s\\", "fricative"),
        ("t.", "th", "stop"), ("th.", "ARP_th", "fricative"), ("ts.", "tsh", "affricate"),
        ("v.", "ARP_v", "semivowel"), ("w.", "w", "semivowel"), ("y.", "j", "semivowel"),
        ("z.", "ts", "affricate"), ("by.", "ROM_by", "stop"), ("dy.", "ROM_dy", "stop"),
        ("gy.", "ROM_gy", "stop"), ("hy.", "ROM_hy", "aspirate"), ("ky.", "ROM_ky", "stop"),
        ("ly.", "ROM_ry", "liquid"), ("my.", "ROM_my", "nasal"), ("ny.", "ROM_ny", "nasal"),
        ("py.", "ROM_py", "stop"), ("ry.", "ROM_ry", "liquid"), ("ty.", "ROM_ty", "stop"),
    ];

    fn table() -> Table {
        Table::from_entries(TOKENS.iter().map(|&(name, token, class)| Entry {
            name: name.to_owned(),
            token: token.to_owned(),
            class: class.to_owned(),
        }))
    }

    fn json_table(bank: &str) -> String {
        let rows: Vec<_> = TOKENS
            .iter()
            .map(|&(name, token, class)| {
                serde_json::json!({"name": name, "type": class, "token": token})
            })
            .collect();
        serde_json::json!({"name": bank, "phonemes": rows}).to_string()
    }

    const WORDS: &[(&str, &str, &str, &str)] = &[
        ("ben", "ben", "b. e. n.", "p e n"),
        ("çok", "chok", "C. o. k.", "ts\\h o kh"),
        ("üç", "uech", "U. C.", "y ts\\h"),
        ("kalp", "kalp", "k. a. l. p.", "kh a l ph"),
        ("kalem", "kalem", "k. a. l. e. m.", "kh a l e m"),
        ("annem", "annem", "a. n. n. e. m.", "a n n e m"),
        ("güzel", "guezel", "g. U. z. e. l.", "k y ts e l"),
        ("göz", "goez", "g. O. z.", "k 9 ts"),
        ("süt", "suet", "s. U. t.", "s y th"),
        ("nasılsın", "naseulseun", "n. a. s. I. l. s. I. n.", "n a s i\\ l s i\\ n"),
        ("şanslıyım", "shansleuyeum", "S. a. n. s. l. I. y. I. m.", "s\\ a n s l i\\ j i\\ m"),
        ("kalabalık", "kalabaleuk", "k. a. l. a. b. a. l. I. k.", "kh a l a p a l i\\ kh"),
        ("yalnız", "yalneuz", "y. a. l. n. I. z.", "j a l n i\\ ts"),
        ("karlı", "karleu", "k. a. r. l. I.", "kh a r l i\\"),
        ("çay", "chay", "C. a. y.", "ts\\h a j"),
        ("çocuk", "chocuk", "C. o. c. u. k.", "ts\\h o ts` u kh"),
        ("dünya", "duenya", "d. U. ny. a.", "t y ROM_ny a"),
        ("makyaj", "makyaj", "m. a. ky. a. j.", "m a ROM_ky a ARP_zh"),
        ("ağaç", "aach", "a. a. C.", "a a ts\\h"),
        ("ışık", "eusheuk", "I. S. I. k.", "i\\ s\\ i\\ kh"),
        ("şarkı", "sharkeu", "S. a. r. k. I.", "s\\ a r kh i\\"),
        ("çiçek", "chichek", "C. i. C. e. k.", "ts\\h i ts\\h e kh"),
    ];

    fn flat_names(lyrics: &str) -> String {
        resolve(lyrics)
            .unwrap()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn flat_tokens(table: &Table, lyrics: &str) -> String {
        let mut output = Vec::new();
        for word in lyrics.split_whitespace() {
            for syllable in syllables(&phonemes(&key(word))) {
                for name in syllable {
                    output.push(table.token(name).unwrap().to_owned());
                }
            }
        }
        output.join(" ")
    }

    #[test]
    fn expected_22_words_match_key_phonemes_and_tokens() {
        let table = table();
        for &(word, expected_key, expected_phonemes, expected_tokens) in WORDS {
            assert_eq!(key(word), expected_key, "key {word}");
            assert_eq!(
                phonemes(&key(word)).join(" "),
                expected_phonemes,
                "phonemes {word}"
            );
            assert_eq!(flat_names(word), expected_phonemes, "resolve {word}");
            assert_eq!(flat_tokens(&table, word), expected_tokens, "tokens {word}");
        }
    }

    #[test]
    fn all_six_banks_resolve_the_45_phoneme_names() {
        let names = [
            ("en", "english-arpabet-phones"),
            ("jp", "japanese-romaji-phones"),
            ("es", "spanish-xsampa-phones"),
            ("mndrn", "mandarin-xsampa-phones"),
            ("cntns", "cantonese-xsampa-phones"),
            ("kr", "korean-xsampa-phones"),
        ];
        for (short, bank) in names {
            let table = Table::from_json(&json_table(bank), Some(short)).unwrap();
            for &(name, expected, _) in TOKENS {
                assert_eq!(table.token(name), Some(expected), "{bank} {name}");
            }
            assert_eq!(PHONEME_NAMES.len(), 45);
        }
    }

    #[test]
    fn turkish_lowercase_and_dropped_letters() {
        assert_eq!(flat_names("İSTANBUL"), flat_names("istanbul"));
        assert_eq!(flat_names("IŞIK"), flat_names("ışık"));
        assert_eq!(flat_names("GÜZEL"), flat_names("güzel"));
        assert_eq!(key("qQxX 123...!"), "");
        assert_eq!(key("şans2lı!"), "shansleu");
        assert_eq!(flat_names("ağaç"), "a. a. C.");
    }

    #[test]
    fn missing_names_fall_back_or_return_a_clear_error() {
        let mut entries: Vec<Entry> = TOKENS
            .iter()
            .filter(|&&(name, _, _)| name != "C." && name != "ch.")
            .map(|&(name, token, class)| Entry {
                name: name.to_owned(),
                token: token.to_owned(),
                class: class.to_owned(),
            })
            .collect();
        let table = Table::from_entries(entries.clone());
        let turkish = Turkish {
            table,
            target: Language::English,
        };
        let error = turkish.resolve_symbols("çok").unwrap_err();
        assert!(error.contains("C."), "{error}");

        entries.push(Entry {
            name: "ch.".into(),
            token: "ts\\h".into(),
            class: "affricate".into(),
        });
        let table = Table::from_entries(entries);
        let turkish = Turkish {
            table,
            target: Language::English,
        };
        assert_eq!(
            turkish.resolve_tokens("çok").unwrap().into_iter().flatten().collect::<Vec<_>>(),
            vec!["ts\\h", "o", "kh"]
        );
    }

    #[test]
    fn alias_and_base_fallback_use_only_bank_table_tokens() {
        let table = Table::from_entries([
            Entry { name: "ch.".into(), token: "ts\\h".into(), class: "affricate".into() },
            Entry { name: "o.".into(), token: "o".into(), class: "vowel".into() },
            Entry { name: "k".into(), token: "kh".into(), class: "stop".into() },
        ]);
        assert_eq!(table.token("C."), Some("ts\\h"));
        assert_eq!(table.token("k."), Some("kh"));
        assert_eq!(table.token("z."), None);
    }

    fn test_note(id: u64, onset: i64, duration: i64, lyrics: &str) -> crate::synthesis::plan::NoteInput {
        crate::synthesis::plan::NoteInput {
            id,
            onset: crate::synthesis::plan::LocalBlick(onset),
            duration,
            pitch: 60,
            lyrics: lyrics.into(),
            phonemes: String::new(),
            musical_type: "singing".into(),
            attributes: crate::model::Extra::new(),
            extensions: crate::model::Extra::new(),
        }
    }

    fn test_owner(notes: Vec<crate::synthesis::plan::NoteInput>) -> crate::synthesis::plan::OwnerInput {
        use crate::synthesis::plan::{GlobalBlick, OwnerInput, TempoMapping, TempoPoint, VoiceInput};
        OwnerInput {
            experiments: Default::default(),
            group_id: "turkish-bank-test".into(),
            content_offset: GlobalBlick(0),
            visible_begin: GlobalBlick(0),
            visible_end: None,
            section_bounds: None,
            pitch_offset: 0,
            notes,
            automation: Default::default(),
            pitch_controls: Vec::new(),
            system_pitch_delta: None,
            group_options: crate::model::Extra::new(),
            voice: VoiceInput {
                auto_pronunciation_adjustments: false,
                track_default_is_self: true,
                model_source_identity: None,
                database: serde_json::json!({"languageOverride": "turkish"}),
                instance_options: crate::model::Extra::new(),
                track_default_database: serde_json::json!({}),
                track_default_options: crate::model::Extra::new(),
                track_options: crate::model::Extra::new(),
                dictionary: None,
            },
            tempo: TempoMapping {
                origin_seconds: 0.0,
                points: vec![TempoPoint { position: GlobalBlick(0), bpm: 120.0 }],
                extensions: crate::model::Extra::new(),
                event_extensions: Vec::new(),
            },
            sample_rate: 44_100,
            output_options: crate::model::Extra::new(),
            project_options: crate::model::Extra::new(),
        }
    }

    #[test]
    fn every_expected_word_resolves_through_a_bank_catalogue() {
        use crate::model::PhonemeFormat;
        use crate::synthesis::score::pronunciation::Phone;
        use crate::synthesis::score::LyricFrontend;
        use crate::synthesis::voice::{PreparedTree, VoiceFamily};

        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("vokaledit-turkish-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut tsv = String::from("Language\tPhoneme (System)\tPhoneme (XSAMPA)\tSys. Category\n");
        for &(name, token, class) in TOKENS {
            tsv.push_str(&format!("english\t{name}\t{token}\t{class}\n"));
        }
        tsv.push_str("english\tsil\tsil\tsilence\n");
        std::fs::write(dir.join("phoneme-table.tsv"), tsv).unwrap();
        let frontend = LyricFrontend::with_format(&dir, "english", &["english".into()], PhonemeFormat::System).unwrap();
        let entries: Vec<(&str, &str)> = TOKENS
            .iter()
            .map(|&(name, _, class)| (name, class))
            .chain(std::iter::once(("sil", "silence")))
            .collect();
        let tree = PreparedTree::test_phone_tree(&[("english-phones", &entries)], &entries);
        let notes: Vec<_> = WORDS
            .iter()
            .enumerate()
            .map(|(index, &(word, _, _, _))| {
                let mut note = test_note(index as u64 + 1, index as i64 * 480, 480, word);
                note.attributes.insert("languageOverride".into(), "turkish".into());
                note
            })
            .collect();
        let input = test_owner(notes);
        let refs: Vec<&crate::synthesis::plan::NoteInput> = input.notes.iter().collect();
        let rows = crate::synthesis::score::pronunciation::resolve_owner(
            &refs,
            Language::Turkish,
            &input,
            &frontend,
            &tree,
            VoiceFamily::Sv2,
        )
        .unwrap();
        for (row, &(word, _, _, expected_tokens)) in rows.iter().zip(WORDS) {
            assert_eq!(row.kind, 0, "{word}: {:?}", row.error);
            assert_eq!(row.error, None, "{word}");
            assert_eq!(row.language, Language::English, "{word}");
            let mut shown = Vec::new();
            for syllable in &row.syllables {
                for phone in syllable {
                    match phone {
                        Phone::Stock(token) => shown.push(
                            frontend.display_token(row.language, token, true, &tree).unwrap(),
                        ),
                        Phone::Selected(phone) => shown.push(phone.token.clone()),
                    }
                }
            }
            assert_eq!(shown.join(" "), expected_tokens, "{word}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
