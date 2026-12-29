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

/// Canonical token of each Turkish phoneme in the unified bank catalogue.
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

fn canonical_token(name: &str) -> Option<&'static str> {
    TOKENS
        .iter()
        .find(|&&(phoneme, _, _)| phoneme == name)
        .map(|&(_, token, _)| token)
}

/// Nearest system symbols when the canonical token is absent from a bank.
/// Japanese first, then English ARPAbet equivalents.
fn fallback_symbols(name: &str) -> &'static [&'static str] {
    match name {
        "a." => &["a", "aa", "ah"],
        "e." => &["e", "eh"],
        "i." => &["i", "ih", "iy"],
        "o." => &["o", "ow", "ao"],
        "u." => &["u", "uw"],
        "E." => &["ae", "e"],
        "I." => &["i", "ih", "iy"],
        "O." => &["o", "ow", "ao"],
        "U." => &["u", "uw", "uh"],
        "b." => &["b"],
        "c." => &["j", "jh"],
        "C." => &["ch", "c"],
        "d." => &["d"],
        "f." => &["f"],
        "g." => &["g"],
        "h." => &["h", "hh"],
        "j." => &["j", "zh", "jh"],
        "k." => &["k"],
        "l." => &["l", "r"],
        "m." => &["m"],
        "n." => &["n"],
        "ng." => &["N", "ng"],
        "p." => &["p"],
        "r." => &["r", "l"],
        "rr." => &["r", "rr"],
        "s." => &["s"],
        "S." => &["sh", "s"],
        "t." => &["t"],
        "th." => &["s", "th"],
        "ts." => &["ts", "ch", "t"],
        "v." => &["v"],
        "w." => &["w"],
        "y." => &["y", "j"],
        "z." => &["z", "ts"],
        "by." => &["by", "b"],
        "dy." => &["dy", "d"],
        "gy." => &["gy", "g"],
        "hy." => &["hy", "h", "hh"],
        "ky." => &["ky", "k"],
        "ly." => &["ly", "l", "r"],
        "my." => &["my", "m"],
        "ny." => &["ny", "n"],
        "py." => &["py", "p"],
        "ry." => &["ry", "r"],
        "ty." => &["ty", "t"],
        _ => &[],
    }
}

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

    fn by_token(&self, token: &str) -> Option<&Entry> {
        let mut matches: Vec<&Entry> = self
            .entries
            .values()
            .filter(|entry| entry.token == token)
            .collect();
        matches.sort_by(|left, right| left.name.cmp(&right.name));
        matches.into_iter().next()
    }

    fn by_bank_equivalent(&self, token: &str) -> Option<&Entry> {
        for prefix in ["ARP_", "ROM_"] {
            let Some(symbol) = token.strip_prefix(prefix) else {
                continue;
            };
            if let Some(entry) = self.entries.get(symbol) {
                return Some(entry);
            }
            if let Some(entry) = self
                .entries
                .values()
                .find(|entry| entry.name.eq_ignore_ascii_case(symbol))
            {
                return Some(entry);
            }
        }
        None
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
        let token = canonical_token(name)?;
        if let Some(entry) = self.by_token(token) {
            return Some(entry);
        }
        if let Some(entry) = self.by_bank_equivalent(token) {
            return Some(entry);
        }
        fallback_symbols(name)
            .iter()
            .find_map(|symbol| self.entries.get(*symbol))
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

    fn resolve_with(&self, lyrics: &str, field: fn(&Entry) -> &str) -> Result<Vec<Vec<String>>, String> {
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
                    mapped.push(field(entry).to_owned());
                }
                output.push(mapped);
            }
        }
        if output.is_empty() {
            return Err("Turkish lyrics contain no synthesizable phonemes".into());
        }
        Ok(output)
    }

    /// Resolve to the bank's own system names (the table `name` column).
    pub(super) fn resolve_symbols(&self, lyrics: &str) -> Result<Vec<Vec<String>>, String> {
        self.resolve_with(lyrics, |entry| entry.name.as_str())
    }

    /// Resolve to the bank table's token column.
    pub(super) fn resolve_tokens(&self, lyrics: &str) -> Result<Vec<Vec<String>>, String> {
        self.resolve_with(lyrics, |entry| entry.token.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    const JAPANESE_SYSTEM: &[(&str, &str, &str)] = &[
        ("a", "a", "vowel"), ("i", "i", "vowel"), ("u", "u", "vowel"),
        ("e", "e", "vowel"), ("o", "o", "vowel"), ("N", "N", "nasal"),
        ("ae", "ARP_ae", "vowel"), ("b", "p", "stop"), ("d", "t", "stop"),
        ("g", "k", "stop"), ("f", "f", "fricative"), ("h", "x", "fricative"),
        ("k", "kh", "stop"), ("m", "m", "nasal"), ("n", "n", "nasal"),
        ("p", "ph", "stop"), ("r", "l", "liquid"), ("s", "s", "fricative"),
        ("sh", "s\\", "fricative"), ("ch", "ts\\h", "affricate"),
        ("j", "ts\\", "affricate"), ("z", "ts", "affricate"),
        ("ts", "tsh", "affricate"), ("t", "th", "stop"),
        ("v", "ARP_v", "fricative"), ("w", "w", "semivowel"),
        ("y", "j", "semivowel"), ("ky", "ROM_ky", "stop"),
        ("ry", "ROM_ry", "liquid"), ("cl", "cl", "silence"),
    ];

    const JAPANESE_EXPECTED: &[(&str, &str, &str)] = &[
        ("a.", "a", "a"), ("b.", "b", "p"), ("c.", "j", "ts\\"),
        ("C.", "ch", "ts\\h"), ("d.", "d", "t"), ("e.", "e", "e"),
        ("E.", "ae", "ARP_ae"), ("f.", "f", "f"), ("g.", "g", "k"),
        ("h.", "h", "x"), ("I.", "i", "i"), ("i.", "i", "i"),
        ("j.", "j", "ts\\"), ("k.", "k", "kh"), ("l.", "r", "l"),
        ("m.", "m", "m"), ("n.", "n", "n"), ("ng.", "N", "N"),
        ("o.", "o", "o"), ("O.", "o", "o"), ("p.", "p", "ph"),
        ("r.", "r", "l"), ("rr.", "r", "l"), ("s.", "s", "s"),
        ("S.", "sh", "s\\"), ("t.", "t", "th"), ("th.", "s", "s"),
        ("ts.", "ts", "tsh"), ("u.", "u", "u"), ("U.", "u", "u"),
        ("v.", "v", "ARP_v"), ("w.", "w", "w"), ("y.", "y", "j"),
        ("z.", "z", "ts"), ("by.", "b", "p"), ("dy.", "d", "t"),
        ("gy.", "g", "k"), ("hy.", "h", "x"), ("ky.", "ky", "ROM_ky"),
        ("ly.", "ry", "ROM_ry"), ("my.", "m", "m"), ("ny.", "n", "n"),
        ("py.", "p", "ph"), ("ry.", "ry", "ROM_ry"), ("ty.", "t", "th"),
    ];

    const ENGLISH_ARPABET: &[(&str, &str, &str)] = &[
        ("aa", "ARP_aa", "vowel"), ("ae", "ARP_ae", "vowel"),
        ("ah", "ARP_ah", "vowel"), ("ao", "ARP_ao", "vowel"),
        ("aw", "ARP_aw", "diphthong"), ("ay", "ARP_ay", "diphthong"),
        ("b", "ARP_b", "stop"), ("ch", "ARP_ch", "affricate"),
        ("d", "ARP_d", "stop"), ("dh", "ARP_dh", "fricative"),
        ("eh", "ARP_eh", "vowel"), ("er", "ARP_er", "vowel"),
        ("ey", "ARP_ey", "diphthong"), ("f", "ARP_f", "fricative"),
        ("g", "ARP_g", "stop"), ("hh", "ARP_hh", "fricative"),
        ("ih", "ARP_ih", "vowel"), ("iy", "ARP_iy", "vowel"),
        ("jh", "ARP_jh", "affricate"), ("k", "ARP_k", "stop"),
        ("l", "ARP_l", "liquid"), ("m", "ARP_m", "nasal"),
        ("n", "ARP_n", "nasal"), ("ng", "ARP_ng", "nasal"),
        ("ow", "ARP_ow", "diphthong"), ("oy", "ARP_oy", "diphthong"),
        ("p", "ARP_p", "stop"), ("r", "ARP_r", "liquid"),
        ("s", "ARP_s", "fricative"), ("sh", "ARP_sh", "fricative"),
        ("t", "ARP_t", "stop"), ("th", "ARP_th", "fricative"),
        ("uh", "ARP_uh", "vowel"), ("uw", "ARP_uw", "vowel"),
        ("v", "ARP_v", "fricative"), ("w", "ARP_w", "semivowel"),
        ("y", "ARP_y", "semivowel"), ("z", "ARP_z", "fricative"),
        ("zh", "ARP_zh", "fricative"), ("cl", "ARP_cl", "stop"),
    ];

    const ENGLISH_EXPECTED: &[(&str, &str, &str)] = &[
        ("a.", "aa", "ARP_aa"), ("b.", "b", "ARP_b"),
        ("c.", "jh", "ARP_jh"), ("C.", "ch", "ARP_ch"),
        ("d.", "d", "ARP_d"), ("e.", "eh", "ARP_eh"),
        ("E.", "ae", "ARP_ae"), ("f.", "f", "ARP_f"),
        ("g.", "g", "ARP_g"), ("h.", "hh", "ARP_hh"),
        ("I.", "ih", "ARP_ih"), ("i.", "ih", "ARP_ih"),
        ("j.", "zh", "ARP_zh"), ("k.", "k", "ARP_k"),
        ("l.", "l", "ARP_l"), ("m.", "m", "ARP_m"),
        ("n.", "n", "ARP_n"), ("ng.", "ng", "ARP_ng"),
        ("o.", "ow", "ARP_ow"), ("O.", "ow", "ARP_ow"),
        ("p.", "p", "ARP_p"), ("r.", "r", "ARP_r"),
        ("rr.", "r", "ARP_r"), ("s.", "s", "ARP_s"),
        ("S.", "sh", "ARP_sh"), ("t.", "t", "ARP_t"),
        ("th.", "th", "ARP_th"), ("ts.", "ch", "ARP_ch"),
        ("u.", "uw", "ARP_uw"), ("U.", "uw", "ARP_uw"),
        ("v.", "v", "ARP_v"), ("w.", "w", "ARP_w"),
        ("y.", "y", "ARP_y"), ("z.", "z", "ARP_z"),
        ("by.", "b", "ARP_b"), ("dy.", "d", "ARP_d"),
        ("gy.", "g", "ARP_g"), ("hy.", "hh", "ARP_hh"),
        ("ky.", "k", "ARP_k"), ("ly.", "l", "ARP_l"),
        ("my.", "m", "ARP_m"), ("ny.", "n", "ARP_n"),
        ("py.", "p", "ARP_p"), ("ry.", "r", "ARP_r"),
        ("ty.", "t", "ARP_t"),
    ];

    fn catalogue_dir(tag: &str, language: &str, rows: &[(&str, &str, &str)]) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("vokaledit-turkish-{tag}-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut tsv = String::from("Language\tPhoneme (System)\tPhoneme (XSAMPA)\tSys. Category\n");
        for &(symbol, token, class) in rows {
            tsv.push_str(&format!("{language}\t{symbol}\t{token}\t{class}\n"));
        }
        tsv.push_str(&format!("{language}\tsil\tsil\tsilence\n"));
        std::fs::write(dir.join("phoneme-table.tsv"), tsv).unwrap();
        dir
    }

    fn flat_syllables(syllables: Vec<Vec<String>>) -> String {
        syllables.into_iter().flatten().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn japanese_system_table_resolves_all_45_phonemes() {
        let dir = catalogue_dir("jp-45", "japanese", JAPANESE_SYSTEM);
        let catalog = PhonemeCatalog::load(&dir).unwrap();
        let turkish = Turkish::load(&dir, Language::Japanese, &catalog);
        assert_eq!(PHONEME_NAMES.len(), 45);
        assert_eq!(JAPANESE_EXPECTED.len(), 45);
        for &(name, symbol, token) in JAPANESE_EXPECTED {
            let entry = turkish.table().lookup(name).unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(entry.name, symbol, "symbol {name}");
            assert_eq!(entry.token, token, "token {name}");
        }
        let map = |name: &str| {
            JAPANESE_EXPECTED
                .iter()
                .find(|&&(phoneme, _, _)| phoneme == name)
                .map(|&(_, symbol, token)| (symbol, token))
                .unwrap()
        };
        for &(word, _, _, _) in WORDS {
            let expected_tokens = phonemes(&key(word))
                .into_iter()
                .map(|name| map(name).1)
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(
                flat_syllables(turkish.resolve_tokens(word).unwrap()),
                expected_tokens,
                "tokens {word}"
            );
            assert!(
                turkish.resolve_symbols(word).is_ok(),
                "symbols {word}"
            );
        }
        for &(word, expected_symbols, expected_tokens) in &[
            ("can", "j a n", "ts\\ a n"),
            ("dayanıca", "d a y a n i j a", "t a j a n i ts\\ a"),
            ("çocuk", "ch o j u k", "ts\\h o ts\\ u kh"),
            ("ışık", "i sh i k", "i s\\ i kh"),
            ("şarkı", "sh a r k i", "s\\ a l kh i"),
            ("çiçek", "ch i ch e k", "ts\\h i ts\\h e kh"),
            ("göz", "g o z", "k o ts"),
            ("süt", "s u t", "s u th"),
            ("ağaç", "a a ch", "a a ts\\h"),
        ] {
            assert_eq!(
                flat_syllables(turkish.resolve_symbols(word).unwrap()),
                expected_symbols,
                "symbols {word}"
            );
            assert_eq!(
                flat_syllables(turkish.resolve_tokens(word).unwrap()),
                expected_tokens,
                "tokens {word}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn english_arpabet_table_resolves_all_45_phonemes_and_words() {
        let dir = catalogue_dir("en-45", "english", ENGLISH_ARPABET);
        let catalog = PhonemeCatalog::load(&dir).unwrap();
        let turkish = Turkish::load(&dir, Language::English, &catalog);
        assert_eq!(ENGLISH_EXPECTED.len(), 45);
        for &(name, symbol, token) in ENGLISH_EXPECTED {
            let entry = turkish.table().lookup(name).unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(entry.name, symbol, "symbol {name}");
            assert_eq!(entry.token, token, "token {name}");
        }
        for &(word, _, _, _) in WORDS {
            let symbols = turkish.resolve_symbols(word).unwrap();
            let tokens = turkish.resolve_tokens(word).unwrap();
            assert_eq!(symbols.iter().flatten().count(), phonemes(&key(word)).len(), "{word}");
            assert_eq!(tokens.iter().flatten().count(), phonemes(&key(word)).len(), "{word}");
        }
        for word in ["can", "dayanıca", "çocuk", "ışık", "şarkı", "çiçek", "göz", "süt", "ağaç"] {
            assert!(turkish.resolve_symbols(word).is_ok(), "symbols {word}");
            assert!(turkish.resolve_tokens(word).is_ok(), "tokens {word}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn assert_catalogue_resolution(
        tag: &str,
        language: &str,
        target: Language,
        rows: &[(&str, &str, &str)],
        expected: &[(&str, &str, &str)],
    ) {
        use crate::model::PhonemeFormat;
        use crate::synthesis::score::pronunciation::Phone;
        use crate::synthesis::score::LyricFrontend;
        use crate::synthesis::voice::{PreparedTree, VoiceFamily};

        let dir = catalogue_dir(tag, language, rows);
        let frontend = LyricFrontend::with_format(
            &dir,
            language,
            &[language.to_owned()],
            PhonemeFormat::System,
        )
        .unwrap();
        let list: Vec<(&str, &str)> = rows
            .iter()
            .map(|&(symbol, _, class)| (symbol, class))
            .chain(std::iter::once(("sil", "silence")))
            .collect();
        let set_name = format!("{language}-phones");
        let tree = PreparedTree::test_phone_tree(&[(&set_name, &list)], &list);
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
        let map = |name: &str| {
            expected
                .iter()
                .find(|&&(phoneme, _, _)| phoneme == name)
                .map(|&(_, _, token)| token)
                .unwrap()
        };
        for (row, &(word, _, _, _)) in rows.iter().zip(WORDS) {
            assert_eq!(row.kind, 0, "{word}: {:?}", row.error);
            assert_eq!(row.error, None, "{word}");
            assert_eq!(row.language, target, "{word}");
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
            let expected_tokens = phonemes(&key(word))
                .into_iter()
                .map(map)
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(shown.join(" "), expected_tokens, "{word}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_expected_word_resolves_through_a_japanese_system_catalogue() {
        assert_catalogue_resolution(
            "jp-owner",
            "japanese",
            Language::Japanese,
            JAPANESE_SYSTEM,
            JAPANESE_EXPECTED,
        );
    }

    #[test]
    fn every_expected_word_resolves_through_an_english_arpabet_catalogue() {
        assert_catalogue_resolution(
            "en-owner",
            "english",
            Language::English,
            ENGLISH_ARPABET,
            ENGLISH_EXPECTED,
        );
    }
}
