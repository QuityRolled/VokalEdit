//! Rule-based Vietnamese pronunciation. Standard spelling fully determines
//! the phonemes of a syllable, so no dictionary is needed.
mod orthography;
mod phonology;
mod rhyme;
mod syllable;
mod tokens;

pub(super) use tokens::Realization;
pub(in crate::synthesis::score) use tokens::model_phone;

use crate::{
    model::{VietnameseDialect, VietnameseTone},
    synthesis::voice::{Result, VoiceError},
};

/// Phonemes of each syllable. Spaces and hyphens separate syllables.
pub(super) fn resolve(lyrics: &str, dialect: VietnameseDialect) -> Result<Vec<Vec<String>>> {
    syllables(lyrics)
        .map(|syllable| pronounce(syllable, dialect).map_err(VoiceError::new))
        .collect()
}

/// The tone of each syllable, or `None` when the lyrics are not Vietnamese
/// spelling.
pub(in crate::synthesis::score) fn tones(lyrics: &str) -> Option<Vec<VietnameseTone>> {
    syllables(lyrics)
        .map(|syllable| orthography::decompose(syllable).ok().map(|spelling| spelling.tone))
        .collect()
}

/// Whether each syllable sings a short ă or â before m, n, ng or a glide, or
/// `None` when the lyrics are not Vietnamese spelling.
pub(in crate::synthesis::score) fn short_vowels(lyrics: &str, dialect: VietnameseDialect) -> Option<Vec<bool>> {
    syllables(lyrics)
        .map(|syllable| pronounce(syllable, dialect).ok().map(|phonemes| phonology::short_vowel(&phonemes)))
        .collect()
}

pub(in crate::synthesis::score) fn kh_onsets(lyrics: &str, dialect: VietnameseDialect) -> Option<Vec<bool>> {
    syllables(lyrics).map(|syllable| {
        pronounce(syllable, dialect).ok().map(|phones| {
            phones.first().is_some_and(|phone| phone == "k")
                && phones.get(1).is_some_and(|phone| phone == "h")
        })
    }).collect()
}

pub(in crate::synthesis::score) fn palatal_medials(lyrics: &str, dialect: VietnameseDialect) -> Option<Vec<bool>> {
    syllables(lyrics).map(|syllable| {
        pronounce(syllable, dialect).ok().map(|phones| {
            phones.iter().take(3).map(String::as_str).eq(["n", "j", "w"])
        })
    }).collect()
}

pub(in crate::synthesis::score) fn nuclei(tokens: &[String], vowels: &[usize]) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut start = 0;
    for (index, &vowel) in vowels.iter().enumerate() {
        if index > 0 && vowel == vowels[index - 1] + 1 && rhyme::is_nucleus(&tokens[start..=vowel]) {
            *ends.last_mut().expect("a preceding vowel starts the nucleus") = vowel;
        } else {
            start = vowel;
            ends.push(vowel);
        }
    }
    ends
}

fn syllables(lyrics: &str) -> impl Iterator<Item = &str> {
    lyrics
        .split(|ch: char| ch.is_whitespace() || ch == '-')
        .map(|word| word.trim_matches(|ch: char| !ch.is_alphabetic() && !is_combining_mark(ch)))
        .filter(|syllable| !syllable.is_empty())
}

fn is_combining_mark(ch: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&ch)
}

fn pronounce(text: &str, dialect: VietnameseDialect) -> std::result::Result<Vec<String>, String> {
    let spelling = orthography::decompose(text)?;
    let parts = syllable::split(&spelling.letters)?;
    let rhyme = rhyme::find(&parts.vowels).ok_or_else(|| format!("{text} is not a Vietnamese syllable"))?;
    if rhyme.glide.is_some() && !parts.coda.is_empty() {
        return Err(format!("{text} is not a Vietnamese syllable"));
    }
    Ok(phonology::phonemes(&parts, rhyme, spelling.tone, dialect))
}
