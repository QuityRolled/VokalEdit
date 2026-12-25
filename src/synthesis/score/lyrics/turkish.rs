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

/// Lowercase ASCII spelling of a whole lyric. Separators between words are
/// kept as spaces so that patterns never match across words.
pub fn spelling(lyrics: &str) -> String {
    let mut result = String::new();
    let mut open = false;
    for c in lyrics.chars() {
        if let Some(unit) = unit(c) {
            result.push_str(unit.key);
            open = false;
        } else if !open {
            result.push(' ');
            open = true;
        }
    }
    result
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

const SCHWA: &str = "e.";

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

fn vowel_token(token: &str) -> bool {
    matches!(token, "a." | "e." | "E." | "I." | "i." | "o." | "O." | "u." | "U.")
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

    // A short schwa release after m, n, l, r before another consonant or at
    // word end. A vowel that already follows (in the word or the table entry)
    // means no schwa.
    for index in 0..slots.len() {
        let ch = slots[index].ch;
        if !matches!(ch, 'm' | 'n' | 'l' | 'r') {
            continue;
        }
        if ch == 'n' && letters.get(index + 1).is_some_and(|&c| velar_ng(c)) {
            continue;
        }
        if slots.get(index + 1).is_some_and(|slot| slot.vowel) {
            continue;
        }
        let next_token = slots.get(index + 1).map(|slot| slot.token.as_str()).unwrap_or("");
        if vowel_token(next_token) || slots[index].after.iter().any(|token| vowel_token(token)) {
            continue;
        }
        slots[index].after.push(SCHWA.into());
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

/// Select the bank language for a note, following `Turkce_Yap_3.0.js`.
pub fn override_language(lyrics: &str) -> Option<Language> {
    let text = spelling(lyrics);
    let has = |pattern: &str| text.contains(pattern);
    if has("lae") || has("lEl") {
        Some(Language::Japanese)
    } else if has("el") || has("lue") {
        Some(Language::Japanese)
    } else if has("loe") || has("li") {
        Some(Language::Japanese)
    } else if has("il") || has("lE") {
        Some(Language::Japanese)
    } else if has("leu") || has("leuu") {
        Some(Language::Mandarin)
    } else if has("El") || has("le") {
        Some(Language::Japanese)
    } else if has("ae") || has("j") {
        Some(Language::English)
    } else if has("eu") || has("ue") {
        Some(Language::Mandarin)
    } else if has("oe") {
        Some(Language::Cantonese)
    } else if has("e") {
        Some(Language::Japanese)
    } else if has("a") {
        Some(Language::English)
    } else if has("u") {
        Some(Language::Spanish)
    } else if text
        .char_indices()
        .any(|(index, c)| c == 'c' && text[index + 1..].chars().next() != Some('h'))
    {
        Some(Language::English)
    } else {
        None
    }
}

/// Ordered target symbols to try for a universal Turkish token.
pub fn target_candidates(token: &str, target: Language) -> Vec<String> {
    let mut result = Vec::new();
    let mut push = |value: String| {
        if !value.is_empty() && !result.contains(&value) {
            result.push(value);
        }
    };
    let stripped = token.strip_suffix('.').unwrap_or(token).to_owned();
    // Mandarin and Cantonese use the universal token itself as their system
    // symbol for most phones. The dotted tables carry the same values.
    let universal = table(Language::Japanese)
        .and_then(|table| table.unified.get(token))
        .cloned()
        .unwrap_or_else(|| stripped.clone());
    match target {
        Language::Mandarin => {
            let alias = match token {
                "r." => Some("z`"),
                "O." => Some("o"),
                "E." => Some("e"),
                _ => None,
            };
            if let Some(value) = alias {
                push(value.to_owned());
            }
            push(universal.clone());
            push(stripped.clone());
            push(token.to_owned());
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
                push(value.to_owned());
            }
            push(universal.clone());
            push(stripped.clone());
            push(token.to_owned());
        }
        _ => {
            if let Some(table) = table(target) {
                if let Some(unified) = table.unified.get(token)
                    && let Some(base) = table.base_by_token.get(unified)
                {
                    push(base.clone());
                }
                if table.base.contains_key(&stripped) {
                    push(stripped.clone());
                } else if let Some(name) = table
                    .base
                    .keys()
                    .find(|name| name.eq_ignore_ascii_case(&stripped))
                {
                    push(name.clone());
                }
                let alias = match (target, token) {
                    (Language::Japanese, "c.") => Some("j"),
                    (Language::Japanese, "j.") => Some("j"),
                    (Language::Japanese, "r.") => Some("r"),
                    (Language::Japanese, "rr.") => Some("r"),
                    (Language::Japanese, "I.") => Some("i"),
                    (Language::Japanese, "O.") => Some("o"),
                    (Language::Japanese, "U.") => Some("u"),
                    (Language::Japanese, "th.") => Some("t"),
                    (Language::English, "C.") => Some("ch"),
                    (Language::English, "S.") => Some("sh"),
                    (Language::English, "I.") => Some("ih"),
                    (Language::English, "O.") => Some("ao"),
                    (Language::English, "o.") => Some("ao"),
                    (Language::English, "r.") => Some("r"),
                    (Language::English, "c.") => Some("jh"),
                    (Language::Spanish, "C.") => Some("ch"),
                    (Language::Spanish, "S.") => Some("s"),
                    (Language::Spanish, "I.") => Some("i"),
                    (Language::Spanish, "O.") => Some("o"),
                    (Language::Spanish, "U.") => Some("u"),
                    (Language::Spanish, "by.") => Some("b"),
                    (Language::Spanish, "dy.") => Some("d"),
                    (Language::Spanish, "gy.") => Some("g"),
                    (Language::Spanish, "hy.") => Some("x"),
                    (Language::Spanish, "ky.") => Some("k"),
                    (Language::Spanish, "ly.") => Some("l"),
                    (Language::Spanish, "my.") => Some("m"),
                    (Language::Spanish, "ny.") => Some("n"),
                    (Language::Spanish, "py.") => Some("p"),
                    (Language::Spanish, "ry.") => Some("r"),
                    (Language::Spanish, "ty.") => Some("t"),
                    _ => None,
                };
                if let Some(value) = alias {
                    push(value.to_owned());
                }
            }
            push(token.to_owned());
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

    fn mapped(lyrics: &str, target: Language) -> Vec<String> {
        phones(lyrics)
            .into_iter()
            .flatten()
            .map(|token| target_candidates(&token, target).remove(0))
            .collect()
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
                vec!["m.", "E.", "r.", "e."],
                vec!["h.", "a."],
                vec!["b.", "a."],
            ]
        );
        assert_eq!(flattened("güzel"), "g. U. z. e. l. e.");
        assert_eq!(flattened("çiçek"), "C. i. C. e. k.");
        assert_eq!(flattened("şarkı"), "S. a. r. e. k. I.");
        assert_eq!(flattened("gözlerin"), "g. O. z. l. E. r. i. n. e.");
    }

    #[test]
    fn real_turkish_word_syllables() {
        assert_eq!(phones("güzel"), vec![vec!["g.", "U."], vec!["z.", "e.", "l.", "e."]]);
        assert_eq!(phones("çiçek"), vec![vec!["C.", "i."], vec!["C.", "e.", "k."]]);
        assert_eq!(phones("şarkı"), vec![vec!["S.", "a.", "r.", "e."], vec!["k.", "I."]]);
        assert_eq!(phones("gözlerin"), vec![
            vec!["g.", "O.", "z."],
            vec!["l.", "E."],
            vec!["r.", "i.", "n.", "e."],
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
    fn automatic_language_overrides() {
        assert_eq!(override_language("merhaba"), Some(Language::Japanese));
        // The JS rule order checks "el" before "ue".
        assert_eq!(override_language("güzel"), Some(Language::Japanese));
        assert_eq!(override_language("çiçek"), Some(Language::Japanese));
        assert_eq!(override_language("şarkı"), Some(Language::Mandarin));
        assert_eq!(override_language("gözlerin"), Some(Language::Japanese));
        // The JS rule order checks "le" before "oe".
        assert_eq!(override_language("gözler"), Some(Language::Japanese));
        assert_eq!(override_language("göz"), Some(Language::Cantonese));
        assert_eq!(override_language("araba"), Some(Language::English));
        assert_eq!(override_language("kitap"), Some(Language::English));
        assert_eq!(override_language("su"), Some(Language::Spanish));
        assert_eq!(override_language("ceket"), Some(Language::Japanese));
        assert_eq!(override_language("c"), Some(Language::English));
        assert_eq!(override_language("h"), None);
    }

    #[test]
    fn maps_to_target_language_phonemes() {
        assert_eq!(mapped("merhaba", Language::Japanese), ["m", "ae", "r", "e", "h", "a", "b", "a"]);
        assert_eq!(mapped("güzel", Language::Mandarin), ["k", "y", "ts", "e", "l", "e"]);
        assert_eq!(mapped("çiçek", Language::Japanese), ["ch", "i", "ch", "e", "k"]);
        assert_eq!(mapped("şarkı", Language::Mandarin), ["s\\", "a", "z`", "e", "kh", "i\\"]);
        assert_eq!(
            mapped("gözlerin", Language::Japanese),
            ["g", "o", "z", "r", "ae", "r", "i", "n", "e"]
        );
        assert_eq!(mapped("araba", Language::English), ["aa", "r", "aa", "b", "aa"]);
        assert_eq!(mapped("göz", Language::Cantonese), ["k", "9", "ts"]);
        assert_eq!(mapped("su", Language::Spanish), ["s", "u"]);
    }

    #[test]
    fn longest_match_and_letter_fallback() {
        // "tren" is not a dictionary syllable: t + ren, with "ren" found.
        assert_eq!(flattened("tren"), "t. r. e. n. e.");
        // No vowel and no word entry: each letter is looked up on its own.
        assert_eq!(flattened("krk"), "k. r. e. k.");
        // Syllables are found at the start even when the rest is unknown.
        assert_eq!(flattened("merhaba."), "m. E. r. e. h. a. b. a.");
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
        let target = |lyrics: &str| override_language(lyrics).expect("Turkish letter rule selects a target");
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
        assert_ne!(target("unutma"), target("küçüğüm"));
        assert_ne!(target("unutma"), fallback);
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
    fn turkish_schwa_after_sonorants() {
        for (word, expected) in [
            ("merhaba", "m. E. r. e. h. a. b. a."),
            ("kalp", "k. a. l. e. p."),
            ("deniz", "d. e. n. i. z."),
            ("türk", "t. U. r. e. k."),
            ("metin", "m. e. t. i. n. e."),
            ("gel", "g. e. l. e."),
            ("kalem", "k. a. l. e. m. e."),
            ("annem", "a. n. e. n. e. m. e."),
        ] {
            assert_eq!(flattened(word), expected, "{word}");
        }
    }

    #[test]
    fn turkish_yumusak_ge_never_opens_like_a_plosive() {
        for (word, expected) in [
            ("değil", "d. e. y. i. l. e."),
            ("yağmur", "y. a. a. m. u. r. e."),
            ("ağaç", "a. a. C."),
            ("küçüğüm", "k. U. C. U. U. m. e."),
            ("oğlum", "o. o. l. u. m. e."),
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
        assert_eq!(flattened("dert"), "d. E. r. e. t.");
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
            "k. i. t. a. b. a. l. e. d. I. m. e."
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
            ("ben", "b. E. n. e."),
            ("sen", "s. E. n. e."),
            ("kel", "k. E. l. e."),
            ("bel", "b. E. l. e."),
            ("del", "d. E. l. e."),
            ("her", "h. E. r. e."),
            ("yer", "y. E. r. e."),
            ("der", "d. E. r. e."),
            ("el", "e. l. e."),
            ("en", "e. n. e."),
            ("kendi", "k. e. n. e. d. i."),
            ("şemşiye", "S. e. m. e. S. i. y. e."),
            ("kalem", "k. a. l. e. m. e."),
            ("annem", "a. n. e. n. e. m. e."),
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
        assert_eq!(resolved[2], vec!["U.", "m.", "e."]);
        let kalp = resolve("kalp").unwrap();
        assert_eq!(kalp, vec![vec!["k.", "a.", "l.", "e.", "p."]]);
        let metin = resolve("metin").unwrap();
        assert_eq!(metin, vec![vec!["m.", "e."], vec!["t.", "i.", "n.", "e."]]);
    }

}
