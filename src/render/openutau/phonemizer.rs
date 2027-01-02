//! Japanese phonemizer rules ported from OpenUtau (MIT).
//!
//! Based on OpenUtau (MIT), https://github.com/openutau/OpenUtau
//! Source: OpenUtau.Plugin.Builtin/JapaneseCVVCPhonemizer.cs
//! Source: OpenUtau.Plugin.Builtin/JapaneseVCVPhonemizer.cs
//! Source: OpenUtau.Core/Editing/LyricBatchEdits.cs (romaji to kana)
//! Copyright (c) 2014 StAkira. Licensed under the MIT License; see NOTICE.

const PLAIN_VOWELS: &[&str] = &["あ", "い", "う", "え", "お", "を", "ん", "ン"];

const NON_VOWELS: &[&str] = &[
    "息", "吸", "R", "-", "k", "ky", "g", "gy", "s", "sh", "z", "j", "t", "ch", "ty", "ts", "d",
    "dy", "n", "ny", "h", "hy", "f", "b", "by", "p", "py", "m", "my", "y", "r", "4", "ry", "w",
    "v", "ng", "l", "・", "B", "H",
];

/// Vowel lookup rows copied from JapaneseCVVCPhonemizer.vowels.
const VOWELS: &[&str] = &[
    "a=ぁ,あ,か,が,さ,ざ,た,だ,な,は,ば,ぱ,ま,ゃ,や,ら,わ,ァ,ア,カ,ガ,サ,ザ,タ,ダ,ナ,ハ,バ,パ,マ,ャ,ヤ,ラ,ワ",
    "e=ぇ,え,け,げ,せ,ぜ,て,で,ね,へ,べ,ぺ,め,れ,ゑ,ェ,エ,ケ,ゲ,セ,ゼ,テ,デ,ネ,ヘ,ベ,ペ,メ,レ,ヱ",
    "i=ぃ,い,き,ぎ,し,じ,ち,ぢ,に,ひ,び,ぴ,み,り,ゐ,ィ,イ,キ,ギ,シ,ジ,チ,ヂ,ニ,ヒ,ビ,ピ,ミ,リ,ヰ",
    "o=ぉ,お,こ,ご,そ,ぞ,と,ど,の,ほ,ぼ,ぽ,も,ょ,よ,ろ,を,ォ,オ,コ,ゴ,ソ,ゾ,ト,ド,ノ,ホ,ボ,ポ,モ,ョ,ヨ,ロ,ヲ",
    "n=ん",
    "u=ぅ,う,く,ぐ,す,ず,つ,づ,ぬ,ふ,ぶ,ぷ,む,ゅ,ゆ,る,ゥ,ウ,ク,グ,ス,ズ,ツ,ヅ,ヌ,フ,ブ,プ,ム,ュ,ユ,ル,ヴ",
    "N=ン",
    "・=・",
];

/// Consonant lookup rows copied from JapaneseCVVCPhonemizer.consonants.
const CONSONANTS: &[&str] = &[
    "ch=ち,ちぇ,ちゃ,ちゅ,ちょ",
    "gy=ぎ,ぎぇ,ぎゃ,ぎゅ,ぎょ",
    "ts=つ,つぁ,つぃ,つぇ,つぉ",
    "ty=てぃ,てぇ,てゃ,てゅ,てょ",
    "py=ぴ,ぴぇ,ぴゃ,ぴゅ,ぴょ",
    "ry=り,りぇ,りゃ,りゅ,りょ",
    "ly=リ,リェ,リャ,リュ,リョ",
    "ny=に,にぇ,にゃ,にゅ,にょ",
    "r=ら,る,るぃ,れ,ろ",
    "hy=ひ,ひぇ,ひゃ,ひゅ,ひょ",
    "dy=でぃ,でぇ,でゃ,でゅ,でょ",
    "by=び,びぇ,びゃ,びゅ,びょ",
    "b=ば,ぶ,ぶぃ,べ,ぼ",
    "d=だ,で,ど,どぃ,どぅ",
    "g=が,ぐ,ぐぃ,げ,ご",
    "f=ふ,ふぁ,ふぃ,ふぇ,ふぉ",
    "h=は,はぃ,へ,ほ,ほぅ",
    "k=か,く,くぃ,け,こ",
    "j=じ,じぇ,じゃ,じゅ,じょ,ぢ,ぢぇ,ぢゃ,ぢゅ,ぢょ",
    "m=ま,む,むぃ,め,も",
    "n=な,ぬ,ぬぃ,ね,の",
    "p=ぱ,ぷ,ぷぃ,ぺ,ぽ",
    "s=さ,す,すぃ,せ,そ",
    "sh=し,しぇ,しゃ,しゅ,しょ",
    "t=た,て,と,とぃ,とぅ",
    "v=ヴ,ヴぁ,ヴぃ,ヴぅ,ヴぇ,ヴぉ",
    "ky=き,きぇ,きゃ,きゅ,きょ",
    "w=うぃ,うぅ,うぇ,うぉ,わ,ゐ,ゑ,を,ヰ,ヱ",
    "y=いぃ,いぇ,や,ゆ,よ",
    "z=ざ,ず,ずぃ,ぜ,ぞ",
    "dz=づ,づぃ",
    "my=み,みぇ,みゃ,みゅ,みょ",
    "ng=ガ,ギ,グ,ゲ,ゴ,ギェ,ギャ,ギュ,ギョ,カ゜,キ゜,ク゜,ケ゜,コ゜,キ゜ェ,キ゜ャ,キ゜ュ,キ゜ョ",
    "l=ラ,ル,レ,ロ",
    "・=・あ,・い,・う,・え,・お,・ん,・を,・ン",
];

/// Substitutions used when a bank has no extended consonant alias.
const SUBSTITUTION: &[&str] = &[
    "ty,ch,ts=t",
    "j,dy=d",
    "gy=g",
    "ky=k",
    "py=p",
    "ny=n",
    "ry=r",
    "my=m",
    "hy,f=h",
    "by,v=b",
    "dz=z",
    "l=r",
    "ly=l",
];

/// Vowel lookup rows from JapaneseVCVPhonemizer.vowels.
const VCV_VOWELS: &[&str] = &[
    "a=ぁ,あ,か,が,さ,ざ,た,だ,な,は,ば,ぱ,ま,ゃ,や,ら,わ,ァ,ア,カ,ガ,サ,ザ,タ,ダ,ナ,ハ,バ,パ,マ,ャ,ヤ,ラ,ワ,a",
    "e=ぇ,え,け,げ,せ,ぜ,て,で,ね,へ,べ,ぺ,め,れ,ゑ,ェ,エ,ケ,ゲ,セ,ゼ,テ,デ,ネ,ヘ,ベ,ペ,メ,レ,ヱ,e",
    "i=ぃ,い,き,ぎ,し,じ,ち,ぢ,に,ひ,び,ぴ,み,り,ゐ,ィ,イ,キ,ギ,シ,ジ,チ,ヂ,ニ,ヒ,ビ,ピ,ミ,リ,ヰ,i",
    "o=ぉ,お,こ,ご,そ,ぞ,と,ど,の,ほ,ぼ,ぽ,も,ょ,よ,ろ,を,ォ,オ,コ,ゴ,ソ,ゾ,ト,ド,ノ,ホ,ボ,ポ,モ,ョ,ヨ,ロ,ヲ,o",
    "n=ん,n",
    "u=ぅ,う,く,ぐ,す,ず,つ,づ,ぬ,ふ,ぶ,ぷ,む,ゅ,ゆ,る,ゥ,ウ,ク,グ,ス,ズ,ツ,ヅ,ヌ,フ,ブ,プ,ム,ュ,ユ,ル,ヴ,u",
    "N=ン,ng",
];

fn lookup(table: &[&'static str], key: &str) -> Option<&'static str> {
    if key.is_empty() {
        return None;
    }
    for line in table {
        let Some((name, rest)) = line.split_once('=') else {
            continue;
        };
        if rest.split(',').any(|entry| entry == key) {
            return Some(name);
        }
    }
    None
}

/// OpenUtau's `ToUnicodeElements`: split a lyric into Unicode code points.
pub fn to_unicode_elements(text: &str) -> Vec<String> {
    text.chars().map(|ch| ch.to_string()).collect()
}

/// Tail vowel of a kana/lyric character, as used by JA CVVC and JA VCV.
pub fn vowel_of(lyric: &str) -> Option<&'static str> {
    lookup(VOWELS, lyric).or_else(|| lookup(VCV_VOWELS, lyric))
}

/// Look up the tail vowel of the last Unicode element, like `LastOrDefault`.
pub fn vowel_of_last(lyric: &str) -> Option<&'static str> {
    let chars: Vec<char> = lyric.chars().collect();
    let last = chars.last()?;
    let mut buffer = [0u8; 4];
    vowel_of(last.encode_utf8(&mut buffer))
}

/// Consonant symbol for a kana/lyric, as used by JA CVVC VC insertion.
pub fn consonant_of(lyric: &str) -> Option<&'static str> {
    lookup(CONSONANTS, lyric)
}

/// Substitute for a consonant that a bank may not provide.
pub fn substitute(consonant: &str) -> Option<&'static str> {
    for line in SUBSTITUTION {
        let Some((names, target)) = line.split_once('=') else {
            continue;
        };
        if names.split(',').any(|name| name == consonant) {
            return Some(target);
        }
    }
    None
}

pub fn is_plain_vowel(lyric: &str) -> bool {
    PLAIN_VOWELS.contains(&lyric)
}

pub fn is_non_vowel(lyric: &str) -> bool {
    NON_VOWELS.contains(&lyric)
}

/// Standard romaji-to-kana table used for JA phonemizer input.
/// OpenUtau uses WanaKana for this conversion (`LyricBatchEdits.cs`); this is
/// the subset needed by the JA CVVC / VCV phonemizers.
const ROMAJI_KANA: &[(&str, &str)] = &[
    ("a", "あ"), ("i", "い"), ("u", "う"), ("e", "え"), ("o", "お"),
    ("ka", "か"), ("ki", "き"), ("ku", "く"), ("ke", "け"), ("ko", "こ"),
    ("sa", "さ"), ("shi", "し"), ("si", "し"), ("su", "す"), ("se", "せ"), ("so", "そ"),
    ("ta", "た"), ("chi", "ち"), ("ti", "ち"), ("tsu", "つ"), ("tu", "つ"), ("te", "て"), ("to", "と"),
    ("na", "な"), ("ni", "に"), ("nu", "ぬ"), ("ne", "ね"), ("no", "の"),
    ("ha", "は"), ("hi", "ひ"), ("fu", "ふ"), ("hu", "ふ"), ("he", "へ"), ("ho", "ほ"),
    ("ma", "ま"), ("mi", "み"), ("mu", "む"), ("me", "め"), ("mo", "も"),
    ("ya", "や"), ("yu", "ゆ"), ("yo", "よ"),
    ("ra", "ら"), ("ri", "り"), ("ru", "る"), ("re", "れ"), ("ro", "ろ"),
    ("la", "ら"), ("li", "り"), ("lu", "る"), ("le", "れ"), ("lo", "ろ"),
    ("wa", "わ"), ("wi", "うぃ"), ("we", "うぇ"), ("wo", "を"), ("n", "ん"),
    ("ga", "が"), ("gi", "ぎ"), ("gu", "ぐ"), ("ge", "げ"), ("go", "ご"),
    ("za", "ざ"), ("ji", "じ"), ("zi", "じ"), ("zu", "ず"), ("ze", "ぜ"), ("zo", "ぞ"),
    ("da", "だ"), ("de", "で"), ("do", "ど"),
    ("ba", "ば"), ("bi", "び"), ("bu", "ぶ"), ("be", "べ"), ("bo", "ぼ"),
    ("pa", "ぱ"), ("pi", "ぴ"), ("pu", "ぷ"), ("pe", "ぺ"), ("po", "ぽ"),
    ("fa", "ふぁ"), ("fi", "ふぃ"), ("fe", "ふぇ"), ("fo", "ふぉ"),
    ("kya", "きゃ"), ("kyu", "きゅ"), ("kyo", "きょ"),
    ("sha", "しゃ"), ("shu", "しゅ"), ("sho", "しょ"),
    ("cha", "ちゃ"), ("chu", "ちゅ"), ("cho", "ちょ"),
    ("nya", "にゃ"), ("nyu", "にゅ"), ("nyo", "にょ"),
    ("hya", "ひゃ"), ("hyu", "ひゅ"), ("hyo", "ひょ"),
    ("mya", "みゃ"), ("myu", "みゅ"), ("myo", "みょ"),
    ("rya", "りゃ"), ("ryu", "りゅ"), ("ryo", "りょ"),
    ("gya", "ぎゃ"), ("gyu", "ぎゅ"), ("gyo", "ぎょ"),
    ("ja", "じゃ"), ("ju", "じゅ"), ("jo", "じょ"),
    ("bya", "びゃ"), ("byu", "びゅ"), ("byo", "びょ"),
    ("pya", "ぴゃ"), ("pyu", "ぴゅ"), ("pyo", "ぴょ"),
    ("va", "ヴぁ"), ("vi", "ヴぃ"), ("vu", "ヴ"), ("ve", "ヴぇ"), ("vo", "ヴぉ"),
];

/// Convert one romaji mora to kana. Longer yōon / foreign mora match first.
pub fn romaji_to_kana(romaji: &str) -> Option<String> {
    let lower = romaji.trim().to_lowercase();
    ROMAJI_KANA
        .iter()
        .filter(|(key, _)| lower == *key)
        .max_by_key(|(key, _)| key.len())
        .map(|(_, kana)| (*kana).to_owned())
}

/// Convert a simple romaji line to kana, including sokuon (`kk` -> `っk`).
pub fn romaji_line_to_kana(text: &str) -> Option<String> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return None;
    }
    let mut output = String::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        if rest.starts_with("nn") {
            output.push_str("ん");
            rest = &rest[1..];
            continue;
        }
        if rest.starts_with("ch") {
            let mut matched = None;
            for length in (2..=3).rev() {
                if let Some(candidate) = rest.get(..length)
                    && let Some(kana) = romaji_to_kana(candidate)
                {
                    matched = Some((candidate.len(), kana));
                    break;
                }
            }
            if let Some((consumed, kana)) = matched {
                output.push_str(&kana);
                rest = &rest[consumed..];
                continue;
            }
        }
        if let Some(first) = rest.chars().next()
            && !"aiueon".contains(first)
            && rest.chars().nth(1) == Some(first)
            && let Some(tail) = rest.get(1..)
            && romaji_line_to_kana(tail).is_some()
        {
            output.push('っ');
            rest = tail;
            continue;
        }
        let mut matched = false;
        for length in (1..=3).rev() {
            if let Some(candidate) = rest.get(..length)
                && let Some(kana) = romaji_to_kana(candidate)
            {
                output.push_str(&kana);
                rest = &rest[length..];
                matched = true;
                break;
            }
        }
        if !matched {
            return None;
        }
    }
    Some(output)
}

/// A note as seen by the OpenUtau phonemizer.
#[derive(Clone, Copy, Debug, Default)]
pub struct JaNote<'a> {
    pub lyric: &'a str,
    pub phonetic_hint: &'a str,
}

/// One phoneme returned by the phonemizer, with a small `is_vc` marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JaPhoneme {
    pub phoneme: String,
    pub is_vc: bool,
}

/// Candidate aliases for one note, ordered like OpenUtau's lookup tests.
/// This combines JA VCV (CVVC's VV branch is the same form) and JA CVVC.
pub fn alias_candidates(
    lyric: &str,
    phonetic_hint: &str,
    previous_lyric: Option<&str>,
    next_lyric: Option<&str>,
) -> Vec<String> {
    let lyric = lyric.trim();
    if lyric.is_empty() {
        return Vec::new();
    }
    let hint = phonetic_hint.trim();
    let mut out = Vec::new();
    let mut push = |value: String| {
        let value = value.trim().to_owned();
        if !value.is_empty() && !out.contains(&value) {
            out.push(value);
        }
    };
    let source = if hint.is_empty() { lyric } else { hint };
    let mut forms = crate::synthesis::voice::utau::lyric_forms(source, "", looks_turkish(source));
    for form in forms.clone() {
        if let Some(kana) = romaji_line_to_kana(&form) {
            if !forms.contains(&kana) {
                forms.push(kana);
            }
        }
    }
    if !hint.is_empty() {
        push(hint.to_owned());
        if let Some(kana) = romaji_line_to_kana(hint) {
            push(kana);
        }
    }
    let current_forms = if hint.is_empty() {
        forms.clone()
    } else {
        {
            let mut hint_forms = vec![hint.to_owned()];
            if let Some(kana) = romaji_line_to_kana(hint) {
                hint_forms.push(kana);
            }
            hint_forms
        }
    };
    let previous_vowels: Vec<&'static str> = previous_lyric
        .map(|previous| {
            let mut previous_forms =
                crate::synthesis::voice::utau::lyric_forms(previous, "", looks_turkish(previous));
            for form in previous_forms.clone() {
                if let Some(kana) = romaji_line_to_kana(&form) {
                    if !previous_forms.contains(&kana) {
                        previous_forms.push(kana);
                    }
                }
            }
            previous_forms
                .into_iter()
                .filter_map(|form| vowel_of_last(&form))
                .fold(Vec::new(), |mut values, vowel| {
                    if !values.contains(&vowel) {
                        values.push(vowel);
                    }
                    values
                })
        })
        .unwrap_or_default();
    if previous_lyric.is_none() {
        for current in &current_forms {
            push(format!("- {current}"));
            push(current.clone());
        }
    } else {
        for current in &current_forms {
            push(format!("* {current}"));
            push(current.clone());
            push(format!("- {current}"));
            for &vowel in &previous_vowels {
                push(format!("{vowel} {current}"));
            }
        }
    }
    if let Some(next) = next_lyric {
        let next = next.trim();
        let mut next_forms =
            crate::synthesis::voice::utau::lyric_forms(next, "", looks_turkish(next));
        for form in next_forms.clone() {
            if let Some(kana) = romaji_line_to_kana(&form) {
                if !next_forms.contains(&kana) {
                    next_forms.push(kana);
                }
            }
        }
        let mut next_consonants: Vec<&'static str> = Vec::new();
        for form in &next_forms {
            if let Some(consonant) = consonant_of(form)
                && !next_consonants.contains(&consonant)
            {
                next_consonants.push(consonant);
            }
        }
        let vowels: Vec<&'static str> = current_forms
            .iter()
            .filter_map(|form| vowel_of_last(form))
            .fold(Vec::new(), |mut values, vowel| {
                if !values.contains(&vowel) {
                    values.push(vowel);
                }
                values
            });
        for vowel in vowels {
            for &consonant in &next_consonants {
                push(format!("{vowel} {consonant}"));
                if let Some(sub) = substitute(consonant) {
                    push(format!("{vowel} {sub}"));
                }
            }
        }
    }
    out
}

/// Port of JapaneseCVVCPhonemizer.Process for one note, returning the base
/// phoneme and the optional VC phoneme before the next note.
pub fn ja_cvvc_phonemes(
    note: JaNote<'_>,
    prev: Option<JaNote<'_>>,
    next: Option<JaNote<'_>>,
    has_alias: &dyn Fn(&str) -> bool,
) -> Vec<JaPhoneme> {
    let lyric = note.lyric.trim();
    if lyric.is_empty() {
        return Vec::new();
    }
    let hint = note.phonetic_hint.trim();
    let mut current = if hint.is_empty() { lyric.to_owned() } else { hint.to_owned() };
    let mut matched = false;
    if !hint.is_empty() {
        if has_alias(hint) {
            matched = true;
        }
    } else if prev.is_none() {
        for test in [format!("- {lyric}"), lyric.to_owned()] {
            if has_alias(&test) {
                current = test;
                matched = true;
                break;
            }
        }
    } else if is_plain_vowel(lyric) || is_non_vowel(lyric) {
        let previous = prev.map(|note| note.lyric.trim()).unwrap_or("");
        if let Some(vowel) = vowel_of_last(previous) {
            for test in [
                format!("{vowel} {lyric}"),
                format!("* {lyric}"),
                lyric.to_owned(),
            ] {
                if has_alias(&test) {
                    current = test;
                    matched = true;
                    break;
                }
            }
        }
    } else {
        for test in [format!("* {lyric}"), lyric.to_owned()] {
            if has_alias(&test) {
                current = test;
                matched = true;
                break;
            }
        }
    }
    if !matched && !is_plain_vowel(lyric) && !is_non_vowel(lyric) && !hint.is_empty() {
        current = lyric.to_owned();
    }

    let mut result = vec![JaPhoneme { phoneme: current.clone(), is_vc: false }];
    if let Some(next_note) = next
        && next_note.phonetic_hint.trim().is_empty()
    {
        let next_lyric = next_note.lyric.trim();
        if next_lyric.len() > 1 || !is_plain_vowel(next_lyric) {
            if let Some(vowel) = vowel_of_last(lyric)
                && let Some(consonant) = consonant_of(next_lyric)
            {
                let mut vc = format!("{vowel} {consonant}");
                if let Some(sub) = substitute(consonant)
                    && !has_alias(&vc)
                    && has_alias(&format!("{vowel} {sub}"))
                {
                    vc = format!("{vowel} {sub}");
                }
                if has_alias(&vc) {
                    result.push(JaPhoneme { phoneme: vc, is_vc: true });
                }
            }
        }
    }
    result
}

/// Port of JapaneseVCVPhonemizer.Process alias selection for one note.
pub fn ja_vcv_alias(
    note: JaNote<'_>,
    prev: Option<JaNote<'_>>,
    has_alias: &dyn Fn(&str) -> bool,
) -> String {
    let lyric = note.lyric.trim();
    let hint = note.phonetic_hint.trim();
    if !hint.is_empty() && has_alias(hint) {
        return hint.to_owned();
    }
    let mut tests = vec![format!("- {lyric}"), lyric.to_owned()];
    if let Some(previous) = prev {
        let previous = if previous.phonetic_hint.trim().is_empty() {
            previous.lyric.trim()
        } else {
            previous.phonetic_hint.trim()
        };
        if let Some(vowel) = vowel_of_last(previous) {
            tests = vec![
                format!("{vowel} {lyric}"),
                format!("* {lyric}"),
                lyric.to_owned(),
                format!("- {lyric}"),
            ];
        }
    }
    tests
        .into_iter()
        .find(|test| has_alias(test))
        .unwrap_or_else(|| lyric.to_owned())
}

/// True when the text has Turkish-specific letters; used to keep the Turkish
/// alias path unchanged when the OpenUtau renderer is enabled.
pub fn looks_turkish(text: &str) -> bool {
    text.chars().any(|ch| matches!(ch, 'ç' | 'ğ' | 'ı' | 'İ' | 'ö' | 'ş' | 'ü' | 'Ç' | 'Ğ' | 'Ö' | 'Ş' | 'Ü'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn romaji_to_kana_table_covers_common_mora() {
        for (romaji, kana) in [
            ("a", "あ"), ("ka", "か"), ("shi", "し"), ("chi", "ち"), ("tsu", "つ"), ("fu", "ふ"),
            ("ji", "じ"), ("n", "ん"), ("kya", "きゃ"), ("sha", "しゃ"), ("cha", "ちゃ"),
            ("ja", "じゃ"), ("gya", "ぎゃ"), ("ryo", "りょ"),
        ] {
            assert_eq!(romaji_to_kana(romaji).as_deref(), Some(kana), "{romaji}");
        }
        assert_eq!(romaji_line_to_kana("konnichiwa").as_deref(), Some("こんにちわ"));
        assert_eq!(romaji_line_to_kana("gakkou").as_deref(), Some("がっこう"));
        assert_eq!(romaji_line_to_kana("shi").as_deref(), Some("し"));
        for (romaji, kana) in [
            ("la", "ら"),
            ("li", "り"),
            ("lu", "る"),
            ("le", "れ"),
            ("lo", "ろ"),
            ("ra", "ら"),
            ("ri", "り"),
            ("ru", "る"),
            ("re", "れ"),
            ("ro", "ろ"),
        ] {
            assert_eq!(romaji_to_kana(romaji).as_deref(), Some(kana), "{romaji}");
        }
    }

    #[test]
    fn japanese_phonemizer_tables_match_openutau_rules() {
        assert_eq!(vowel_of("か"), Some("a"));
        assert_eq!(vowel_of("し"), Some("i"));
        assert_eq!(vowel_of_last("きょ"), Some("o"));
        assert_eq!(vowel_of("ん"), Some("n"));
        assert_eq!(vowel_of("ン"), Some("N"));
        assert_eq!(vowel_of_last("きゃ"), Some("a"));
        assert_eq!(vowel_of_last("きょう"), Some("u"));
        assert_eq!(consonant_of("きゃ"), Some("ky"));
        assert_eq!(consonant_of("つぁ"), Some("ts"));
        assert_eq!(substitute("ky"), Some("k"));
        assert_eq!(substitute("ch"), Some("t"));
        assert!(is_plain_vowel("ん"));
        assert!(is_non_vowel("ky"));
    }

    #[test]
    fn cvvc_phonemizer_inserts_vc_and_prefers_base_aliases() {
        let has_alias = |alias: &str| matches!(alias, "- か" | "か" | "a k" | "* か" | "* き");
        let first = ja_cvvc_phonemes(
            JaNote { lyric: "か", phonetic_hint: "" },
            None,
            Some(JaNote { lyric: "き", phonetic_hint: "" }),
            &has_alias,
        );
        assert_eq!(first.first().map(|p| p.phoneme.as_str()), Some("- か"));
        assert_eq!(first.get(1).map(|p| p.phoneme.as_str()), Some("a k"));
        assert!(first.get(1).is_some_and(|p| p.is_vc));

        let previous = JaNote { lyric: "あ", phonetic_hint: "" };
        let test = ja_cvvc_phonemes(
            JaNote { lyric: "あ", phonetic_hint: "" },
            Some(previous),
            None,
            &|alias| alias == "* あ" || alias == "a あ",
        );
        assert_eq!(test.first().map(|p| p.phoneme.as_str()), Some("a あ"));

        let vcv = ja_vcv_alias(
            JaNote { lyric: "き", phonetic_hint: "" },
            Some(previous),
            &|alias| alias == "a き",
        );
        assert_eq!(vcv, "a き");
    }

    #[test]
    fn candidate_lookup_and_turkish_guard() {
        let candidates = alias_candidates("か", "", None, Some("き"));
        assert!(candidates.contains(&"- か".to_owned()));
        assert!(candidates.contains(&"a k".to_owned()));
        assert!(alias_candidates("", "", None, None).is_empty());
        assert!(looks_turkish("kızım"));
        assert!(looks_turkish("güllü"));
        assert!(!looks_turkish("か"));
        assert!(!looks_turkish("kizim"));
    }
}
