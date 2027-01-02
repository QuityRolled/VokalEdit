//! Turkish lyric frontend backed by deterministic SynthV Flat tables.
//!
//! The conversion has four fixed layers:
//! 1. Turkish spelling -> ASCII key (`ç` -> `ch`, `ş` -> `sh`, `ı` -> `eu`,
//!    `ö` -> `oe`, `ü` -> `Yu` (a `y.` glide followed by `u.`), `ğ` is silent,
//!    `â/î/û` become `a/i/u`).
//! 2. ASCII key -> phoneme name with longest-match graphemes.
//! 3. Phoneme name -> token from the selected bank's own phone table. `ı` uses
//!    `eu` when present, else an `e u` glide, then `u`, then `i`.
//! 4. No word-specific overrides and no language override.
//!
//! Missing table names fall back to a safe bank-table alias when one exists.
//! Otherwise a clear error becomes a normal note error instead of a crash.
//!
//! The fuller Japanese-bank mode (Settings > Rendering > Synthesis, on by
//! default) keeps the same frontend but uses `I` for `ı`, a single rounded
//! vowel for `ü`, the bank's `o` for `ö`, and leaves more of each note to the
//! vowel. Turning the setting off restores the exact older path.

use crate::model::{Language, PhonemeCatalog};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

static RICH_TURKISH_JAPANESE: AtomicBool = AtomicBool::new(true);

/// Settings switch: fuller Turkish pronunciation on Japanese voicebanks.
pub(crate) fn set_rich_turkish_japanese(enabled: bool) {
    RICH_TURKISH_JAPANESE.store(enabled, Ordering::Relaxed);
}

pub(crate) fn rich_turkish_japanese() -> bool {
    RICH_TURKISH_JAPANESE.load(Ordering::Relaxed)
}

#[allow(dead_code)]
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
    ("Y", "y."), ("I", "I."),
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
            'ü' => output.push_str("Yu"),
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

/// Fuller Japanese-bank key: `ı` stays `I`, `ü` becomes a single `ue` vowel
/// (`U.`, the bank's own sound or one full `u`), and `ö` becomes `oe` (`O.`,
/// the bank's own sound or one full `o`).
pub(super) fn key_rich(text: &str) -> String {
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
            'ı' => output.push('I'),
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
pub(crate) fn resolve(lyrics: &str) -> Result<Vec<Vec<String>>, String> {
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
    target: Option<Language>,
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

#[allow(dead_code)]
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

    fn eu_entry(&self) -> Option<&Entry> {
        self.entries
            .get("eu")
            .or_else(|| self.by_token("eu"))
    }

    /// Fuller mode for `ı`: use `I` when the bank has it, else its `I.` or
    /// `i\\` equivalent, else one nearest `i`. `eu` and the `e u` glide are
    /// deliberately never used here.
    fn resolve_i_rich(&self) -> Result<(Vec<&Entry>, Option<RichI>), String> {
        for name in ["I", "I.", "i\\"] {
            if let Some(entry) = self.entries.get(name) {
                return Ok((vec![entry], None));
            }
        }
        if let Some(entry) = self
            .entries
            .values()
            .filter(|entry| entry.token == "i\\")
            .min_by(|left, right| left.name.cmp(&right.name))
        {
            return Ok((vec![entry], None));
        }
        if let Some(entry) = self.lookup("i.") {
            return Ok((vec![entry], Some(RichI::NearestI)));
        }
        Err(self.missing("I"))
    }

    /// Resolve Turkish `ı` from the bank's own table. The order is fixed:
    /// a built-in `eu` symbol, then an `e` -> `u` glide pair, then `u`,
    /// then `i`. No symbol is invented outside the bank table.
    fn resolve_i(&self) -> Result<(Vec<&Entry>, Option<IChoice>), String> {
        if let Some(entry) = self.eu_entry() {
            return Ok((vec![entry], None));
        }
        let e = self.lookup("e.");
        let u = self.lookup("u.");
        if let (Some(e), Some(u)) = (e, u) {
            return Ok((vec![e, u], Some(IChoice::Glide)));
        }
        if let Some(entry) = self.lookup("u.") {
            return Ok((vec![entry], Some(IChoice::U)));
        }
        if let Some(entry) = self.lookup("i.") {
            return Ok((vec![entry], Some(IChoice::I)));
        }
        Err(self.missing("I."))
    }

    fn missing(&self, name: &str) -> String {
        format!(
            "Turkish phoneme {name} is missing from the {} phone table",
            self.target.map_or("selected", Language::label)
        )
    }

    fn resolve_name(&self, name: &str) -> Result<(Vec<&Entry>, Option<IChoice>), String> {
        if name == "I." {
            return self.resolve_i();
        }
        let entry = self.lookup(name).ok_or_else(|| self.missing(name))?;
        Ok((vec![entry], None))
    }

    fn resolve_name_rich(&self, name: &str) -> Result<(Vec<&Entry>, Option<RichI>), String> {
        if name == "I." {
            return self.resolve_i_rich();
        }
        let entry = self.lookup(name).ok_or_else(|| self.missing(name))?;
        Ok((vec![entry], None))
    }

    /// Map one manually written system token to bank symbols. A token that
    /// the bank lacks is replaced by the nearest symbol it does have, so a
    /// Turkish note never stops with a red error for such a symbol.
    fn map_manual_rich(&self, token: &str) -> Result<(Vec<String>, Option<String>), String> {
        if token == "eu" || token == "I" || token == "I." || token == "i\\" {
            let (entries, choice) = self.resolve_i_rich()?;
            let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
            let notice = choice.map(|_| self.i_notice_rich());
            return Ok((names, notice));
        }
        self.map_manual(token)
    }

    fn map_manual(&self, token: &str) -> Result<(Vec<String>, Option<String>), String> {
        if let Some(entry) = self.entries.get(token).or_else(|| self.by_token(token)) {
            return Ok((vec![entry.name.clone()], None));
        }
        if token == "eu" {
            let (entries, choice) = self.resolve_i()?;
            let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
            let notice = choice.map(|_| self.manual_notice(token, &names.join(" ")));
            return Ok((names, notice));
        }
        let canonical = TOKENS
            .iter()
            .find(|&&(name, canonical, _)| token == canonical || token == name.trim_end_matches('.'))
            .map(|&(name, _, _)| name);
        if let Some(name) = canonical {
            let (entries, choice) = self.resolve_name(name)?;
            let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
            if entries.len() == 1 && entries[0].name == token {
                return Ok((names, None));
            }
            if name == "I." && choice.is_none() {
                return Ok((names, None));
            }
            let notice = self.manual_notice(token, &names.join(" "));
            return Ok((names, Some(notice)));
        }
        let vowel = token.chars().any(|c| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'A' | 'E' | 'I' | 'O' | 'U'));
        let mut candidates: Vec<&Entry> = self
            .entries
            .values()
            .filter(|entry| {
                let class = entry.class.to_ascii_lowercase();
                matches!(class.as_str(), "vowel" | "diphthong") == vowel
            })
            .collect();
        if candidates.is_empty() {
            candidates = self.entries.values().collect();
        }
        candidates.sort_by(|left, right| {
            let distance = |entry: &Entry| {
                edit_distance(token, &entry.name)
                    .min(edit_distance(token, &entry.token))
            };
            distance(left)
                .cmp(&distance(right))
                .then_with(|| left.name.cmp(&right.name))
        });
        let Some(nearest) = candidates.first() else {
            return Err("Phone table has no phoneme list".into());
        };
        let notice = self.manual_notice(token, &nearest.name);
        Ok((vec![nearest.name.clone()], Some(notice)))
    }

    fn manual_notice(&self, from: &str, to: &str) -> String {
        let bank = self.target.map_or("selected", Language::label);
        format!(
            "TR: {bank} bankasında '{from}' yok; onun yerine '{to}' kullanıldı.\nEN: The {bank} bank has no '{from}' sound; '{to}' is used instead."
        )
    }

    fn i_notice_rich(&self) -> String {
        let bank = self.target.map_or("selected", Language::label);
        format!(
            "TR: {bank} bankasında I (ı) yok; ı için en yakın i kullanıldı.\nEN: The {bank} bank has no I (ı) sound; the nearest i is used for ı."
        )
    }

    fn i_notice(&self, choice: IChoice) -> String {
        let bank = self.target.map_or("selected", Language::label);
        match choice {
            IChoice::Glide => format!(
                "TR: {bank} bankasında eu (ı) yok; ı için e→u kayması kullanıldı (e u).\nEN: The {bank} bank has no eu (ı) sound; e→u glide is used for ı (e u)."
            ),
            IChoice::U => format!(
                "TR: {bank} bankasında eu (ı) yok; ı için u kullanıldı.\nEN: The {bank} bank has no eu (ı) sound; u is used for ı."
            ),
            IChoice::I => format!(
                "TR: {bank} bankasında eu (ı) yok; ı için i kullanıldı.\nEN: The {bank} bank has no eu (ı) sound; i is used for ı."
            ),
        }
    }

    pub(super) fn token(&self, name: &str) -> Option<&str> {
        if name == "I." {
            if let Ok((entries, _)) = self.resolve_i() {
                return entries.first().map(|entry| entry.token.as_str());
            }
            return None;
        }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IChoice {
    Glide,
    U,
    I,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RichI {
    NearestI,
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    for (i, a) in left.chars().enumerate() {
        let mut current = vec![i + 1; right.len() + 1];
        for (j, b) in right.iter().enumerate() {
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + usize::from(a != *b));
        }
        previous = current;
    }
    previous[right.len()]
}

/// Turkish table state for one frontend. The table belongs to the selected
/// bank language so no token is written into the source code.
#[allow(dead_code)]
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
        if let Ok(mut table) = Table::from_json(&source, Some(short)) {
            if !table.is_empty() {
                table.target = Some(target);
                return table;
            }
        }
    }
    let mut table = Table::from_catalog(catalog, target);
    table.target = Some(target);
    table
}

#[allow(dead_code)]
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

    fn rich_for(&self) -> bool {
        self.target == Language::Japanese && rich_turkish_japanese()
    }

    fn resolve_with(&self, lyrics: &str, field: fn(&Entry) -> &str, rich: bool) -> Result<Resolved, String> {
        let mut output = Vec::new();
        let mut notices = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for word in lyrics.split_whitespace() {
            let names = if rich { phonemes(&key_rich(word)) } else { phonemes(&key(word)) };
            for syllable in syllables(&names) {
                let mut mapped = Vec::new();
                for name in syllable {
                    if rich {
                        let (entries, choice) = self.table.resolve_name_rich(name)?;
                        for entry in entries {
                            mapped.push(field(entry).to_owned());
                        }
                        if choice.is_some() {
                            let notice = self.table.i_notice_rich();
                            if seen.insert(notice.clone()) {
                                notices.push(notice);
                            }
                        }
                    } else {
                        let (entries, choice) = self.table.resolve_name(name)?;
                        for entry in entries {
                            mapped.push(field(entry).to_owned());
                        }
                        if let Some(choice) = choice {
                            let notice = self.table.i_notice(choice);
                            if seen.insert(notice.clone()) {
                                notices.push(notice);
                            }
                        }
                    }
                }
                output.push(mapped);
            }
        }
        if output.is_empty() {
            return Err("Turkish lyrics contain no synthesizable phonemes".into());
        }
        Ok(Resolved { syllables: output, notices })
    }

    /// Resolve to the bank's own system names (the table `name` column).
    pub(super) fn resolve_symbols(&self, lyrics: &str) -> Result<Vec<Vec<String>>, String> {
        self.resolve_symbols_detailed(lyrics).map(|resolved| resolved.syllables)
    }

    pub(super) fn resolve_symbols_detailed(&self, lyrics: &str) -> Result<Resolved, String> {
        self.resolve_with(lyrics, |entry| entry.name.as_str(), self.rich_for())
    }

    fn resolve_symbols_detailed_mode(&self, lyrics: &str, rich: bool) -> Result<Resolved, String> {
        self.resolve_with(lyrics, |entry| entry.name.as_str(), rich)
    }

    /// Resolve to the bank table's token column.
    pub(super) fn resolve_tokens(&self, lyrics: &str) -> Result<Vec<Vec<String>>, String> {
        self.resolve_with(lyrics, |entry| entry.token.as_str(), self.rich_for())
            .map(|resolved| resolved.syllables)
    }

    fn resolve_tokens_mode(&self, lyrics: &str, rich: bool) -> Result<Vec<Vec<String>>, String> {
        self.resolve_with(lyrics, |entry| entry.token.as_str(), rich)
            .map(|resolved| resolved.syllables)
    }

    /// Rewrite manually written system phonemes to symbols that exist in the
    /// bank table. Returns the rewritten text and any fallback notices.
    pub(super) fn map_manual(&self, phones: &str) -> (String, Vec<String>) {
        let mut output = Vec::new();
        let mut notices = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let rich = self.rich_for();
        for token in phones.split_whitespace() {
            let mapped = if rich { self.table.map_manual_rich(token) } else { self.table.map_manual(token) };
            match mapped {
                Ok((names, notice)) => {
                    output.extend(names);
                    if let Some(notice) = notice && seen.insert(notice.clone()) {
                        notices.push(notice);
                    }
                }
                Err(_) => output.push(token.to_owned()),
            }
        }
        (output.join(" "), notices)
    }

    fn map_manual_mode(&self, phones: &str, rich: bool) -> (String, Vec<String>) {
        let mut output = Vec::new();
        let mut notices = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for token in phones.split_whitespace() {
            let mapped = if rich { self.table.map_manual_rich(token) } else { self.table.map_manual(token) };
            match mapped {
                Ok((names, notice)) => {
                    output.extend(names);
                    if let Some(notice) = notice && seen.insert(notice.clone()) {
                        notices.push(notice);
                    }
                }
                Err(_) => output.push(token.to_owned()),
            }
        }
        (output.join(" "), notices)
    }
}

pub(super) struct Resolved {
    pub syllables: Vec<Vec<String>>,
    pub notices: Vec<String>,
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
        ("üç", "Yuch", "y. u. C.", "j u ts\\h"),
        ("kalp", "kalp", "k. a. l. p.", "kh a l ph"),
        ("kalem", "kalem", "k. a. l. e. m.", "kh a l e m"),
        ("annem", "annem", "a. n. n. e. m.", "a n n e m"),
        ("güzel", "gYuzel", "g. y. u. z. e. l.", "k j u ts e l"),
        ("göz", "goez", "g. O. z.", "k 9 ts"),
        ("süt", "sYut", "s. y. u. t.", "s j u th"),
        ("nasılsın", "naseulseun", "n. a. s. I. l. s. I. n.", "n a s e u l s e u n"),
        ("şanslıyım", "shansleuyeum", "S. a. n. s. l. I. y. I. m.", "s\\ a n s l e u j e u m"),
        ("kalabalık", "kalabaleuk", "k. a. l. a. b. a. l. I. k.", "kh a l a p a l e u kh"),
        ("yalnız", "yalneuz", "y. a. l. n. I. z.", "j a l n e u ts"),
        ("karlı", "karleu", "k. a. r. l. I.", "kh a r l e u"),
        ("çay", "chay", "C. a. y.", "ts\\h a j"),
        ("çocuk", "chocuk", "C. o. c. u. k.", "ts\\h o ts` u kh"),
        ("dünya", "dYunya", "d. y. u. ny. a.", "t j u ROM_ny a"),
        ("makyaj", "makyaj", "m. a. ky. a. j.", "m a ROM_ky a ARP_zh"),
        ("ağaç", "aach", "a. a. C.", "a a ts\\h"),
        ("ışık", "eusheuk", "I. S. I. k.", "e u s\\ e u kh"),
        ("şarkı", "sharkeu", "S. a. r. k. I.", "s\\ a r kh e u"),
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
                    let (entries, _) = table.resolve_name(name).unwrap();
                    for entry in entries {
                        output.push(entry.token.clone());
                    }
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
                // ı expands to the bank's own fallback: e then u here.
                let expected = if name == "I." { "e" } else { expected };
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
            let mut expected = Vec::new();
            for name in phonemes(&key(word)) {
                if name == "I." {
                    expected.push(map("e.").1);
                    expected.push(map("u.").1);
                } else {
                    expected.push(map(name).1);
                }
            }
            let expected_tokens = expected.join(" ");
            assert_eq!(
                flat_syllables(turkish.resolve_tokens_mode(word, false).unwrap()),
                expected_tokens,
                "tokens old {word}"
            );
            assert!(
                turkish.resolve_symbols_detailed_mode(word, false).is_ok(),
                "symbols old {word}"
            );
        }
        for &(word, expected_symbols, expected_tokens) in &[
            ("can", "j a n", "ts\\ a n"),
            ("dayanıca", "d a y a n e u j a", "t a j a n e u ts\\ a"),
            ("selam", "s e r a m", "s e l a m"),
            ("küçük", "k y u ch y u k", "kh j u ts\\h j u kh"),
            ("çocuk", "ch o j u k", "ts\\h o ts\\ u kh"),
            ("kırmızı", "k e u r m e u z e u", "kh e u l m e u ts e u"),
            ("ışık", "e u sh e u k", "e u s\\ e u kh"),
            ("şarkı", "sh a r k e u", "s\\ a l kh e u"),
            ("çiçek", "ch i ch e k", "ts\\h i ts\\h e kh"),
            ("göz", "g o z", "k o ts"),
            ("süt", "s y u t", "s j u th"),
            ("üç", "y u ch", "j u ts\\h"),
            ("güzel", "g y u z e r", "k j u ts e l"),
            ("ağaç", "a a ch", "a a ts\\h"),
        ] {
            assert_eq!(
                flat_syllables(turkish.resolve_symbols_detailed_mode(word, false).unwrap().syllables),
                expected_symbols,
                "symbols old {word}"
            );
            assert_eq!(
                flat_syllables(turkish.resolve_tokens_mode(word, false).unwrap()),
                expected_tokens,
                "tokens old {word}"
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
            let expected: usize = phonemes(&key(word))
                .into_iter()
                .map(|name| usize::from(name == "I.") + 1)
                .sum();
            assert_eq!(symbols.iter().flatten().count(), expected, "{word}");
            assert_eq!(tokens.iter().flatten().count(), expected, "{word}");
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
        rich: bool,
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
            assert!(row.turkish, "turkish flag {word}");
            if word.contains('ı') {
                assert!(
                    row.notices.iter().any(|notice| notice.contains("TR:") && notice.contains("EN:")),
                    "notices {word}: {:?}",
                    row.notices
                );
            }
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
            let mut expected = Vec::new();
            let names = if rich { phonemes(&key_rich(word)) } else { phonemes(&key(word)) };
            for name in names {
                if name == "I." {
                    if rich {
                        expected.push(map("I."));
                    } else {
                        expected.push(map("e."));
                        expected.push(map("u."));
                    }
                } else {
                    expected.push(map(name));
                }
            }
            let expected_tokens = expected.join(" ");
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
            true,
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
            false,
        );
    }

    #[test]
    fn japanese_short_words_keep_vowels_early_and_use_yu_for_u_umlaut() {
        use crate::synthesis::score::turkish::balance;
        use crate::synthesis::score::FRAME_SECONDS;
        use crate::synthesis::stages::duration::{
            DurationPrediction, DurationResult, PhoneDuration,
        };
        let dir = catalogue_dir("jp-timing", "japanese", JAPANESE_SYSTEM);
        let catalog = PhonemeCatalog::load(&dir).unwrap();
        let turkish = Turkish::load(&dir, Language::Japanese, &catalog);
        for &(word, expected_symbols) in &[
            ("selam", "s e r a m"),
            ("küçük", "k y u ch y u k"),
            ("çocuk", "ch o j u k"),
        ] {
            let syllables = turkish.resolve_symbols_detailed_mode(word, false).unwrap().syllables;
            assert_eq!(flat_syllables(syllables), expected_symbols, "symbols old {word}");
            let tokens: Vec<String> = turkish
                .resolve_tokens_mode(word, false)
                .unwrap()
                .into_iter()
                .flatten()
                .collect();
            let symbols: Vec<&str> = expected_symbols.split_whitespace().collect();
            assert_eq!(tokens.len(), symbols.len(), "tokens {word}");
            let vowels: Vec<bool> = symbols
                .iter()
                .map(|symbol| {
                    let class = JAPANESE_SYSTEM
                        .iter()
                        .find(|&&(name, _, _)| name == *symbol)
                        .unwrap_or_else(|| panic!("missing Japanese symbol {symbol}"))
                        .2;
                    matches!(class, "vowel" | "diphthong")
                })
                .collect();
            let frames: Vec<usize> = vowels
                .iter()
                .map(|&vowel| if vowel { 8 } else { 15 })
                .collect();
            let total: usize = frames.iter().sum();
            let durations = frames
                .iter()
                .enumerate()
                .map(|(phone_index, &frames)| PhoneDuration {
                    record_index: 0,
                    phone_index,
                    duration_seconds: frames as f64 * FRAME_SECONDS,
                    frames,
                })
                .collect();
            let mut result = DurationResult {
                durations,
                natural_frames: frames.clone(),
                prediction: DurationPrediction {
                    phones: Vec::new(),
                    scalars: Vec::new(),
                    impulse_values: Vec::new(),
                    impulse_positions: Vec::new(),
                },
            };
            let indices: Vec<usize> = (0..frames.len()).collect();
            assert!(balance(&mut result, &indices, &vowels), "changed {word}");
            let after: Vec<usize> = result.durations.iter().map(|phone| phone.frames).collect();
            assert_eq!(after.iter().sum::<usize>(), total, "total {word}");
            let consonants: usize = after
                .iter()
                .zip(&vowels)
                .filter(|(_, vowel)| !**vowel)
                .map(|(frames, _)| *frames)
                .sum();
            let onset: usize = after
                .iter()
                .zip(&vowels)
                .take_while(|(_, vowel)| !**vowel)
                .map(|(frames, _)| *frames)
                .sum();
            assert!(consonants * 2 < total, "consonants {word}: {consonants}/{total}");
            assert!(onset * 2 < total, "vowel onset {word}: {onset}/{total}");
            if word == "küçük" {
                assert!(symbols.windows(2).any(|pair| pair == ["y", "u"]), "yu {symbols:?}");
                assert_eq!(tokens[0], "kh");
                assert_eq!(tokens[1], "j");
                assert_eq!(tokens[2], "u");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dotless_i_uses_eu_or_glide_and_reports_a_bilingual_notice() {
        let dir = catalogue_dir("jp-i", "japanese", JAPANESE_SYSTEM);
        let catalog = PhonemeCatalog::load(&dir).unwrap();
        let turkish = Turkish::load(&dir, Language::Japanese, &catalog);
        let resolved = turkish.resolve_symbols_detailed_mode("kırmızı", false).unwrap();
        assert_eq!(
            flat_syllables(resolved.syllables.clone()),
            "k e u r m e u z e u"
        );
        assert!(
            resolved.notices.iter().any(|notice| {
                notice.contains("TR:")
                    && notice.contains("EN:")
                    && notice.contains("Japanese")
                    && notice.contains("e→u")
            }),
            "notices: {:?}",
            resolved.notices
        );
        let (mapped, notices) = turkish.map_manual_mode("k eu r m eu z i", false);
        assert_eq!(mapped, "k e u r m e u z i");
        assert!(
            notices.iter().any(|notice| {
                notice.contains("TR:")
                    && notice.contains("EN:")
                    && notice.contains("'eu'")
                    && notice.contains("'e u'")
            }),
            "manual notices: {notices:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);

        let plain = |rows: &[(&str, &str, &str)]| {
            let mut table = Table::from_entries(rows.iter().map(|&(name, token, class)| Entry {
                name: name.to_owned(),
                token: token.to_owned(),
                class: class.to_owned(),
            }));
            table.target = Some(Language::Japanese);
            Turkish { table, target: Language::Japanese }
        };
        let direct = plain(&[
            ("k", "k", "stop"), ("r", "r", "liquid"), ("m", "m", "nasal"),
            ("z", "z", "affricate"), ("i", "i", "vowel"), ("eu", "eu", "vowel"),
        ]);
        let resolved = direct.resolve_symbols_detailed_mode("kırmızı", false).unwrap();
        assert_eq!(flat_syllables(resolved.syllables), "k eu r m eu z eu");
        assert!(resolved.notices.is_empty());
        let (mapped, notices) = direct.map_manual_mode("k eu r m eu z i", false);
        assert_eq!(mapped, "k eu r m eu z i");
        assert!(notices.is_empty());
    }

    #[test]
    fn manual_turkish_phonemes_map_eu_without_a_red_error() {
        use crate::model::PhonemeFormat;
        use crate::synthesis::score::LyricFrontend;
        use crate::synthesis::voice::{PreparedTree, VoiceFamily};

        let dir = catalogue_dir("jp-manual", "japanese", JAPANESE_SYSTEM);
        let frontend = LyricFrontend::with_format(
            &dir,
            "japanese",
            &["japanese".to_owned()],
            PhonemeFormat::System,
        )
        .unwrap();
        let list: Vec<(&str, &str)> = JAPANESE_SYSTEM
            .iter()
            .map(|&(symbol, _, class)| (symbol, class))
            .chain(std::iter::once(("sil", "silence")))
            .collect();
        let tree = PreparedTree::test_phone_tree(&[("japanese-phones", &list)], &list);
        let mut note = test_note(1, 0, 480, "kırmızı");
        note.phonemes = "k eu r m eu z i".into();
        note.attributes.insert("languageOverride".into(), "turkish".into());
        let input = test_owner(vec![note]);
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
        let row = &rows[0];
        assert_eq!(row.kind, 0, "{:?}", row.error);
        assert_eq!(row.error, None);
        assert!(row.turkish);
        assert!(
            row.notices.iter().any(|notice| notice.contains("TR:")
                && notice.contains("EN:")
                && notice.contains("Japanese")
                && notice.contains("I (ı)")
                && notice.contains("nearest i")),
            "notices: {:?}",
            row.notices
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn turkish_continuation_notes_resolve_and_split_syllables() {
        use crate::model::PhonemeFormat;
        use crate::synthesis::score::LyricFrontend;
        use crate::synthesis::voice::{PreparedTree, VoiceFamily};

        let dir = catalogue_dir("jp-continuation", "japanese", JAPANESE_SYSTEM);
        let frontend = LyricFrontend::with_format(
            &dir,
            "japanese",
            &["japanese".to_owned()],
            PhonemeFormat::System,
        )
        .unwrap();
        let list: Vec<(&str, &str)> = JAPANESE_SYSTEM
            .iter()
            .map(|&(symbol, _, class)| (symbol, class))
            .chain(std::iter::once(("sil", "silence")))
            .collect();
        let tree = PreparedTree::test_phone_tree(&[("japanese-phones", &list)], &list);
        let resolve_notes = |notes: Vec<crate::synthesis::plan::NoteInput>| {
            let input = test_owner(notes);
            let refs: Vec<&crate::synthesis::plan::NoteInput> = input.notes.iter().collect();
            crate::synthesis::score::pronunciation::resolve_owner(
                &refs,
                Language::Japanese,
                &input,
                &frontend,
                &tree,
                VoiceFamily::Sv2,
            )
            .unwrap()
        };
        let turkish_note = |id: u64, onset: i64, duration: i64, lyrics: &str| {
            let mut note = test_note(id, onset, duration, lyrics);
            note.attributes.insert("languageOverride".into(), "turkish".into());
            note
        };
        let rows = resolve_notes(vec![
            turkish_note(1, 0, 480, "unutma"),
            test_note(2, 480, 240, "-"),
            test_note(3, 720, 240, "+"),
            turkish_note(4, 960, 960, "küçüğüm"),
            test_note(5, 1920, 240, "-"),
        ]);
        let reference = resolve_notes(vec![turkish_note(1, 0, 480, "unutma")]);
        let expected = reference[0].syllables.clone();
        assert!(expected.len() >= 2, "unutma must have at least two syllables");
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(row.error, None, "row {index}: {:?}", row.error);
            assert_ne!(row.kind, 1, "row {index} must not be invalid");
            assert_eq!(row.language, Language::Japanese, "row {index}");
        }
        assert_eq!(rows[1].kind, 2);
        assert_eq!(rows[4].kind, 2);
        assert_eq!(rows[0].syllables, expected[..1].to_vec());
        assert_eq!(rows[2].syllables, expected[1..].to_vec());
        assert_eq!(rows[3].kind, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dotless_i_falls_back_to_u_then_i_when_glide_is_unavailable() {
        let plain = |rows: &[(&str, &str, &str)]| {
            let mut table = Table::from_entries(rows.iter().map(|&(name, token, class)| Entry {
                name: name.to_owned(),
                token: token.to_owned(),
                class: class.to_owned(),
            }));
            table.target = Some(Language::Japanese);
            Turkish { table, target: Language::Japanese }
        };
        let consonants = [("k", "k", "stop"), ("r", "r", "liquid"), ("m", "m", "nasal"), ("z", "z", "affricate")];
        let mut rows = consonants.to_vec();
        rows.push(("u", "u", "vowel"));
        let turkish = plain(&rows);
        let resolved = turkish.resolve_symbols_detailed_mode("kırmızı", false).unwrap();
        assert_eq!(flat_syllables(resolved.syllables), "k u r m u z u");
        assert!(resolved.notices.iter().any(|notice| notice.contains("u is used for ı")));

        let mut rows = consonants.to_vec();
        rows.push(("i", "i", "vowel"));
        let turkish = plain(&rows);
        let resolved = turkish.resolve_symbols_detailed_mode("kırmızı", false).unwrap();
        assert_eq!(flat_syllables(resolved.syllables), "k i r m i z i");
        assert!(resolved.notices.iter().any(|notice| notice.contains("i is used for ı")));
    }

    #[test]
    fn fuller_japanese_mode_uses_direct_i_single_u_and_o_for_required_words() {
        let dir = catalogue_dir("jp-rich", "japanese", JAPANESE_SYSTEM);
        let catalog = PhonemeCatalog::load(&dir).unwrap();
        let turkish = Turkish::load(&dir, Language::Japanese, &catalog);
        for &(word, expected_symbols, expected_tokens) in &[
            ("kızım", "k i z i m", "kh i ts i m"),
            ("güllü", "g u r r u", "k u l l u"),
            ("söylüyorum", "s o y r u y o r u m", "s o j l u j o l u m"),
            ("ağaç", "a a ch", "a a ts\\h"),
            ("öğretmen", "o r e t m e n", "o l e th m e n"),
            ("şarkı", "sh a r k i", "s\\ a l kh i"),
            ("ben seni seviyorum", "b e n s e n i s e v i y o r u m", "p e n s e n i s e ARP_v i j o l u m"),
            ("merhaba", "m e r h a b a", "m e l x a p a"),
            ("çocuklar", "ch o j u k r a r", "ts\\h o ts\\ u kh l a l"),
        ] {
            let resolved = turkish.resolve_symbols_detailed_mode(word, true).unwrap();
            assert_eq!(flat_syllables(resolved.syllables.clone()), expected_symbols, "rich symbols {word}");
            assert!(!resolved.notices.iter().any(|notice| notice.contains("eu") || notice.contains("e→u")), "no eu notice {word}: {:?}", resolved.notices);
            let tokens = flat_syllables(turkish.resolve_tokens_mode(word, true).unwrap());
            assert_eq!(tokens, expected_tokens, "rich tokens {word}");
            for name in resolved.syllables.iter().flatten() {
                assert!(JAPANESE_SYSTEM.iter().any(|&(symbol, _, _)| symbol == name), "bank symbol {name} for {word}");
            }
            for token in turkish.resolve_tokens_mode(word, true).unwrap().into_iter().flatten() {
                let entry = JAPANESE_SYSTEM.iter().find(|&&(_, candidate, _)| candidate == token).unwrap_or_else(|| panic!("bank token {token} for {word}"));
                assert!(!entry.0.is_empty());
            }
            assert_eq!(resolved.notices.len(), usize::from(word.contains('ı')));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fuller_japanese_mode_prefers_bank_i_then_i_variants_then_nearest_i() {
        let plain = |rows: &[(&str, &str, &str)]| {
            let mut table = Table::from_entries(rows.iter().map(|&(name, token, class)| Entry {
                name: name.to_owned(),
                token: token.to_owned(),
                class: class.to_owned(),
            }));
            table.target = Some(Language::Japanese);
            Turkish { table, target: Language::Japanese }
        };
        let consonants = [("k", "kh", "stop"), ("r", "l", "liquid"), ("m", "m", "nasal"), ("z", "ts", "affricate")];
        let mut rows = consonants.to_vec();
        rows.extend([("I", "i\\", "vowel"), ("eu", "eu", "vowel"), ("e", "e", "vowel"), ("u", "u", "vowel"), ("i", "i", "vowel")]);
        let direct = plain(&rows);
        let resolved = direct.resolve_symbols_detailed_mode("kırmızı", true).unwrap();
        assert_eq!(flat_syllables(resolved.syllables), "k I r m I z I");
        assert!(resolved.notices.is_empty());

        let mut without_i = rows.iter().copied().filter(|&(name, _, _)| name != "I").collect::<Vec<_>>();
        without_i.push(("I.", "i\\", "vowel"));
        let variant = plain(&without_i);
        let resolved = variant.resolve_symbols_detailed_mode("kırmızı", true).unwrap();
        assert_eq!(flat_syllables(resolved.syllables), "k I. r m I. z I.");
        assert!(resolved.notices.is_empty());

        without_i.retain(|&(name, _, _)| name != "I." && name != "i\\" && name != "i");
        without_i.push(("i", "i", "vowel"));
        let nearest = plain(&without_i);
        let resolved = nearest.resolve_symbols_detailed_mode("kırmızı", true).unwrap();
        assert_eq!(flat_syllables(resolved.syllables), "k i r m i z i");
        assert_eq!(resolved.notices.len(), 1);
        assert!(resolved.notices[0].contains("TR:") && resolved.notices[0].contains("EN:"));
        assert!(resolved.notices[0].contains("I (ı)") && resolved.notices[0].contains("nearest i"));
        assert!(!resolved.notices[0].contains("eu") && !resolved.notices[0].contains("e→u"));

        let (mapped, notices) = nearest.map_manual_mode("k eu r I z I.", true);
        assert_eq!(mapped, "k i r i z i");
        assert_eq!(notices.len(), 1);
        assert!(notices[0].contains("nearest i"));
    }

    #[test]
    fn richer_mode_is_off_for_english_banks_and_settings_default_is_on() {
        let dir = catalogue_dir("en-protected", "english", ENGLISH_ARPABET);
        let catalog = PhonemeCatalog::load(&dir).unwrap();
        let turkish = Turkish::load(&dir, Language::English, &catalog);
        assert!(!turkish.rich_for());
        let old = turkish.resolve_symbols_detailed_mode("güllü", false).unwrap();
        let through_setting = turkish.resolve_symbols_detailed("güllü").unwrap();
        assert_eq!(flat_syllables(old.syllables), flat_syllables(through_setting.syllables));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(crate::ui::settings::Preferences::default().rich_turkish_japanese);
    }
}
