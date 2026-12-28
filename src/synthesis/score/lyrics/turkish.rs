//! Turkish lyric frontend.
//!
//! Turkish text is split into syllables with Turkish rules, looked up in the
//! syllable dictionary (`TurkceTamlar.json`), and the universal phoneme
//! tokens are mapped onto the voice's target language. The target language is
//! selected per note with the same heuristic as `Turkce_Yap_3.0.js`.

use crate::model::Language;
use std::{collections::HashMap, sync::OnceLock};

const DICTIONARY: &str = include_str!("../../../../assets/turkish/TurkceTamlar.json");
const JAPANESE_TABLE: &str = include_str!("../../../../assets/turkish/jp.json");
const ENGLISH_TABLE: &str = include_str!("../../../../assets/turkish/en.json");
const SPANISH_TABLE: &str = include_str!("../../../../assets/turkish/es.json");

struct Dictionary {
    entries: HashMap<String, Vec<String>>,
}

static DICTIONARY_INSTANCE: OnceLock<Dictionary> = OnceLock::new();

fn dictionary() -> &'static Dictionary {
    DICTIONARY_INSTANCE.get_or_init(|| {
        let value: serde_json::Value =
            serde_json::from_str(DICTIONARY).expect("embedded Turkish dictionary is valid JSON");
        let mut entries = HashMap::new();
        if let Some(rows) = value.get("data").and_then(serde_json::Value::as_array) {
            for row in rows {
                let Some(key) = row.get("w").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                let Some(phones) = row.get("p").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                entries.insert(
                    key.to_owned(),
                    phones.split_whitespace().map(str::to_owned).collect(),
                );
            }
        }
        Dictionary { entries }
    })
}

struct Table {
    /// Dotted universal token name -> universal token value.
    unified: HashMap<String, String>,
    /// Universal token value -> first language-native symbol.
    base_by_token: HashMap<String, String>,
    /// Language-native symbols by name.
    base: HashMap<String, String>,
}

fn parse_table(source: &str) -> Table {
    let value: serde_json::Value =
        serde_json::from_str(source).expect("embedded Turkish phoneme table is valid JSON");
    let mut table = Table {
        unified: HashMap::new(),
        base_by_token: HashMap::new(),
        base: HashMap::new(),
    };
    if let Some(rows) = value.get("phonemes").and_then(serde_json::Value::as_array) {
        for row in rows {
            let Some(name) = row.get("name").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let Some(token) = row.get("token").and_then(serde_json::Value::as_str) else {
                continue;
            };
            if name.ends_with('.') {
                table.unified.insert(name.to_owned(), token.to_owned());
            } else {
                table.base.insert(name.to_owned(), token.to_owned());
                table
                    .base_by_token
                    .entry(token.to_owned())
                    .or_insert_with(|| name.to_owned());
            }
        }
    }
    table
}

static JAPANESE: OnceLock<Table> = OnceLock::new();
static ENGLISH: OnceLock<Table> = OnceLock::new();
static SPANISH: OnceLock<Table> = OnceLock::new();

fn table(language: Language) -> Option<&'static Table> {
    match language {
        Language::Japanese => Some(JAPANESE.get_or_init(|| parse_table(JAPANESE_TABLE))),
        Language::English => Some(ENGLISH.get_or_init(|| parse_table(ENGLISH_TABLE))),
        Language::Spanish => Some(SPANISH.get_or_init(|| parse_table(SPANISH_TABLE))),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Unit {
    key: &'static str,
    vowel: bool,
    letter: char,
}

fn lower(c: char) -> char {
    match c {
        'İ' => 'i',
        'I' => 'ı',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

fn unit(c: char) -> Option<Unit> {
    let c = lower(c);
    let (key, vowel) = match c {
        'a' => ("a", true),
        'e' => ("e", true),
        'ı' => ("eu", true),
        'i' => ("i", true),
        'o' => ("o", true),
        'ö' => ("oe", true),
        'u' => ("u", true),
        'ü' => ("ue", true),
        'b' => ("b", false),
        'c' => ("c", false),
        'ç' => ("ch", false),
        'd' => ("d", false),
        'f' => ("f", false),
        'g' => ("g", false),
        'ğ' => ("g", false),
        'h' => ("h", false),
        'j' => ("j", false),
        'k' => ("k", false),
        'l' => ("l", false),
        'm' => ("m", false),
        'n' => ("n", false),
        'p' => ("p", false),
        'r' => ("r", false),
        's' => ("s", false),
        'ş' => ("sh", false),
        't' => ("t", false),
        'v' => ("v", false),
        'y' => ("y", false),
        'z' => ("z", false),
        _ => return None,
    };
    Some(Unit { key, vowel, letter: c })
}

/// ASCII spelling used by the SynthV dictionary keys and by the JS script.
fn ascii_key(units: &[Unit]) -> String {
    let mut key = String::new();
    for unit in units {
        key.push_str(unit.key);
    }
    key
}

/// Syllable spans (unit indexes, end-exclusive) for one word.
fn syllable_spans(units: &[Unit]) -> Vec<(usize, usize)> {
    let vowels: Vec<usize> = units
        .iter()
        .enumerate()
        .filter_map(|(index, unit)| unit.vowel.then_some(index))
        .collect();
    if vowels.is_empty() {
        return if units.is_empty() {
            Vec::new()
        } else {
            vec![(0, units.len())]
        };
    }
    let mut spans = Vec::with_capacity(vowels.len());
    let mut onset_start = 0;
    for (index, &vowel) in vowels.iter().enumerate() {
        let (coda_end, next_onset_start) = match vowels.get(index + 1) {
            Some(&next) => {
                let cluster = next - vowel - 1;
                let coda_len = cluster.saturating_sub(1);
                let coda_end = vowel + 1 + coda_len;
                (coda_end, coda_end)
            }
            None => (units.len(), units.len()),
        };
        spans.push((onset_start, coda_end));
        onset_start = next_onset_start;
    }
    spans
}

fn lookup_syllable(span_units: &[Unit], entries: &HashMap<String, Vec<String>>) -> Vec<String> {
    let key = ascii_key(span_units);
    if let Some(phones) = entries.get(&key) {
        return phones.clone();
    }
    // Longest dictionary match inside the syllable, then single letters.
    let mut result = Vec::new();
    let mut cursor = 0;
    while cursor < span_units.len() {
        let mut matched = None;
        for end in (cursor + 1..=span_units.len()).rev() {
            let candidate = ascii_key(&span_units[cursor..end]);
            if let Some(phones) = entries.get(&candidate) {
                matched = Some((end, phones.clone()));
                break;
            }
        }
        if let Some((end, phones)) = matched {
            result.extend(phones);
            cursor = end;
        } else {
            // Every Turkish letter has a one-letter entry; keep the loop
            // total even if a future dictionary drops one.
            if let Some(phones) = entries.get(span_units[cursor].key) {
                result.extend(phones.clone());
            }
            cursor += 1;
        }
    }
    result
}

/// Convert Turkish lyrics to universal dotted phoneme syllables.
pub fn resolve(lyrics: &str) -> Result<Vec<Vec<String>>, String> {
    resolve_with_context(lyrics, None, None)
}

fn split_words(lyrics: &str) -> Vec<Vec<Unit>> {
    let mut words = Vec::new();
    let mut word = Vec::new();
    for c in lyrics.chars() {
        if let Some(letter) = unit(c) {
            word.push(letter);
        } else if !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

fn last_word(lyrics: &str) -> Option<Vec<Unit>> {
    split_words(lyrics).pop()
}

fn first_word(lyrics: &str) -> Option<Vec<Unit>> {
    split_words(lyrics).into_iter().next()
}

/// Convert Turkish lyrics to universal dotted phoneme syllables, using the
/// neighbouring words for ulama and the d/t alternation of "de/da".
pub fn resolve_with_context(
    lyrics: &str,
    previous: Option<&str>,
    next: Option<&str>,
) -> Result<Vec<Vec<String>>, String> {
    let entries = &dictionary().entries;
    let words = split_words(lyrics);
    let previous_word = previous.and_then(last_word);
    let next_word = next.and_then(first_word);
    let mut result = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let prev = if index > 0 { Some(words[index - 1].as_slice()) } else { previous_word.as_deref() };
        let next = if index + 1 < words.len() { Some(words[index + 1].as_slice()) } else { next_word.as_deref() };
        resolve_word_into(word, entries, prev, next, &mut result);
    }
    if result.is_empty() || result.iter().any(Vec::is_empty) {
        return Err("Turkish lyrics contain no synthesizable phonemes".into());
    }
    Ok(result)
}

/// Pronunciation overrides for common Turkish words. The list only names the
/// e positions that differ from the default `e + r -> æ` rule.
const OPEN_E_WORDS: &[(&str, &[usize])] = &[
    ("ben", &[1]),
    ("sen", &[1]),
    ("kel", &[1]),
    ("bel", &[1]),
    ("del", &[1]),
    ("her", &[1]),
    ("yer", &[1]),
    ("der", &[1]),
];
const PLAIN_E_WORDS: &[(&str, &[usize])] = &[
    ("el", &[0]),
    ("en", &[0]),
    ("kendi", &[1]),
    ("şemşiye", &[1]),
    ("kalem", &[3]),
    ("annem", &[3]),
];

fn e_is_open(word: &str, index: usize, letters: &[char]) -> bool {
    if let Some((_, positions)) = PLAIN_E_WORDS.iter().find(|(candidate, _)| *candidate == word)
        && positions.contains(&index)
    {
        return false;
    }
    if let Some((_, positions)) = OPEN_E_WORDS.iter().find(|(candidate, _)| *candidate == word)
        && positions.contains(&index)
    {
        return true;
    }
    letters.get(index + 1) == Some(&'r')
}

fn base_token(letter: char) -> Option<&'static str> {
    Some(match letter {
        'a' => "a.",
        'e' => "e.",
        'ı' => "I.",
        'i' => "i.",
        'o' => "o.",
        'ö' => "O.",
        'u' => "u.",
        'ü' => "U.",
        'b' => "b.",
        'c' => "c.",
        'ç' => "C.",
        'd' => "d.",
        'f' => "f.",
        'g' | 'ğ' => "g.",
        'h' => "h.",
        'j' => "j.",
        'k' => "k.",
        'l' => "l.",
        'm' => "m.",
        'n' => "n.",
        'p' => "p.",
        'r' => "r.",
        's' => "s.",
        'ş' => "S.",
        't' => "t.",
        'v' => "v.",
        'y' => "y.",
        'z' => "z.",
        _ => return None,
    })
}

fn voiceless(letter: char) -> bool {
    matches!(letter, 'p' | 't' | 'ç' | 'k' | 'f' | 's' | 'ş' | 'h')
}

fn velar_ng(letter: char) -> bool {
    matches!(letter, 'k' | 'g' | 'c' | 'ç' | 'ğ')
}

#[derive(Clone)]
struct Slot {
    ch: char,
    vowel: bool,
    token: String,
    syllable: usize,
    after: Vec<String>,
}

fn resolve_word_into(
    word: &[Unit],
    entries: &HashMap<String, Vec<String>>,
    previous: Option<&[Unit]>,
    next: Option<&[Unit]>,
    result: &mut Vec<Vec<String>>,
) {
    let spans = syllable_spans(word);
    let letters: Vec<char> = word.iter().map(|unit| unit.letter).collect();
    let text: String = letters.iter().collect();
    let mut slots: Vec<Slot> = Vec::with_capacity(word.len());
    for (syllable, (start, end)) in spans.iter().copied().enumerate() {
        let span = &word[start..end];
        let base = lookup_syllable(span, entries);
        let aligned = base.len() == span.len();
        for (offset, letter) in span.iter().enumerate() {
            let token = if aligned {
                base[offset].clone()
            } else {
                base_token(letter.letter).unwrap_or("sil.").to_owned()
            };
            slots.push(Slot {
                ch: letter.letter,
                vowel: letter.vowel,
                token,
                syllable,
                after: Vec::new(),
            });
        }
    }

    // e vs æ: common first-syllable exceptions and the default e + r rule.
    for index in 0..slots.len() {
        if slots[index].ch == 'e' && e_is_open(&text, index, &letters) {
            slots[index].token = "E.".into();
        }
    }

    let next_starts_vowel = next.and_then(|word| word.first()).is_some_and(|unit| unit.vowel);

    // n before k, g (and c/ç, as in önce) is a velar nasal.
    for index in 0..slots.len() {
        if slots[index].ch == 'n' && letters.get(index + 1).is_some_and(|&c| velar_ng(c)) {
            slots[index].token = "ng.".into();
        }
    }

    // k next to g (kg / gk cluster) is a glottal stop.
    for index in 0..slots.len() {
        if slots[index].ch != 'k' {
            continue;
        }
        let before_g = index > 0 && matches!(letters[index - 1], 'g' | 'ğ');
        let after_g = letters.get(index + 1).is_some_and(|&c| matches!(c, 'g' | 'ğ'));
        if before_g || after_g {
            slots[index].token = "cl.".into();
        }
    }

    // Final p/t/ç voices before a vowel-initial next word (ulama).
    if next_starts_vowel
        && let Some(last) = slots.last_mut()
    {
        match last.ch {
            'p' => last.token = "b.".into(),
            't' => last.token = "d.".into(),
            'ç' => last.token = "c.".into(),
            _ => {}
        }
    }

    // "de/da" becomes "te/ta" after a voiceless consonant.
    if matches!(text.as_str(), "de" | "da")
        && previous.and_then(|word| word.last()).is_some_and(|unit| voiceless(unit.letter))
        && let Some(first) = slots.first_mut()
        && first.ch == 'd'
    {
        first.token = "t.".into();
    }

    // Yumuşak ğ is never a plosive. Between different vowels it is a y
    // glide; between equal vowels the vowels connect; after a vowel before a
    // consonant or at word end it lengthens that vowel.
    for index in 0..slots.len() {
        if slots[index].ch != 'ğ' {
            continue;
        }
        let prev = index.checked_sub(1);
        let next_index = index + 1;
        let prev_vowel = prev.is_some_and(|p| slots[p].vowel);
        let next_vowel = next_index < slots.len() && slots[next_index].vowel;
        if prev_vowel && next_vowel {
            let p = prev.expect("checked previous vowel");
            if slots[p].ch == slots[next_index].ch {
                slots[index].token.clear();
            } else {
                slots[index].token = "y.".into();
            }
        } else if prev_vowel {
            let p = prev.expect("checked previous vowel");
            let doubled = slots[p].token.clone();
            slots[p].after.push(doubled);
            slots[index].token.clear();
        } else {
            slots[index].token.clear();
        }
    }

    let mut syllables = vec![Vec::new(); spans.len()];
    for slot in slots {
        let bucket = &mut syllables[slot.syllable];
        if !slot.token.is_empty() {
            bucket.push(slot.token);
        }
        bucket.extend(slot.after);
    }
    for phones in syllables {
        if !phones.is_empty() {
            result.push(phones);
        }
    }
}

/// Adapts already-mapped Japanese phones to Japanese phonotactics.
///
/// Japanese banks sing mostly open syllables and a nasal coda. A short
/// epenthetic vowel is inserted after an internal coda consonant, but a
/// word-final consonant stays a consonant so no extra syllable is sung.
/// Turkish l and r both map to `r` and are never dropped; a coda `r` gets a
/// `u` vowel when it is not at the end of the word (kalp -> ka-ru-p,
/// nasılsın -> na-sı-ru-sı-N). A stacked coda after `N` stays consonant-only
/// (şanslıyım -> sha-N-s-ri-yi-N). The result is deterministic and only
/// contains phones for which `supported` returns true.
pub fn realize_japanese<F: Fn(&str) -> bool>(syllables: Vec<Vec<String>>, supported: F) -> Vec<Vec<String>> {
    let total = syllables.len();
    let is_vowel = |token: &str| matches!(token, "a" | "e" | "i" | "o" | "u");
    let epenthetic = |consonant: &str, previous: Option<&str>| -> Vec<&'static str> {
        let defaults: &'static [&'static str] = match consonant {
            "r" | "l" => &["u", "i", "o", "a", "e"],
            "ch" | "j" | "sh" | "ts" => &["i", "u", "o", "a", "e"],
            "t" | "d" => &["o", "u", "i", "a", "e"],
            _ => &["u", "i", "o", "a", "e"],
        };
        let previous = if matches!(consonant, "r" | "l") {
            None
        } else {
            previous.and_then(|vowel| match vowel {
                "a" => Some("a"), "e" => Some("e"), "i" => Some("i"), "o" => Some("o"), "u" => Some("u"),
                _ => None,
            })
        };
        previous.into_iter().chain(defaults.iter().copied()).collect()
    };
    syllables.into_iter().enumerate().map(|(syllable_index, syllable)| {
        let original = syllable.clone();
        let mut output: Vec<String> = Vec::with_capacity(syllable.len());
        let mut last_vowel: Option<&str> = None;
        for (index, token) in syllable.iter().enumerate() {
            if token == "y" && output.last().is_some_and(|last| last.as_str() == "y") {
                continue;
            }
            if is_vowel(token) {
                last_vowel = Some(token.as_str());
                output.push(token.clone());
                continue;
            }
            if token == "N" || token == "cl" {
                output.push(token.clone());
                continue;
            }
            let next = syllable.get(index + 1);
            let next_is_vowel = next.is_some_and(|next| is_vowel(next));
            let next_is_y_vowel = next.is_some_and(|next| next.as_str() == "y")
                && syllable.get(index + 2).is_some_and(|after| is_vowel(after));
            if next_is_vowel || next_is_y_vowel {
                output.push(token.clone());
                continue;
            }
            if matches!(token.as_str(), "n" | "m") {
                output.push(if supported("N") { "N".to_owned() } else { token.clone() });
                continue;
            }
            output.push(token.clone());
            // Do not open a new syllable after a word-final consonant.
            if syllable_index + 1 == total && index + 1 == syllable.len() {
                continue;
            }
            // A coda consonant stacked after the nasal N stays consonant-only.
            if output.len() >= 2 && output[output.len() - 2] == "N" {
                continue;
            }
            if let Some(vowel) = epenthetic(token, last_vowel).into_iter().find(|vowel| supported(vowel)) {
                output.push(vowel.to_owned());
            }
        }
        if output.is_empty() { output = original; }
        output
    }).collect()
}

/// Ordered target symbols to try for a universal Turkish token.
///
/// The first candidate is the preferred pronunciation for the target bank
/// family. Later candidates are deliberately ordered fallbacks so a bank with
/// a smaller phoneme table still receives a valid nearby phone. The caller
/// checks each candidate against the actual bank inventory.
pub fn target_candidates(token: &str, target: Language) -> Vec<String> {
    let mut result = Vec::new();
    let mut push = |value: &str| {
        if !value.is_empty() && !result.iter().any(|existing: &String| existing == value) {
            result.push(value.to_owned());
        }
    };

    let explicit: &[&str] = match (target, token) {
        (Language::English, "a.") => &["aa", "ah", "a"],
        (Language::English, "e.") => &["eh", "e", "ax"],
        (Language::English, "E.") => &["ae", "eh", "aa"],
        // Turkish dotless i is a central vowel, not the lax front vowel "ih".
        (Language::English, "I.") => &["ax", "uh", "ah"],
        (Language::English, "i.") => &["iy", "ih"],
        (Language::English, "o.") => &["ow", "ao", "o"],
        (Language::English, "O.") => &["er", "ow", "ao"],
        (Language::English, "u.") => &["uw", "uh", "u"],
        (Language::English, "U.") => &["uw", "uh", "iy"],
        (Language::English, "b.") => &["b"],
        (Language::English, "c.") => &["jh", "ch", "zh"],
        (Language::English, "C.") => &["ch", "jh", "sh"],
        (Language::English, "d.") => &["d"],
        (Language::English, "f.") => &["f"],
        (Language::English, "g.") => &["g"],
        (Language::English, "h.") => &["hh", "h", "x"],
        (Language::English, "j.") => &["zh", "sh", "jh"],
        (Language::English, "k.") => &["k"],
        (Language::English, "l.") => &["l", "ll"],
        (Language::English, "m.") => &["m"],
        (Language::English, "n.") => &["n"],
        (Language::English, "p.") => &["p"],
        (Language::English, "r.") => &["r"],
        (Language::English, "s.") => &["s"],
        (Language::English, "S.") => &["sh", "s"],
        (Language::English, "t.") => &["t"],
        (Language::English, "v.") => &["v", "w"],
        (Language::English, "w.") => &["w", "v"],
        (Language::English, "y.") => &["y"],
        (Language::English, "z.") => &["z", "s"],
        (Language::English, "ng.") => &["ng", "n"],
        (Language::English, "cl.") => &["cl"],
        (Language::Japanese, "a.") => &["a"],
        (Language::Japanese, "e.") => &["e"],
        // Japanese has no æ; use the closest front vowel.
        (Language::Japanese, "E.") => &["e", "a"],
        (Language::Japanese, "I.") => &["i", "u"],
        (Language::Japanese, "i.") => &["i"],
        (Language::Japanese, "o.") => &["o"],
        (Language::Japanese, "O.") => &["o"],
        (Language::Japanese, "u.") => &["u"],
        // Turkish ü is a rounded front vowel. Japanese can approximate it
        // with the palatalized "y u" sequence ("yu"), then fall back to a
        // front "y i" or "i"; plain "u" is only the last resort.
        (Language::Japanese, "U.") => &["y u", "yu", "y i", "i", "u"],
        (Language::Japanese, "b.") => &["b", "p"],
        (Language::Japanese, "c.") => &["j", "z", "sh"],
        (Language::Japanese, "C.") => &["ch", "ts", "s"],
        (Language::Japanese, "d.") => &["d"],
        (Language::Japanese, "f.") => &["f", "h"],
        (Language::Japanese, "g.") => &["g", "k"],
        (Language::Japanese, "h.") => &["h", "x"],
        (Language::Japanese, "j.") => &["j", "z"],
        (Language::Japanese, "k.") => &["k"],
        (Language::Japanese, "l.") => &["r"],
        (Language::Japanese, "m.") => &["m"],
        (Language::Japanese, "n.") => &["n"],
        (Language::Japanese, "p.") => &["p"],
        (Language::Japanese, "r.") => &["r"],
        (Language::Japanese, "s.") => &["s"],
        (Language::Japanese, "S.") => &["sh", "s"],
        (Language::Japanese, "t.") => &["t"],
        (Language::Japanese, "v.") => &["v", "b"],
        (Language::Japanese, "w.") => &["w", "b"],
        (Language::Japanese, "y.") => &["y"],
        (Language::Japanese, "z.") => &["z", "ts"],
        (Language::Japanese, "ng.") => &["N", "n"],
        (Language::Japanese, "cl.") => &["cl"],
        (Language::Spanish, "a.") => &["a"],
        (Language::Spanish, "e.") => &["e"],
        (Language::Spanish, "E.") => &["e", "a"],
        (Language::Spanish, "I.") => &["i", "u"],
        (Language::Spanish, "i.") => &["i"],
        (Language::Spanish, "o.") => &["o"],
        (Language::Spanish, "O.") => &["o"],
        (Language::Spanish, "u.") => &["u"],
        (Language::Spanish, "U.") => &["u"],
        (Language::Spanish, "b.") => &["b"],
        (Language::Spanish, "c.") => &["ch", "y", "ll"],
        (Language::Spanish, "C.") => &["ch"],
        (Language::Spanish, "d.") => &["d"],
        (Language::Spanish, "f.") => &["f"],
        (Language::Spanish, "g.") => &["g"],
        (Language::Spanish, "h.") => &["x", "h", "j"],
        (Language::Spanish, "j.") => &["x", "y", "ll"],
        (Language::Spanish, "k.") => &["k"],
        (Language::Spanish, "l.") => &["l"],
        (Language::Spanish, "m.") => &["m"],
        (Language::Spanish, "n.") => &["n"],
        (Language::Spanish, "p.") => &["p"],
        (Language::Spanish, "r.") => &["r"],
        (Language::Spanish, "s.") => &["s"],
        (Language::Spanish, "S.") => &["s", "sh"],
        (Language::Spanish, "t.") => &["t"],
        (Language::Spanish, "v.") => &["b", "v"],
        (Language::Spanish, "w.") => &["w", "b"],
        (Language::Spanish, "y.") => &["y"],
        (Language::Spanish, "z.") => &["s", "z"],
        (Language::Spanish, "ng.") => &["n", "ng"],
        (Language::Spanish, "cl.") => &["cl"],
        _ => &[],
    };
    for candidate in explicit {
        push(candidate);
    }
    if !explicit.is_empty() {
        return result;
    }

    let stripped = token.strip_suffix('.').unwrap_or(token);
    // For less common dotted dictionary tokens (palatalized \"by.\", \"dy.\"…)
    // try the plain letter first, then the original tables.
    if let Some(base) = stripped.strip_suffix('y').filter(|base| !base.is_empty()) {
        push(&format!("{base}."));
        push(base);
    }
    let universal = table(Language::Japanese)
        .and_then(|table| table.unified.get(token))
        .cloned()
        .unwrap_or_else(|| stripped.to_owned());
    match target {
        Language::Mandarin => {
            let alias = match token {
                "r." => Some("z`"),
                "O." => Some("o"),
                "E." => Some("e"),
                _ => None,
            };
            if let Some(value) = alias {
                push(value);
            }
            push(&universal);
            push(stripped);
            push(token);
        }
        Language::Cantonese => {
            let alias = match token {
                "I." => Some("I"),
                "c." => Some("ts"),
                "C." => Some("ch"),
                "S." => Some("sh"),
                _ => None,
            };
            if let Some(value) = alias {
                push(value);
            }
            push(&universal);
            push(stripped);
            push(token);
        }
        _ => {
            if let Some(table) = table(target) {
                if let Some(unified) = table.unified.get(token)
                    && let Some(base) = table.base_by_token.get(unified)
                {
                    push(base);
                }
                if table.base.contains_key(stripped) {
                    push(stripped);
                } else if let Some(name) = table
                    .base
                    .keys()
                    .find(|name| name.eq_ignore_ascii_case(stripped))
                {
                    push(name);
                }
            }
            push(token);
            push(stripped);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phones(lyrics: &str) -> Vec<Vec<String>> {
        resolve(lyrics).unwrap()
    }

    fn flattened(lyrics: &str) -> String {
        phones(lyrics)
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn mapped_syllables(lyrics: &str, target: Language) -> Vec<Vec<String>> {
        let mut syllables: Vec<Vec<String>> = Vec::new();
        for syllable in phones(lyrics) {
            let mut output: Vec<String> = Vec::new();
            for token in syllable {
                let candidate = target_candidates(&token, target).remove(0);
                for part in candidate.split_whitespace() {
                    if target == Language::Japanese
                        && part == "y"
                        && output.last().is_some_and(|last| last.as_str() == "y")
                    {
                        continue;
                    }
                    output.push(part.to_owned());
                }
            }
            syllables.push(output);
        }
        if target == Language::Japanese {
            syllables = realize_japanese(syllables, |token| japanese_inventory().contains(&token));
        }
        syllables
    }

    fn mapped(lyrics: &str, target: Language) -> Vec<String> {
        mapped_syllables(lyrics, target).into_iter().flatten().collect()
    }

    /// Phoneme inventory used by a typical Japanese voicebank table. It has
    /// open syllables plus N, and no English-only vowels or Turkish-only phones.
    fn japanese_inventory() -> Vec<&'static str> {
        vec![
            "a", "i", "u", "e", "o", "N", "cl", "sil", "pau", "k", "g", "s", "z", "t", "d",
            "n", "h", "b", "p", "m", "y", "r", "w", "f", "v", "ch", "j", "sh", "ts", "ky",
            "gy", "ny", "hy", "by", "py", "my", "ry",
        ]
    }

    fn english_inventory() -> Vec<&'static str> {
        vec![
            "aa", "ae", "ah", "ao", "aw", "ax", "ay", "b", "ch", "d", "dh", "eh", "er", "ey",
            "f", "g", "hh", "ih", "iy", "jh", "k", "l", "m", "n", "ng", "ow", "oy", "p", "r",
            "s", "sh", "t", "th", "uh", "uw", "v", "w", "y", "z", "zh", "cl", "sil",
        ]
    }

    #[test]
    fn dictionary_is_complete() {
        assert_eq!(dictionary().entries.len(), 13_726);
        for key in ["a", "e", "i", "o", "u", "b", "c", "ch", "sh", "mer", "gue", "zel", "chi", "chek", "shar", "keu", "goez", "le", "rin"] {
            assert!(dictionary().entries.contains_key(key), "missing dictionary key {key}");
        }
    }

    #[test]
    fn real_turkish_words() {
        assert_eq!(
            phones("merhaba"),
            vec![
                vec!["m.", "E.", "r."],
                vec!["h.", "a."],
                vec!["b.", "a."],
            ]
        );
        assert_eq!(flattened("güzel"), "g. U. z. e. l.");
        assert_eq!(flattened("çiçek"), "C. i. C. e. k.");
        assert_eq!(flattened("şarkı"), "S. a. r. k. I.");
        assert_eq!(flattened("gözlerin"), "g. O. z. l. E. r. i. n.");
    }

    #[test]
    fn real_turkish_word_syllables() {
        assert_eq!(phones("güzel"), vec![vec!["g.", "U."], vec!["z.", "e.", "l."]]);
        assert_eq!(phones("çiçek"), vec![vec!["C.", "i."], vec!["C.", "e.", "k."]]);
        assert_eq!(phones("şarkı"), vec![vec!["S.", "a.", "r."], vec!["k.", "I."]]);
        assert_eq!(phones("gözlerin"), vec![
            vec!["g.", "O.", "z."],
            vec!["l.", "E."],
            vec!["r.", "i.", "n."],
        ]);
    }

    #[test]
    fn uppercase_turkish_letters() {
        assert_eq!(flattened("GÜZEL"), flattened("güzel"));
        assert_eq!(flattened("ÇİÇEK"), flattened("çiçek"));
        assert_eq!(flattened("ŞARKI"), flattened("şarkı"));
        assert_eq!(flattened("GÖZLERİN"), flattened("gözlerin"));
    }

    #[test]
    fn target_symbols_are_not_chosen_by_word_spelling() {
        // Spelling heuristics such as "merhaba contains el" no longer choose a
        // target. Each bank uses its own phoneme set, and these candidates are
        // the pronunciation table for that set.
        assert_eq!(target_candidates("C.", Language::English)[0], "ch");
        assert_eq!(target_candidates("C.", Language::Japanese)[0], "ch");
        assert_eq!(target_candidates("h.", Language::Japanese)[0], "h");
        assert_eq!(target_candidates("h.", Language::English)[0], "hh");
        assert_eq!(target_candidates("c.", Language::English)[0], "jh");
        assert_eq!(target_candidates("S.", Language::Japanese)[0], "sh");
        assert_eq!(target_candidates("l.", Language::Japanese)[0], "r");
        assert_eq!(target_candidates("U.", Language::Japanese)[0], "y u");
        assert_eq!(target_candidates("O.", Language::Japanese)[0], "o");
        assert_eq!(target_candidates("I.", Language::Japanese)[0], "i");
        assert_eq!(target_candidates("U.", Language::English)[0], "uw");
        assert_eq!(target_candidates("I.", Language::English)[0], "ax");
        assert_eq!(target_candidates("u.", Language::English)[0], "uw");
        assert_eq!(target_candidates("o.", Language::English)[0], "ow");
    }

    #[test]
    fn maps_to_target_language_phonemes() {
        // English ARPAbet: ç -> ch, c -> jh, ş -> sh, h -> hh, ı -> ax.
        assert_eq!(
            mapped("çocuklar", Language::English),
            ["ch", "ow", "jh", "uw", "k", "l", "aa", "r"]
        );
        assert_eq!(
            mapped("merhaba", Language::English),
            ["m", "ae", "r", "hh", "aa", "b", "aa"]
        );
        assert_eq!(mapped("şarkı", Language::English), ["sh", "aa", "r", "k", "ax"]);
        assert_eq!(mapped("değil", Language::English), ["d", "eh", "y", "iy", "l"]);
        assert_eq!(mapped("gülümseme", Language::English), ["g", "uw", "l", "uw", "m", "s", "eh", "m", "eh"]);

        // Japanese: open syllables, N coda, r/l kept as r, epenthetic vowels.
        assert_eq!(mapped_syllables("merhaba", Language::Japanese), [
            vec!["m", "e", "r", "u"], vec!["h", "a"], vec!["b", "a"]
        ]);
        assert_eq!(mapped("her", Language::Japanese), ["h", "e", "r"]);
        assert_eq!(mapped_syllables("çocuklar", Language::Japanese), [
            vec!["ch", "o"], vec!["j", "u", "k", "u"], vec!["r", "a", "r"]
        ]);
        assert_eq!(mapped("çiçek", Language::Japanese), ["ch", "i", "ch", "e", "k"]);
        assert_eq!(mapped("şarkı", Language::Japanese), ["sh", "a", "r", "u", "k", "i"]);
        assert_eq!(mapped("güzel", Language::Japanese), ["g", "y", "u", "z", "e", "r"]);
        assert_eq!(mapped("ağaç", Language::Japanese), ["a", "a", "ch"]);

        // Every mapped phone must exist in the target bank inventory.
        for word in [
            "üç", "üçü", "güç", "güneş", "ağaç", "çiçek", "çünkü", "küçük", "üzüm", "yüzük",
            "öğretmen", "değil", "şarkı", "ışık", "göz", "gülümseme", "düğün", "ölçü", "süt",
            "türk", "merhaba", "çocuklar", "annem", "kalem", "top", "kalp", "dert",
            "nasılsın", "şanslıyım", "ben", "sen", "çok", "çocuk", "çay", "çorba", "çanta",
            "bir", "gel", "kalabalık", "yalnız", "karlı", "perde",
            "teşekkürler", "yıldız", "ben seni seviyorum", "kendi", "el", "en",
        ] {
            let english = mapped(word, Language::English);
            assert!(english.iter().all(|phone| english_inventory().contains(&phone.as_str())), "English invalid {word}: {english:?}");
            let japanese = mapped(word, Language::Japanese);
            assert!(japanese.iter().all(|phone| japanese_inventory().contains(&phone.as_str())), "Japanese invalid {word}: {japanese:?}");
        }
        assert_eq!(mapped("güzel", Language::Mandarin), ["k", "y", "ts", "e", "l"]);
        assert_eq!(mapped("göz", Language::Cantonese), ["k", "9", "ts"]);
        assert_eq!(mapped("su", Language::Spanish), ["s", "u"]);
    }

    #[test]
    fn longest_match_and_letter_fallback() {
        // "tren" is not a dictionary syllable: t + ren, with "ren" found.
        assert_eq!(flattened("tren"), "t. r. e. n.");
        // No vowel and no word entry: each letter is looked up on its own.
        assert_eq!(flattened("krk"), "k. r. k.");
        // Syllables are found at the start even when the rest is unknown.
        assert_eq!(flattened("merhaba."), "m. E. r. h. a. b. a.");
    }

    #[test]
    fn continuation_notes_follow_the_turkish_word_target() {
        use crate::model::Extra;
        use crate::synthesis::plan::{LocalBlick, NoteInput};
        use crate::synthesis::score::pronunciation::{Phone, ResolvedNote, special, turkish_marker_target};

        fn note(id: u64, onset: i64, duration: i64, lyrics: &str) -> NoteInput {
            NoteInput {
                id,
                onset: LocalBlick(onset),
                duration,
                pitch: 60,
                lyrics: lyrics.into(),
                phonemes: String::new(),
                musical_type: "singing".into(),
                attributes: Extra::new(),
                extensions: Extra::new(),
            }
        }
        let target = |_lyrics: &str| Language::English;
        let mapped = |lyrics: &str| -> Vec<Vec<Phone>> {
            let language = target(lyrics);
            phones(lyrics).into_iter()
                .map(|syllable| syllable.into_iter()
                    .map(|token| Phone::Stock(target_candidates(&token, language).remove(0)))
                    .collect())
                .collect()
        };
        let word = |lyrics: &str| ResolvedNote::<Phone> {
            language: target(lyrics),
            placeholder_language: None,
            syllables: mapped(lyrics),
            vietnamese: Vec::new(),
            kind: 0,
            xsampa: false,
            dictionary_alphabet: None,
            dictionary_fallback: false,
            error: None,
        };
        let marker = |language: Language| ResolvedNote::<Phone> {
            language,
            placeholder_language: None,
            syllables: vec![vec![Phone::Stock("sil".into())]],
            vietnamese: Vec::new(),
            kind: 0,
            xsampa: false,
            dictionary_alphabet: None,
            dictionary_fallback: false,
            error: None,
        };
        let notes = vec![
            note(1, 0, 480, "unutma"),
            note(2, 480, 240, "-"),
            note(3, 720, 240, "+"),
            note(4, 960, 960, "küçüğüm"),
            note(5, 1920, 240, "-"),
        ];
        let refs: Vec<&NoteInput> = notes.iter().collect();
        let fallback = Language::Japanese;
        let mut rows: Vec<ResolvedNote<Phone>> = Vec::new();
        rows.push(word("unutma"));
        let language = turkish_marker_target(&refs, &rows, 1, fallback);
        rows.push(marker(language));
        let language = turkish_marker_target(&refs, &rows, 2, fallback);
        rows.push(marker(language));
        rows.push(word("küçüğüm"));
        let language = turkish_marker_target(&refs, &rows, 4, fallback);
        rows.push(marker(language));

        special::distribute_with(&refs, &mut rows, Language::Turkish, &mut |_| Ok(()), &|_, _| Ok(false)).unwrap();

        assert_eq!(rows[1].language, target("unutma"));
        assert_eq!(rows[2].language, target("unutma"));
        assert_eq!(rows[4].language, target("küçüğüm"));
        for row in &rows {
            assert!(row.error.is_none(), "unexpected row error: {:?}", row.error);
        }
        assert_eq!(rows[1].kind, 2);
        assert_eq!(rows[4].kind, 2);
        assert_ne!(rows[2].kind, 1);
        let raw = mapped("unutma");
        assert!(raw.len() >= 2);
        assert_eq!(rows[2].syllables, raw[1..].to_vec());
    }


    #[test]
    fn turkish_words_do_not_add_an_extra_schwa() {
        for (word, expected) in [
            ("merhaba", "m. E. r. h. a. b. a."),
            ("kalp", "k. a. l. p."),
            ("deniz", "d. e. n. i. z."),
            ("türk", "t. U. r. k."),
            ("metin", "m. e. t. i. n."),
            ("gel", "g. e. l."),
            ("kalem", "k. a. l. e. m."),
            ("annem", "a. n. n. e. m."),
        ] {
            assert_eq!(flattened(word), expected, "{word}");
        }
    }

    #[test]
    fn turkish_yumusak_ge_never_opens_like_a_plosive() {
        for (word, expected) in [
            ("değil", "d. e. y. i. l."),
            ("yağmur", "y. a. a. m. u. r."),
            ("ağaç", "a. a. C."),
            ("küçüğüm", "k. U. C. U. U. m."),
            ("oğlum", "o. o. l. u. m."),
        ] {
            assert_eq!(flattened(word), expected, "{word}");
            assert!(!flattened(word).contains("g."), "{word} contains a plosive g");
        }
    }

    #[test]
    fn turkish_velar_nasal_and_glottal_context() {
        for (word, expected) in [
            ("denk", "d. e. ng. k."),
            ("sanki", "s. a. ng. k. i."),
            ("renk", "r. e. ng. k."),
            ("banka", "b. a. ng. k. a."),
            ("önce", "O. ng. c. e."),
        ] {
            assert_eq!(flattened(word), expected, "{word}");
        }
        for (word, expected) in [
            ("kg", "cl. g."),
            ("akga", "a. cl. g. a."),
        ] {
            assert_eq!(flattened(word), expected, "{word}");
        }
    }

    #[test]
    fn turkish_voicing_and_ulama_context() {
        assert_eq!(flattened("kitap"), "k. i. t. a. p.");
        assert_eq!(flattened("dolap"), "d. o. l. a. p.");
        assert_eq!(flattened("ağaç"), "a. a. C.");
        assert_eq!(flattened("kanat"), "k. a. n. a. t.");
        assert_eq!(flattened("top"), "t. o. p.");
        assert_eq!(flattened("aç"), "a. C.");
        assert_eq!(flattened("dert"), "d. E. r. t.");
        for (word, expected) in [
            ("kitap", "k. i. t. a. b."),
            ("dolap", "d. o. l. a. b."),
            ("ağaç", "a. a. c."),
            ("kanat", "k. a. n. a. d."),
        ] {
            let resolved = resolve_with_context(word, None, Some("aldım")).unwrap();
            let flat = resolved.into_iter().flatten().collect::<Vec<_>>().join(" ");
            assert_eq!(flat, expected, "{word} before a vowel");
        }
        assert_eq!(
            resolve_with_context("kitap aldım", None, None).unwrap().into_iter().flatten().collect::<Vec<_>>().join(" "),
            "k. i. t. a. b. a. l. d. I. m."
        );
        assert_eq!(
            resolve_with_context("kitap de", None, None).unwrap().into_iter().flatten().collect::<Vec<_>>().join(" "),
            "k. i. t. a. p. t. e."
        );
        assert_eq!(
            resolve_with_context("araba de", None, None).unwrap().into_iter().flatten().collect::<Vec<_>>().join(" "),
            "a. r. a. b. a. d. e."
        );
    }

    #[test]
    fn turkish_e_open_and_closed_exceptions() {
        for (word, expected) in [
            ("ben", "b. E. n."),
            ("sen", "s. E. n."),
            ("kel", "k. E. l."),
            ("bel", "b. E. l."),
            ("del", "d. E. l."),
            ("her", "h. E. r."),
            ("yer", "y. E. r."),
            ("der", "d. E. r."),
            ("el", "e. l."),
            ("en", "e. n."),
            ("kendi", "k. e. n. d. i."),
            ("şemşiye", "S. e. m. S. i. y. e."),
            ("kalem", "k. a. l. e. m."),
            ("annem", "a. n. n. e. m."),
        ] {
            assert_eq!(flattened(word), expected, "{word}");
        }
        // Unknown words fall back to e + r -> æ, not a blanket first-syllable rule.
        assert!(phones("deniz")[0].contains(&"e.".to_owned()));
        assert!(phones("metin")[0].contains(&"e.".to_owned()));
        assert!(phones("defter")[0].contains(&"e.".to_owned()));
        assert!(phones("defter")[1].contains(&"E.".to_owned()));
    }

    #[test]
    fn turkish_rule_continuation_words_stay_consistent() {
        let resolved = resolve("küçüğüm").unwrap();
        assert_eq!(resolved.len(), 3);
        assert_eq!(resolved[2], vec!["U.", "m."]);
        let kalp = resolve("kalp").unwrap();
        assert_eq!(kalp, vec![vec!["k.", "a.", "l.", "p."]]);
        let metin = resolve("metin").unwrap();
        assert_eq!(metin, vec![vec!["m.", "e."], vec!["t.", "i.", "n."]]);
    }

    fn phone_class(symbol: &str) -> &'static str {
        if matches!(symbol, "a" | "e" | "i" | "o" | "u" | "aa" | "ae" | "ah" | "ao" | "aw" | "ax" | "ay" | "eh" | "er" | "ey" | "ih" | "iy" | "ow" | "oy" | "uh" | "uw") {
            "vowel"
        } else if matches!(symbol, "sil" | "pau") {
            "silence"
        } else if symbol == "cl" {
            "stop"
        } else {
            "consonant"
        }
    }

    fn bank_entries(inventory: &[&'static str]) -> Vec<(&'static str, &'static str)> {
        let mut entries = Vec::new();
        for symbol in inventory {
            if !entries.iter().any(|(existing, _)| existing == symbol) {
                entries.push((*symbol, phone_class(symbol)));
            }
        }
        entries
    }

    fn write_bank(dir: &std::path::Path, language: &str, entries: &[(&str, &str)]) {
        let mut tsv = String::from("Language\tPhoneme (System)\tPhoneme (XSAMPA)\tSys. Category\n");
        for (symbol, category) in entries {
            tsv.push_str(&format!("{language}\t{symbol}\t{symbol}\t{category}\n"));
        }
        std::fs::write(dir.join("phoneme-table.tsv"), tsv).unwrap();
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
                database: serde_json::json!({}),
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

    fn resolve_bank_notes(
        frontend: &crate::synthesis::score::LyricFrontend,
        tree: &crate::synthesis::voice::PreparedTree,
        inherited: Language,
        lyrics: &[&str],
    ) -> Vec<crate::synthesis::score::pronunciation::ResolvedNote> {
        let notes: Vec<_> = lyrics.iter().enumerate()
            .map(|(index, lyric)| test_note(index as u64 + 1, index as i64 * 480, 480, lyric))
            .collect();
        let mut input = test_owner(notes);
        // The track/note language is the selected language, not the bank's
        // default. Keep it explicit so the test follows the UI rule.
        input.voice.database = serde_json::json!({"languageOverride": inherited.id()});
        let refs: Vec<&crate::synthesis::plan::NoteInput> = input.notes.iter().collect();
        crate::synthesis::score::pronunciation::resolve_owner(
            &refs,
            inherited,
            &input,
            frontend,
            tree,
            crate::synthesis::voice::VoiceFamily::Sv2,
        ).unwrap()
    }

    fn displayed(row: &crate::synthesis::score::pronunciation::ResolvedNote,
        frontend: &crate::synthesis::score::LyricFrontend,
        tree: &crate::synthesis::voice::PreparedTree) -> Vec<String> {
        row.syllables.iter().flatten().map(|token| match token {
            crate::synthesis::score::pronunciation::Phone::Stock(token) =>
                frontend.display_token(row.language, token, false, tree).unwrap(),
            crate::synthesis::score::pronunciation::Phone::Selected(phone) => phone.token.clone(),
        }).collect()
    }

    #[test]
    fn turkish_word_table_matches_expected_english_and_japanese_phones() {
        let flat = |word: &str, language: Language| mapped(word, language).join(" ");
        let table: &[(&str, &str, &str)] = &[
            ("nasılsın", "n aa s ax l s ax n", "n a s i r u s i N"),
            ("şanslıyım", "sh aa n s l ax y ax m", "sh a N s r i y i N"),
            ("ben", "b ae n", "b e N"),
            ("sen", "s ae n", "s e N"),
            ("çok", "ch ow k", "ch o k"),
            ("çocuk", "ch ow jh uw k", "ch o j u k"),
            ("çay", "ch aa y", "ch a y"),
            ("çorba", "ch ow r b aa", "ch o r u b a"),
            ("çanta", "ch aa n t aa", "ch a N t a"),
            ("üç", "uw ch", "y u ch"),
            ("üçü", "uw ch uw", "y u ch y u"),
            ("güç", "g uw ch", "g y u ch"),
            ("güneş", "g uw n eh sh", "g y u n e sh"),
            ("ağaç", "aa aa ch", "a a ch"),
            ("çiçek", "ch iy ch eh k", "ch i ch e k"),
            ("çünkü", "ch uw ng k uw", "ch y u N k y u"),
            ("küçük", "k uw ch uw k", "k y u ch y u k"),
            ("üzüm", "uw z uw m", "y u z y u N"),
            ("yüzük", "y uw z uw k", "y u z y u k"),
            ("öğretmen", "er er r eh t m eh n", "o o r e t e m e N"),
            ("değil", "d eh y iy l", "d e y i r"),
            ("şarkı", "sh aa r k ax", "sh a r u k i"),
            ("ışık", "ax sh ax k", "i sh i k"),
            ("göz", "g er z", "g o z"),
            ("gülümseme", "g uw l uw m s eh m eh", "g y u r y u N s e m e"),
            ("düğün", "d uw uw n", "d y u y u N"),
            ("ölçü", "er l ch uw", "o r u ch y u"),
            ("süt", "s uw t", "s y u t"),
            ("türk", "t uw r k", "t y u r u k"),
            ("merhaba", "m ae r hh aa b aa", "m e r u h a b a"),
            ("çocuklar", "ch ow jh uw k l aa r", "ch o j u k u r a r"),
            ("annem", "aa n n eh m", "a N n e N"),
            ("kalem", "k aa l eh m", "k a r e N"),
            ("top", "t ow p", "t o p"),
            ("kalp", "k aa l p", "k a r u p"),
            ("dert", "d ae r t", "d e r u t"),
            ("bir", "b iy r", "b i r"),
            ("gel", "g eh l", "g e r"),
            ("kalabalık", "k aa l aa b aa l ax k", "k a r a b a r i k"),
            ("yalnız", "y aa l n ax z", "y a r u n i z"),
            ("karlı", "k aa r l ax", "k a r u r i"),
            ("perde", "p ae r d eh", "p e r u d e"),
            ("teşekkürler", "t eh sh eh k k uw r l ae r", "t e sh e k e k y u r u r e r"),
            ("yıldız", "y ax l d ax z", "y i r u d i z"),
            ("ben seni seviyorum", "b ae n s eh n iy s eh v iy y ow r uw m", "b e N s e n i s e v i y o r u N"),
            ("her", "hh ae r", "h e r"),
            ("kendi", "k eh n d iy", "k e N d i"),
            ("el", "eh l", "e r"),
            ("en", "eh n", "e N"),
        ];
        for (word, english, japanese) in table {
            assert_eq!(&flat(word, Language::English), english, "English phones for {word}");
            assert_eq!(&flat(word, Language::Japanese), japanese, "Japanese phones for {word}");
        }
    }

    #[test]
    fn turkish_uc_is_one_syllable_and_has_no_extra_vowel() {
        assert_eq!(phones("üç"), vec![vec!["U.", "C."]]);
        for target in [Language::English, Language::Japanese] {
            let syllables = mapped_syllables("üç", target);
            assert_eq!(syllables.len(), 1, "{} should stay one syllable", target.id());
            let flat = mapped("üç", target);
            let last = flat.last().expect("üç has phones");
            assert_ne!(phone_class(last), "vowel", "{} ends with a vowel: {flat:?}", target.id());
        }
        // English uses the rounded "uw"; Japanese uses the palatalized
        // "y u" ("yu") sequence instead of plain "i" or "u".
        assert_eq!(mapped("üç", Language::English), ["uw", "ch"]);
        assert_eq!(mapped("üç", Language::Japanese), ["y", "u", "ch"]);
    }

    #[test]
    fn turkish_final_consonants_do_not_get_an_extra_vowel() {
        for (word, expected) in [
            ("üç", "y u ch"),
            ("güç", "g y u ch"),
            ("ağaç", "a a ch"),
            ("top", "t o p"),
            ("kalp", "k a r u p"),
            ("türk", "t y u r u k"),
            ("dert", "d e r u t"),
            ("çiçek", "ch i ch e k"),
            ("ışık", "i sh i k"),
            ("göz", "g o z"),
            ("süt", "s y u t"),
            ("bir", "b i r"),
            ("gel", "g e r"),
        ] {
            let flat = mapped(word, Language::Japanese);
            assert_eq!(flat.join(" "), expected, "{word}");
            let last = flat.last().expect("word has phones");
            assert_ne!(phone_class(last), "vowel", "{word} ended with a vowel: {flat:?}");
        }
    }

    #[test]
    fn turkish_l_and_r_are_never_dropped_in_japanese() {
        for (word, expected) in [
            ("nasılsın", "n a s i r u s i N"),
            ("şanslıyım", "sh a N s r i y i N"),
            ("kalabalık", "k a r a b a r i k"),
            ("yalnız", "y a r u n i z"),
            ("karlı", "k a r u r i"),
            ("perde", "p e r u d e"),
            ("kalp", "k a r u p"),
            ("türk", "t y u r u k"),
            ("dert", "d e r u t"),
            ("bir", "b i r"),
            ("gel", "g e r"),
            ("şarkı", "sh a r u k i"),
        ] {
            let flat = mapped(word, Language::Japanese);
            assert_eq!(flat.join(" "), expected, "{word}");
            let l_count = word.chars().filter(|&c| c == 'l').count();
            let r_count = flat.iter().filter(|phone| phone.as_str() == "r").count();
            assert!(r_count >= l_count, "{word}: l dropped, phones {flat:?}");
            if word.chars().any(|c| c == 'r' || c == 'l') {
                assert!(flat.iter().any(|phone| phone == "r"), "{word}: no r in {flat:?}");
            }
        }
    }

    #[test]
    fn turkish_ch_words_resolve_to_phones() {
        for (word, universal, english, japanese) in [
            ("çok", "C. o. k.", "ch ow k", "ch o k"),
            ("çocuk", "C. o. c. u. k.", "ch ow jh uw k", "ch o j u k"),
            ("çiçek", "C. i. C. e. k.", "ch iy ch eh k", "ch i ch e k"),
            ("çay", "C. a. y.", "ch aa y", "ch a y"),
            ("çorba", "C. o. r. b. a.", "ch ow r b aa", "ch o r u b a"),
            ("çanta", "C. a. n. t. a.", "ch aa n t aa", "ch a N t a"),
        ] {
            assert_eq!(flattened(word), universal, "{word} universal");
            assert_eq!(mapped(word, Language::English).join(" "), english, "{word} English");
            assert_eq!(mapped(word, Language::Japanese).join(" "), japanese, "{word} Japanese");
        }
    }

    #[test]
    fn english_bank_maps_turkish_to_valid_arpabet_including_resource_tokens() {
        let directory = tempfile::tempdir().unwrap();
        let entries = bank_entries(&english_inventory());
        write_bank(directory.path(), "english", &entries);
        std::fs::write(directory.path().join("cmudict-07b.txt"), "HELLO  HH AX0 L OW1\n").unwrap();
        let tree = crate::synthesis::voice::PreparedTree::test_phone_tree(
            &[("english-phones", &entries)],
            &entries,
        );
        let frontend = crate::synthesis::score::LyricFrontend::new(
            directory.path(), "english", &["english".to_string()],
        ).unwrap();
        let rows = resolve_bank_notes(&frontend, &tree, Language::Turkish, &["çocuklar", "merhaba", "şarkı"]);
        for row in &rows {
            assert_eq!(row.error, None, "row error: {:?}", row.error);
            assert_eq!(row.language, Language::English);
            // Legacy tables return resource tokens (phoneme:<len>:<symbol>...).
            // With a single mapping pass they display and resolve normally.
            assert!(row.syllables.iter().flatten().all(|token| matches!(token,
                crate::synthesis::score::pronunciation::Phone::Stock(value) if value.starts_with("phoneme:"))));
        }
        assert_eq!(displayed(&rows[0], &frontend, &tree), ["ch", "ow", "jh", "uw", "k", "l", "aa", "r"]);
        assert_eq!(displayed(&rows[1], &frontend, &tree), ["m", "ae", "r", "hh", "aa", "b", "aa"]);
        assert_eq!(displayed(&rows[2], &frontend, &tree), ["sh", "aa", "r", "k", "ax"]);
        assert!(displayed(&rows[0], &frontend, &tree).iter().all(|phone| english_inventory().contains(&phone.as_str())));
    }

    #[test]
    fn japanese_bank_maps_turkish_to_its_own_inventory() {
        let directory = tempfile::tempdir().unwrap();
        let entries = bank_entries(&japanese_inventory());
        write_bank(directory.path(), "japanese", &entries);
        let tree = crate::synthesis::voice::PreparedTree::test_phone_tree(
            &[("japanese-phones", &entries)],
            &entries,
        );
        let frontend = crate::synthesis::score::LyricFrontend::new(
            directory.path(), "japanese", &["japanese".to_string()],
        ).unwrap();
        let rows = resolve_bank_notes(&frontend, &tree, Language::Turkish,
            &["her", "merhaba", "çocuklar", "şarkı", "teşekkürler"]);
        for row in &rows {
            assert_eq!(row.error, None, "row error: {:?}", row.error);
            assert_eq!(row.language, Language::Japanese);
            let phones = displayed(row, &frontend, &tree);
            assert!(phones.iter().all(|phone| japanese_inventory().contains(&phone.as_str())), "invalid Japanese phones: {phones:?}");
        }
        assert_eq!(displayed(&rows[0], &frontend, &tree), ["h", "e", "r"]);
        assert_eq!(displayed(&rows[1], &frontend, &tree), ["m", "e", "r", "u", "h", "a", "b", "a"]);
        assert_eq!(displayed(&rows[2], &frontend, &tree), ["ch", "o", "j", "u", "k", "u", "r", "a", "r"]);
        assert_eq!(displayed(&rows[3], &frontend, &tree), ["sh", "a", "r", "u", "k", "i"]);
    }

    #[test]
    fn english_selection_does_not_apply_turkish_rules() {
        let directory = tempfile::tempdir().unwrap();
        let entries = bank_entries(&english_inventory());
        write_bank(directory.path(), "english", &entries);
        std::fs::write(directory.path().join("cmudict-07b.txt"), "HELLO  HH AX0 L OW1\n").unwrap();
        let tree = crate::synthesis::voice::PreparedTree::test_phone_tree(
            &[("english-phones", &entries)],
            &entries,
        );
        let frontend = crate::synthesis::score::LyricFrontend::new(
            directory.path(), "english", &["english".to_string()],
        ).unwrap();
        let rows = resolve_bank_notes(&frontend, &tree, Language::English, &["çocuklar", "merhaba"]);
        for (row, word) in rows.iter().zip(["çocuklar", "merhaba"]) {
            if let Some(error) = &row.error {
                assert!(!error.contains("Turkish"), "Turkish rules must not run for English: {error}");
                assert!(error.contains("dictionary has no pronunciation") || error.contains("no usable phoneme"), "unexpected error: {error}");
            } else {
                let phones = displayed(row, &frontend, &tree);
                let turkish_mapping: &[&str] = match word {
                    "çocuklar" => &["ch", "ow", "jh", "uw", "k", "l", "aa", "r"],
                    _ => &["m", "ae", "r", "hh", "aa", "b", "aa"],
                };
                assert_ne!(phones, turkish_mapping, "Turkish rule leaked into English for {word}");
                assert!(phones.iter().all(|phone| english_inventory().contains(&phone.as_str())), "invalid English phones for {word}: {phones:?}");
                // Turkish ç -> ch at the start of "çocuklar" is a Turkish spelling
                // rule, not English G2P. English G2P treats the word as English.
                if word == "çocuklar" {
                    assert_ne!(phones.first().map(String::as_str), Some("ch"), "Turkish ç -> ch rule leaked into English: {phones:?}");
                }
            }
        }
        // The same English bank still resolves an English word normally.
        let rows = resolve_bank_notes(&frontend, &tree, Language::English, &["hello"]);
        assert_eq!(rows[0].error, None);
        assert_eq!(rows[0].language, Language::English);
        assert!(displayed(&rows[0], &frontend, &tree).iter().all(|phone| english_inventory().contains(&phone.as_str())));
    }

}
