use crate::{
    model::{Language, SungTone, VietnameseDialect},
    synthesis::plan::NoteInput,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::synthesis::score) struct Syllable {
    pub tone: SungTone,
    pub short_vowel: bool,
    pub kh_onset: bool,
    pub palatal_medial: bool,
}

pub(in crate::synthesis::score) fn metadata(
    note: &NoteInput,
    language: Language,
    parts: usize,
) -> Vec<Option<Syllable>> {
    if language != Language::Vietnamese {
        return Vec::new();
    }
    let dialect = VietnameseDialect::of(&note.attributes);
    let Some(tones) = super::super::lyrics::vietnamese::tones(&note.lyrics) else {
        return Vec::new();
    };
    let Some(short) = super::super::lyrics::vietnamese::short_vowels(&note.lyrics, dialect) else {
        return Vec::new();
    };
    let Some(kh) = super::super::lyrics::vietnamese::kh_onsets(&note.lyrics, dialect) else {
        return Vec::new();
    };
    let Some(palatal) = super::super::lyrics::vietnamese::palatal_medials(&note.lyrics, dialect)
    else {
        return Vec::new();
    };
    if tones.len() != parts || short.len() != parts || kh.len() != parts || palatal.len() != parts {
        return Vec::new();
    }
    tones
        .into_iter()
        .zip(short)
        .zip(kh)
        .zip(palatal)
        .map(|(((tone, short_vowel), kh_onset), palatal_medial)| {
            Some(Syllable {
                tone: SungTone { tone, dialect },
                short_vowel,
                kh_onset,
                palatal_medial,
            })
        })
        .collect()
}
