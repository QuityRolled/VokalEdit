use crate::model::Language;

/// The voice phone that sings a Vietnamese phoneme, spelled for each phoneme
/// catalogue format: SV2 system symbols (`phoneme-table.tsv`) and the original
/// per-language phone tables (`<language>-<alphabet>-phones.txt`).
#[derive(Clone, Copy, Debug)]
pub struct PhoneSource {
    pub system: (Language, &'static str),
    pub original: (Language, &'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct VietnamesePhoneme {
    /// RynthV system symbol, written in the phoneme field.
    pub symbol: &'static str,
    /// X-SAMPA spelling, written when the note uses X-SAMPA.
    pub xsampa: &'static str,
    pub category: &'static str,
    pub example: &'static str,
    pub source: PhoneSource,
    /// Optional source-language conditioning for a Vietnamese phone.
    pub accent: Option<Language>,
}

impl VietnamesePhoneme {
    const fn with_accent(self, language: Language) -> Self {
        Self { accent: Some(language), ..self }
    }
}

use Language::{Cantonese, English, Japanese, Mandarin, Spanish};

const fn phoneme(
    symbol: &'static str,
    xsampa: &'static str,
    category: &'static str,
    example: &'static str,
    system: (Language, &'static str),
    original: (Language, &'static str),
) -> VietnamesePhoneme {
    VietnamesePhoneme { symbol, xsampa, category, example, source: PhoneSource { system, original }, accent: None }
}

/// Every Vietnamese phoneme of both dialects. Each source is the closest phone
/// that the six languages shared by all SV2 voices provide. Older voices merge
/// some sources (h and x, z and zr); the earlier, more frequent phoneme then
/// names the shared phone.
pub const VIETNAMESE_PHONEMES: [VietnamesePhoneme; 45] = [
    phoneme("b", "b_<", "stop", "ba", (Spanish, "b"), (Spanish, "b")),
    phoneme("d", "d_<", "stop", "đi", (Spanish, "d"), (Spanish, "d")).with_accent(Spanish),
    phoneme("t", "t", "stop", "ta", (Cantonese, "d"), (Cantonese, "t")),
    phoneme("th", "t_h", "stop", "tha", (Cantonese, "t"), (Cantonese, "th")),
    phoneme("k", "k", "stop", "ca", (Cantonese, "g"), (Cantonese, "k")),
    phoneme("p", "p", "stop", "pin", (Cantonese, "b"), (Cantonese, "p")),
    phoneme("c", "c", "affricate", "cha", (Mandarin, "j"), (Mandarin, "ts\\")),
    phoneme("tr", "t`", "affricate", "tre", (Mandarin, "zh"), (Mandarin, "ts`")),
    phoneme("f", "f", "fricative", "pha", (Cantonese, "f"), (Cantonese, "f")),
    phoneme("v", "v", "fricative", "va", (English, "v"), (English, "v")).with_accent(English),
    phoneme("s", "s", "fricative", "xa", (Cantonese, "s"), (Cantonese, "s")),
    phoneme("sr", "s`", "fricative", "sa", (Mandarin, "sh"), (Mandarin, "s`")),
    phoneme("z", "z", "fricative", "da", (English, "z"), (English, "z")).with_accent(English),
    phoneme("zr", "z`", "fricative", "ra", (Mandarin, "r"), (Mandarin, "z`")),
    phoneme("h", "h", "fricative", "ha", (Cantonese, "h"), (Cantonese, "h")),
    phoneme("x", "x", "fricative", "kha", (Japanese, "hy"), (Japanese, "hy")),
    phoneme("G", "G", "fricative", "ga", (Spanish, "G"), (Spanish, "g")),
    phoneme("m", "m", "nasal", "ma", (Cantonese, "m"), (Cantonese, "m")),
    phoneme("n", "n", "nasal", "na", (Cantonese, "n"), (Cantonese, "n")),
    phoneme("nh", "J", "nasal", "nha", (Japanese, "ny"), (Japanese, "ny")).with_accent(Spanish),
    phoneme("ng", "N", "nasal", "nga", (Cantonese, "ng"), (Cantonese, "N")),
    phoneme("l", "l", "liquid", "la", (Cantonese, "l"), (Cantonese, "l")),
    phoneme("w", "w", "semivowel", "hoa", (Cantonese, "w"), (Cantonese, "w")),
    phoneme("j", "j", "semivowel", "da", (Cantonese, "j"), (Cantonese, "j")),
    phoneme("i", "i", "vowel", "đi", (Cantonese, "ii"), (Cantonese, "i")),
    phoneme("e", "e", "vowel", "bê", (Cantonese, "e"), (Cantonese, "e")),
    phoneme("E", "E", "vowel", "be", (English, "ae"), (English, "ae")),
    phoneme("aa", "a:", "vowel", "ba", (Cantonese, "aa"), (Cantonese, "a")),
    phoneme("a", "a", "vowel", "băn", (Cantonese, "a"), (Cantonese, "6")),
    phoneme("@", "@", "vowel", "cân", (Mandarin, "e/"), (Mandarin, "@")),
    phoneme("7", "7:", "vowel", "bơ", (Mandarin, "e"), (Mandarin, "7")),
    // Korean eu shares the "ong" vowel on AI 2 voices; the apical vowel of
    // Mandarin ci is the nearest unrounded high vowel they sing.
    phoneme("M", "1", "vowel", "tư", (Mandarin, "iz"), (Mandarin, "i\\")),
    phoneme("u", "u", "vowel", "thu", (Cantonese, "uu"), (Cantonese, "u")),
    phoneme("o", "o", "vowel", "cô", (Cantonese, "o"), (Cantonese, "o")),
    phoneme("O", "O", "vowel", "co", (English, "ao"), (English, "ao")),
    phoneme("ie", "i@", "diphthong", "tiên", (Mandarin, "ie"), (Mandarin, "ie")),
    phoneme("uo", "u@", "diphthong", "muốn", (Mandarin, "ue/"), (Mandarin, "u@")),
    phoneme("-m", ":m", "coda", "cam", (Cantonese, "-m"), (Cantonese, ":m")),
    phoneme("-n", ":n", "coda", "can", (Cantonese, "-n"), (Cantonese, ":n")),
    phoneme("-ng", ":N", "coda", "cang", (Cantonese, "-ng"), (Cantonese, ":N")),
    phoneme("-p", "p_}", "coda", "cáp", (Cantonese, "-p"), (Cantonese, ":p_}")),
    phoneme("-t", "t_}", "coda", "cát", (Cantonese, "-t"), (Cantonese, ":t_}")),
    phoneme("-k", "k_}", "coda", "các", (Cantonese, "-k"), (Cantonese, ":k_}")),
    phoneme("-i", ":i", "coda", "cai", (Cantonese, "-i"), (Cantonese, ":i")),
    phoneme("-u", ":u", "coda", "cao", (Cantonese, "-u"), (Cantonese, ":u")),
];

pub fn vietnamese_phoneme(symbol: &str) -> Option<&'static VietnamesePhoneme> {
    VIETNAMESE_PHONEMES.iter().find(|phoneme| phoneme.symbol == symbol)
}
