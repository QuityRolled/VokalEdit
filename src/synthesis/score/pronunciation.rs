use super::LyricFrontend;
mod advanced;
mod xsampa;
pub(in crate::synthesis) use xsampa::transcribe as dictionary_transcription;
pub(in crate::synthesis) mod relaxed;
mod hyphens;
mod incremental;
mod codas;
pub(super) use incremental::Cache;
pub(super) mod special;
use crate::{
    model::{Language, PronunciationDictionary, VietnameseDialect},
    synthesis::{
        plan::NoteInput,
        voice::{PreparedTree, Result, VoiceError},
    },
};

fn dictionary_entry<'a>(note: &NoteInput, dictionary: Option<&'a PronunciationDictionary>)
    -> Option<(Language, &'a str, bool)> {
    let word = note.lyrics.trim();
    if !note.phonemes.trim().is_empty() || special::direct(word).is_some() || special::marker(word).is_some() {
        return None;
    }
    let d = dictionary?;
    Some((d.language, d.entries.get(word)?.as_str(), d.xsampa_entries.contains(word)))
}

fn native_note_language(note: &NoteInput, group: Language, frontend: &LyricFrontend,
    dictionary: Option<&PronunciationDictionary>) -> Result<Language> {
    match dictionary_entry(note, dictionary) {
        Some((language, _, _)) => Ok(language),
        None => frontend.note_language(note, group),
    }
}

// A connected marker without an authored language continues the preceding word,
// not the group's default language. Keep explicit note overrides and advanced
// dictionary routes separate; the latter already resolve their own languages.
fn native_languages(notes: &[&NoteInput], group: Language, frontend: &LyricFrontend,
    dictionary: Option<&PronunciationDictionary>, routes: Option<&[Option<&str>]>) -> Vec<Result<Language>> {
    let mut languages = Vec::with_capacity(notes.len());
    for (index, note) in notes.iter().enumerate() {
        let native = routes.is_none_or(|routes| routes[index].is_none());
        let connected = index > 0
            && notes[index - 1].onset.0.checked_add(notes[index - 1].duration) == Some(note.onset.0);
        let inherited = if native && connected && routes.is_none_or(|routes| routes[index - 1].is_none())
            && special::marker(&note.lyrics).is_some()
            && note.attributes.get("languageOverride").is_none_or(|value| value.as_str() == Some("")) {
            languages.last().and_then(|language: &Result<Language>| language.as_ref().ok()).copied().unwrap_or(group)
        } else { group };
        languages.push(native_note_language(note, inherited, frontend, dictionary.filter(|_| native)));
    }
    languages
}

fn automatic(note: &NoteInput, language: Language, frontend: &LyricFrontend, european: bool,tree:&PreparedTree)
    -> Result<Vec<Vec<String>>> {
    // A blank note still contributes its pitch and written duration.
    if note.lyrics.trim().is_empty() {
        return Ok(vec![Vec::new()]);
    }
    if special::marker(&note.lyrics).is_some() {
        return Ok(vec![vec!["sil".into()]]);
    }
    let regional = match language {
        Language::Vietnamese => VietnameseDialect::of(&note.attributes) == VietnameseDialect::Southern,
        _ => european,
    };
    frontend.resolve_for_model(language, special::spelling(&note.lyrics), regional,tree).map_err(|error| {
            VoiceError::new(format!("Note {} · {}: {error}", note.id, language.label()))
        })
}

#[derive(Clone,Debug,PartialEq)]
pub(super) enum Phone { Stock(String), Selected(Box<super::ScorePhone>) }
impl From<&str> for Phone { fn from(s:&str)->Self { Self::Stock(s.into()) } }

#[derive(Clone,Debug,PartialEq)]
pub(super) struct ResolvedNote<T=Phone> {
    pub language: Language,
    pub placeholder_language: Option<Language>,
    pub syllables: Vec<Vec<T>>,
    pub vietnamese: Vec<Option<super::vietnamese::Syllable>>,
    pub kind: u32,
    pub xsampa: bool,
    pub dictionary_alphabet:Option<bool>,
    pub dictionary_fallback: bool,
    pub error: Option<String>,
    pub notices: Vec<String>,
    pub turkish: bool,
}
impl ResolvedNote<String> {
    fn new(language: Language, result: Result<Vec<Vec<String>>>) -> Self {
        match result {
            Ok(syllables) => Self {language, placeholder_language: None, syllables, vietnamese: Vec::new(), kind: 0, xsampa:false,dictionary_alphabet:None, dictionary_fallback:false, error: None, notices: Vec::new(), turkish: false},
            Err(error) => Self {language, placeholder_language: None, syllables: vec![vec!["sil".into()]], vietnamese: Vec::new(), kind: 1, xsampa:false,dictionary_alphabet:None, dictionary_fallback:false, error: Some(error.to_string()), notices: Vec::new(), turkish: false},
        }
    }
}

impl<T> ResolvedNote<T> {
    fn map<U>(self,mut map:impl FnMut(T)->U)->ResolvedNote<U> {
        ResolvedNote {language:self.language,placeholder_language:self.placeholder_language,
            syllables:self.syllables.into_iter().map(|v|v.into_iter().map(&mut map).collect()).collect(),
            vietnamese:self.vietnamese,
            kind:self.kind,xsampa:self.xsampa,dictionary_alphabet:self.dictionary_alphabet,dictionary_fallback:self.dictionary_fallback,error:self.error,
            notices:self.notices,turkish:self.turkish}
    }
}

/// Target language for a Turkish marker note: a contiguous marker inherits
/// the preceding row's target language; otherwise use the fallback target.
pub(in crate::synthesis::score) fn turkish_marker_target<T>(notes: &[&NoteInput], output: &[ResolvedNote<T>], index: usize, fallback: Language) -> Language {
    let contiguous = index > 0
        && notes[index-1].onset.0.checked_add(notes[index-1].duration) == Some(notes[index].onset.0);
    if contiguous && let Some(row) = output.get(index - 1) {
        return row.language;
    }
    fallback
}
fn finish<T>(note: &NoteInput, syllables: Vec<Vec<T>>) -> Vec<Vec<T>> {
    if note
        .attributes
        .get("evenSyllableDuration")
        .and_then(serde_json::Value::as_bool)
        == Some(false)
    {
        vec![syllables.into_iter().flatten().collect()]
    } else {
        syllables
    }
}

pub(super) fn resolve_owner(notes: &[&NoteInput], inherited: Language,
    input: &crate::synthesis::plan::OwnerInput, frontend: &LyricFrontend,
    tree: &PreparedTree, family: crate::synthesis::voice::VoiceFamily)
    -> Result<Vec<ResolvedNote>> {
    let mut migrated_input = std::borrow::Cow::Borrowed(input);
    if frontend.supports_xsampa() && input.voice.dictionary.as_ref().is_some_and(|dictionary| !dictionary.legacy_entries.is_empty()) {
        let updated = migrated_input.to_mut();
        let dictionary = updated.voice.dictionary.as_mut().expect("legacy dictionary exists");
        for word in &dictionary.legacy_entries {
            if let Some(phones) = std::sync::Arc::make_mut(&mut dictionary.entries).get_mut(word) {
                *phones = frontend.upgrade_legacy_phonemes(dictionary.language, phones)?;
                std::sync::Arc::make_mut(&mut dictionary.xsampa_entries).remove(word);
            }
        }
        dictionary.legacy_entries.clear();
    }
    let input = migrated_input.as_ref();
    let mut normalized = notes.iter().map(|note| (*note).clone()).collect::<Vec<_>>();
    for note in &mut normalized {
        if family == crate::synthesis::voice::VoiceFamily::Sv1
            && note.lyrics.trim().is_empty()
            && note.phonemes.trim().is_empty()
        {
            note.lyrics = ".sil".into();
        }
        if !note.phonemes.is_empty() && note.extensions.get("rynthvLegacyPhonemes")
            .and_then(serde_json::Value::as_str) == Some(note.phonemes.as_str())
            && frontend.supports_xsampa()
        {
            let language = frontend.note_language(note, inherited)?;
            note.phonemes = frontend.upgrade_legacy_phonemes(language, &note.phonemes)?;
            note.attributes.insert("phoneset".into(), "system".into());
        }
    }
    let notes = normalized.iter().collect::<Vec<_>>();
    let has_turkish = notes.iter().any(|note| {
        frontend.note_language(note, inherited).is_ok_and(|language| language == Language::Turkish)
    });
    if frontend.incremental && !has_turkish && input.voice.dictionary.as_ref().is_none_or(|d| d.target_model().is_none())
        && notes.iter().all(|n| input.voice.advanced_language(&n.attributes).is_none()) {
        incremental::resolve(&notes,inherited,input,frontend,tree,family)
    } else {resolve_uncached(&notes,inherited,input,frontend,tree,family)}
}

fn resolve_uncached(notes: &[&NoteInput], inherited: Language,
    input: &crate::synthesis::plan::OwnerInput, frontend: &LyricFrontend,
    tree: &PreparedTree, family: crate::synthesis::voice::VoiceFamily)
    -> Result<Vec<ResolvedNote>> {
    let setting = |key, default| match input.voice.voice_property(key).and_then(serde_json::Value::as_str) {
        Some("true") => true, Some("false") => false, _ => default,
    };
    let enabled = setting("relaxedPronunciation", inherited == Language::English)
        && matches!(family, crate::synthesis::voice::VoiceFamily::Sv1 | crate::synthesis::voice::VoiceFamily::Sv2);
    let european = setting("europeanPronunciation", false);
    let requested = super::options::language(input, frontend.default_language())?;
    let native_dictionary = input.voice.native_dictionary(requested);
    let routes = notes.iter().map(|n| input.voice.advanced_language(&n.attributes)).collect::<Vec<_>>();
    let resolved_languages = native_languages(notes, requested, frontend, native_dictionary, Some(&routes));
    let mut languages:Vec<_>=resolved_languages.iter().map(|language|language.as_ref().copied().unwrap_or(inherited)).collect();
    let mut plan = advanced::plan(notes, &mut languages, &routes, input, frontend, tree, family, european);
    link_marker_languages(notes, &mut languages);
    let mut joined = Vec::with_capacity(notes.len());
    let mut begin = 0;
    while begin < notes.len() {
        let mut end = begin + 1;
        while end < notes.len() && routes[end] == routes[begin] && plan[end].row.is_none() && plan[begin].row.is_none() {
            end += 1;
        }
        joined.extend(hyphens::join(&notes[begin..end], &languages[begin..end]));
        begin = end;
    }
    let notes=joined.iter().collect::<Vec<_>>();
    let note_dictionary = |index: usize| if plan[index].manual { input.voice.dictionary.as_ref() }
        else { native_dictionary.filter(|_| routes[index].is_none()) };
    let mut output = Vec::with_capacity(notes.len());
    let mut start = 0;
    while start < notes.len() {
        let language = languages[start];
        if plan[start].row.is_some() {
            output.push(ResolvedNote::new(language, Ok(Vec::new())));
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < notes.len() && languages[end] == language && routes[end] == routes[start] && plan[end].row.is_none()
            && notes[end-1].onset.0.checked_add(notes[end-1].duration) == Some(notes[end].onset.0) {
            end += 1;
        }
        let block = &notes[start..end];
        if enabled && language == Language::English {
            let automatic = block.iter().map(|note| {
                if let Some(phones) = special::direct(&note.lyrics) {
                    split_syllables(phones, language, tree, frontend, note.attributes.get("phoneset").and_then(serde_json::Value::as_str)==Some("xsampa"))
                } else { automatic(note, language, frontend, european,tree) }
            }).collect::<Vec<_>>();
            let mut words = block.iter().zip(&automatic).map(|(note, syllables)| relaxed::Word {
                lyrics: note.lyrics.trim().to_lowercase(),
                beats: note.duration as f64 / crate::model::QUARTER as f64,
                syllables: syllables.as_ref().cloned().unwrap_or_else(|_| vec![vec!["sil".into()]]),
            }).collect::<Vec<_>>();
            relaxed::apply(&mut words, tree,frontend)?;
            for ((_note, word), original) in block.iter().zip(words).zip(automatic) {
                let syllables = original.map(|_| word.syllables);
                output.push(ResolvedNote::new(language, syllables));
            }
        } else if language == Language::Turkish {
            for (offset, note) in block.iter().enumerate() {
                let index = start + offset;
                if special::marker(&note.lyrics).is_some() {
                    let target = turkish_marker_target(&notes, &output, index, frontend.turkish_target());
                    let mut row = ResolvedNote::new(target, Ok(vec![vec!["sil".into()]]));
                    row.turkish = true;
                    output.push(row);
                } else if let Some(phones) = special::direct(&note.lyrics) {
                    let target = frontend.turkish_target();
                    let result = split_syllables(phones, target, tree, frontend,
                        note.attributes.get("phoneset").and_then(serde_json::Value::as_str)==Some("xsampa"));
                    let mut row = ResolvedNote::new(target, result);
                    row.turkish = true;
                    output.push(row);
                } else {
                    match frontend.resolve_turkish_for_model(&note.lyrics) {
                        Ok((target, syllables, notices)) => {
                            let mut row = ResolvedNote::new(target, Ok(syllables));
                            row.notices = notices;
                            row.turkish = true;
                            output.push(row);
                        }
                        Err(error) => {
                            let target = frontend.turkish_target();
                            let mut row = ResolvedNote::new(target, Err(VoiceError::new(format!(
                                "Note {} · Turkish: {error}", note.id
                            ))));
                            row.turkish = true;
                            output.push(row);
                        }
                    }
                }
            }
        } else {
            for note in block {

                let result = match special::direct(&note.lyrics) {
                    Some(phones) => split_syllables(phones, language, tree, frontend, note.attributes.get("phoneset").and_then(serde_json::Value::as_str)==Some("xsampa")),
                    None => automatic(note, language, frontend, european,tree),
                };
                output.push(ResolvedNote::new(language, result));
            }
            if matches!(language,Language::French|Language::Portuguese) {

                let indexes:Vec<_>=(start..end).filter(|&i|output[i].error.is_none()
                    && special::marker(&notes[i].lyrics).is_none()
                    && special::direct(&notes[i].lyrics).is_none()).collect();
                let lyrics:Vec<_>=indexes.iter().map(|&i|notes[i].lyrics.as_str()).collect();
                let mut words:Vec<_>=indexes.iter().map(|&i|output[i].syllables.clone()).collect();
                frontend.link_european_words(language,&lyrics,&mut words)?;
                for (index,syllables) in indexes.into_iter().zip(words) {output[index].syllables=syllables;}
            }
        }
        if language == Language::Mandarin {
            let eligible = |index: usize| {
                notes[index].phonemes.trim().is_empty()
                    && dictionary_entry(notes[index], note_dictionary(index)).is_none()
                    && notes[index]
                        .attributes
                        .get("phoneset")
                        .and_then(serde_json::Value::as_str)
                        != Some("xsampa")
                    && LyricFrontend::contextual_mandarin(&notes[index].lyrics)
            };
            let longest = frontend.mandarin_longest_word()?.max(1);
            let mut first = start;
            while first < end {
                if !eligible(first) {
                    first += 1;
                    continue;
                }
                let mut stop = first + 1;
                while stop < end && eligible(stop) {
                    stop += 1;
                }
                let mut cursor = first;
                while cursor < stop {
                    let max_len = (stop - cursor).min(longest);
                    let mut matched = false;
                    for len in (2..=max_len).rev() {
                        let phrase: String = notes[cursor..cursor + len]
                            .iter()
                            .map(|note| note.lyrics.trim())
                            .collect();
                        if let Some(syllables) = frontend.mandarin_word_for_model(&phrase, tree)?
                            && syllables.len() == len
                        {
                            for (offset, syllable) in syllables.into_iter().enumerate() {
                                output[cursor + offset] =
                                    ResolvedNote::new(language, Ok(vec![syllable]));
                            }
                            cursor += len;
                            matched = true;
                            break;
                        }
                    }
                    if !matched {
                        cursor += 1;
                    }
                }
                first = stop;
            }
        }
        if language == Language::Korean {
            let eligible = |index: usize| notes[index].phonemes.trim().is_empty()
                && dictionary_entry(notes[index], note_dictionary(index)).is_none()
                && LyricFrontend::contextual_korean(&notes[index].lyrics);
            let mut first = start;
            while first < end {
                if !eligible(first) { first += 1; continue }
                let mut stop = first + 1;
                while stop < end && eligible(stop) { stop += 1; }
                let lyrics = notes[first..stop].iter().map(|note| note.lyrics.as_str()).collect::<Vec<_>>();
                match frontend.korean_group(&lyrics) {
                    Ok(words) => for (index, syllables) in (first..stop).zip(words) {
                        output[index] = ResolvedNote::new(language, Ok(syllables));
                    },
                    Err(error) => for output_value in output.iter_mut().take(stop).skip(first) {
                        (*output_value) = ResolvedNote::new(language, Err(error.clone()));
                    },
                }
                first = stop;
            }
        }
        start = end;
    }
    for (i,(row,note)) in output.iter_mut().zip(&notes).enumerate() {
        if plan[i].row.is_some() { continue; }
        if row.error.is_none() && special::direct(&note.lyrics).is_none() {
            let normalized=row.syllables.iter().map(|syllable|syllable.iter().map(|token| {
                frontend.model_token(row.language,token,tree)
            }).collect::<Result<Vec<_>>>()).collect::<Result<Vec<_>>>();
            match normalized {
                Ok(syllables) => row.syllables = syllables,
                Err(error) => {
                    let language = row.language;
                    let notices = std::mem::take(&mut row.notices);
                    let turkish = row.turkish;
                    *row = ResolvedNote::new(language, Err(error));
                    row.notices = notices;
                    row.turkish = turkish;
                }
            }
        }
        row.xsampa=frontend.xsampa(note.attributes.get("phoneset").and_then(serde_json::Value::as_str)==Some("xsampa"));
        let dictionary = if plan[i].manual { input.voice.dictionary.as_ref() }
            else { native_dictionary.filter(|_| routes[i].is_none()) };
        if let Some((language, phones, xsampa)) = dictionary_entry(note, dictionary) {
            let xsampa=frontend.xsampa(xsampa);
            *row=ResolvedNote::new(language,split_syllables(phones,language,tree,frontend,xsampa));
            row.xsampa=xsampa;
            row.dictionary_alphabet=Some(xsampa);
        }
        if row.error.is_none() {
            row.vietnamese = super::vietnamese::metadata(note, row.language, row.syllables.len());
        }
    }
    let mut output = output.into_iter().zip(&mut plan).map(|(row, p)| {
        p.row.take().unwrap_or_else(|| {
            let mut row = row.map(Phone::Stock);
            row.dictionary_fallback = p.fallback;
            row
        })
    }).collect::<Vec<_>>();
    // Explicit phonemes participate in marker distribution, so their actual
    // nuclei and language are available to following continuation notes.
    let mut automatic_tails = std::collections::BTreeMap::new();
    for (index, (note, row)) in notes.iter().zip(&mut output).enumerate() {
        if !note.phonemes.trim().is_empty() {
            let metadata = row.vietnamese.clone();
            let xsampa=frontend.xsampa(note.attributes.get("phoneset").and_then(serde_json::Value::as_str)==Some("xsampa"));
            let turkish = languages[index] == Language::Turkish;
            let mut notices = Vec::new();
            let authored = if turkish && !xsampa {
                match frontend.map_turkish_manual(note.phonemes.trim()) {
                    Ok((phones, mapped)) => {
                        notices = mapped;
                        ResolvedNote::new(row.language,split_syllables(&phones,row.language,tree,frontend,false))
                    }
                    Err(error) => ResolvedNote::new(row.language, Err(error)),
                }
            } else {
                ResolvedNote::new(row.language,split_syllables(&note.phonemes,row.language,tree,frontend,xsampa))
            };
            let mut authored = authored.map(Phone::Stock);
            authored.turkish = turkish;
            authored.notices = notices;
            let automatic = std::mem::replace(row, authored);
            if automatic.error.is_none() && special::marker(&note.lyrics).is_none() && row.syllables.len() == 1 {
                automatic_tails.insert(index, automatic);
            }
            row.xsampa=xsampa;
            row.vietnamese = if metadata.len() == row.syllables.len() {
                metadata
            } else {
                super::vietnamese::metadata(note, row.language, row.syllables.len())
            };
            special::validate(row,tree,frontend)?;
        }
    }
    special::distribute(&notes, &mut output, &mut automatic_tails, tree, frontend, frontend.default_language())?;
    for (((note, row),language), route) in notes.iter().zip(&mut output).zip(resolved_languages).zip(routes) {
        if route.is_none() && row.dictionary_alphabet.is_none() && let Err(error)=language {*row=ResolvedNote::new(inherited,Err(error)).map(Phone::Stock);}
        row.syllables = finish(note, std::mem::take(&mut row.syllables));
        if row.vietnamese.len() != row.syllables.len() {
            row.vietnamese.clear();
        }
    }
    Ok(output)
}

/// A connected lyric marker belongs to the word before it: it uses that
/// word's language even when the track default or a note language differs.
pub(in crate::synthesis::score) fn link_marker_languages(notes: &[&NoteInput], languages: &mut [Language]) {
    for index in 1..notes.len() {
        if special::marker(&notes[index].lyrics).is_some()
            && notes[index-1].onset.0.checked_add(notes[index-1].duration) == Some(notes[index].onset.0)
        {
            languages[index] = languages[index-1];
        }
    }
}

fn split_syllables(
    phones: &str, language: Language, tree: &PreparedTree,
    frontend: &LyricFrontend, xsampa: bool,
) -> Result<Vec<Vec<String>>> {
    let xsampa=frontend.xsampa(xsampa);
    let tokens: Vec<String> = phones.split_whitespace().map(str::to_owned).collect();
    let normalize = |token: &str| frontend.input_token(language,token,xsampa,tree);
    let model_tokens=tokens.iter().map(|token|normalize(token)).collect::<Result<Vec<_>>>()?;
    let classes=model_tokens.iter().map(|token|frontend.phone_class(language,token,tree))
        .collect::<Result<Vec<_>>>()?;
    // Partition in the user's alphabet. Model aliases can spell a different sound.
    let nuclei=classes.iter().enumerate().filter_map(|(i,class)|
        matches!(class,Some("vowel"|"diphthong")).then_some(i)).collect::<Vec<_>>();
    let nuclei = if language == Language::Vietnamese {
        let written = model_tokens.iter().map(|token| frontend.display_token(language, token, false, tree))
            .collect::<Result<Vec<_>>>()?;
        super::lyrics::vietnamese::nuclei(&written, &nuclei)
    } else {
        nuclei
    };
    let parts=if language==Language::English {
        super::lyrics::english::split(tokens,&classes)
    } else if language == Language::Spanish {
        super::lyrics::spanish::split_written(&tokens, &nuclei, &frontend.catalog, xsampa)
    } else if !xsampa && matches!(language,Language::French|Language::German|Language::Portuguese|Language::Italian) {
        super::lyrics::european::split(tokens,&nuclei,language)
    } else {
        let mut parts=Vec::new();let mut start=0;
        for &end in nuclei.iter().take(nuclei.len().saturating_sub(1)) {
            parts.push(tokens[start..=end].to_vec());start=end+1;
        }
        parts.push(tokens[start..].to_vec());parts
    };
    parts.into_iter().map(|part|part.iter().map(|token|normalize(token)).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Extra;
    use crate::synthesis::plan::{GlobalBlick, LocalBlick, NoteInput, OwnerInput, TempoMapping, TempoPoint, VoiceInput};
    use crate::synthesis::score::ExplicitScore;
    use crate::synthesis::voice::{PreparedTree, VoiceFamily};
    use std::{fs, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

    const PHONES: &[(&str, &str)] = &[
        ("aa","vowel"),("ae","vowel"),("ah","vowel"),("ao","vowel"),("aw","diphthong"),("ax","vowel"),
        ("ay","diphthong"),("b","stop"),("ch","affricate"),("d","stop"),("dh","fricative"),("eh","vowel"),
        ("er","vowel"),("ey","diphthong"),("f","fricative"),("g","stop"),("hh","fricative"),("ih","vowel"),
        ("iy","vowel"),("jh","affricate"),("k","stop"),("l","liquid"),("ll","coda"),("m","nasal"),
        ("n","nasal"),("ng","nasal"),("ow","diphthong"),("oy","diphthong"),("p","stop"),("r","liquid"),
        ("s","fricative"),("sh","fricative"),("t","stop"),("th","fricative"),("uh","vowel"),("uw","vowel"),
        ("v","fricative"),("w","semivowel"),("y","semivowel"),("z","fricative"),("zh","fricative"),
        ("cl","stop"),("sil","silence"),
    ];

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let path = std::env::temp_dir().join(format!("rynthvx-pron-{tag}-{}-{unique}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    fn catalog(dir: &std::path::Path) {
        let mut tsv = String::from("Language\tPhoneme (System)\tPhoneme (XSAMPA)\tSys. Category\n");
        for (symbol, category) in PHONES {
            let xsampa = match *symbol { "aa" => "A:", "hh" => "h", _ => symbol };
            tsv.push_str(&format!("Common\t{symbol}\t{xsampa}\t{category}\n"));
        }
        fs::write(dir.join("phoneme-table.tsv"), tsv).unwrap();
        fs::write(dir.join("cmudict-07b.txt"), concat!(
            "ALWAYS  AO1 L W EY2 Z\n",
            "TODAY  T AH0 D EY1\n",
            "WINDOW  W IH1 N D OW0\n",
            "HEART  HH AA1 R T\n",
            "WORLD  W ER1 L D\n",
            "DO  D UW1\n",
            "SEE  S IY1\n",
            "MEANT  M EH1 N T\n",
        )).unwrap();
    }

    fn frontend(dir: &std::path::Path, default: &str, supported: &[&str]) -> LyricFrontend {
        let supported: Vec<String> = supported.iter().map(|value| (*value).to_owned()).collect();
        let mut frontend = LyricFrontend::new(dir, default, &supported).unwrap();
        frontend.incremental = true;
        frontend
    }

    fn test_tree() -> PreparedTree {
        let phones: Vec<(&str, &str)> = PHONES.iter().copied().filter(|(symbol, _)| *symbol != "ll").collect();
        PreparedTree::test_phone_tree(&[("english-phones", &phones), ("japanese-phones", &phones)], &phones)
    }

    fn blick(t: i64) -> i64 { t.saturating_mul(crate::model::QUARTER / 480) }

    fn note(id: u64, onset: i64, duration: i64, lyrics: &str) -> NoteInput {
        NoteInput {
            id, onset: LocalBlick(blick(onset)), duration: blick(duration), pitch: 60, lyrics: lyrics.into(),
            phonemes: String::new(), musical_type: "singing".into(),
            attributes: Extra::new(), extensions: Extra::new(),
        }
    }

    fn english_note(note: NoteInput) -> NoteInput {
        let mut note = note;
        note.attributes.insert("languageOverride".into(), "english".into());
        note
    }

    fn owner(notes: Vec<NoteInput>) -> OwnerInput {
        OwnerInput {
            experiments: Default::default(),
            group_id: "test".into(),
            content_offset: GlobalBlick(0),
            visible_begin: GlobalBlick(0),
            visible_end: None,
            section_bounds: None,
            pitch_offset: 0,
            notes,
            automation: Default::default(),
            pitch_controls: Vec::new(),
            system_pitch_delta: None,
            group_options: Extra::new(),
            voice: VoiceInput {
                auto_pronunciation_adjustments: false,
                track_default_is_self: true,
                model_source_identity: None,
                database: serde_json::json!({}),
                instance_options: Extra::new(),
                track_default_database: serde_json::json!({}),
                track_default_options: Extra::new(),
                track_options: Extra::new(),
                dictionary: None,
            },
            tempo: TempoMapping {
                origin_seconds: 0.0,
                points: vec![TempoPoint { position: GlobalBlick(0), bpm: 120.0 }],
                extensions: Extra::new(),
                event_extensions: Vec::new(),
            },
            sample_rate: 44_100,
            output_options: Extra::new(),
            project_options: Extra::new(),
        }
    }

    fn resolve(input: &OwnerInput, inherited: Language, frontend: &LyricFrontend, tree: &PreparedTree) -> Vec<ResolvedNote> {
        let refs: Vec<&NoteInput> = input.notes.iter().collect();
        resolve_owner(&refs, inherited, input, frontend, tree, VoiceFamily::Sv2).unwrap()
    }

    fn tokens(syllables: &[Vec<Phone>]) -> Vec<Vec<String>> {
        syllables.iter().map(|syllable| syllable.iter().map(|phone| match phone {
            Phone::Stock(token) => token.clone(),
            Phone::Selected(phone) => phone.token.clone(),
        }).collect()).collect()
    }

    fn assert_syllables(actual: &[Vec<Phone>], expected: &[&[&str]]) {
        let actual = tokens(actual);
        let expected: Vec<Vec<String>> = expected.iter()
            .map(|syllable| syllable.iter().map(|token| (*token).to_owned()).collect())
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn always_dash_plus_splits_after_vowel_through_real_path() {
        let dir = TempDir::new("always");
        catalog(&dir.0);
        let frontend = frontend(&dir.0, "japanese", &["japanese", "english"]);
        let tree = test_tree();
        let input = owner(vec![
            english_note(note(1, 0, 480, "always")),
            note(2, 480, 240, "-"),
            note(3, 720, 240, "+"),
        ]);
        let rows = resolve(&input, Language::Japanese, &frontend, &tree);
        assert_eq!(rows[0].kind, 0);
        assert_eq!(rows[0].error, None);
        assert_syllables(&rows[0].syllables, &[&["ao"]]);
        assert_eq!(rows[1].kind, 2);
        assert_eq!(rows[1].error, None);
        assert_eq!(rows[2].kind, 0);
        assert_eq!(rows[2].error, None);
        assert_syllables(&rows[2].syllables, &[&["l", "w", "ey", "z"]]);
    }

    #[test]
    fn english_always_dash_plus_meant_has_no_error() {
        let dir = TempDir::new("always-meant");
        catalog(&dir.0);
        let frontend = frontend(&dir.0, "english", &["english"]);
        let tree = test_tree();
        let input = owner(vec![
            note(1, 0, 480, "always"),
            note(2, 480, 240, "-"),
            note(3, 720, 240, "+"),
            note(4, 960, 480, "meant"),
        ]);
        let rows = resolve(&input, Language::English, &frontend, &tree);
        assert_eq!(rows[0].kind, 0);
        assert_eq!(rows[0].error, None);
        assert_eq!(rows[1].kind, 2);
        assert_eq!(rows[1].error, None);
        assert_ne!(rows[2].kind, 1);
        assert_eq!(rows[2].error, None);
        assert_eq!(rows[3].kind, 0);
        assert_eq!(rows[3].error, None);
        let plus_phones: Vec<String> = rows[2].syllables.iter().flatten().map(|phone| match phone {
            Phone::Stock(token) => token.clone(),
            Phone::Selected(phone) => phone.token.clone(),
        }).collect();
        assert!(!plus_phones.is_empty(), "the plus note must keep synthesizable phones");
    }

    #[test]
    fn english_single_syllable_through_dash_plus_sustains() {
        let dir = TempDir::new("see-meant");
        catalog(&dir.0);
        let frontend = frontend(&dir.0, "english", &["english"]);
        let tree = test_tree();
        let input = owner(vec![
            note(1, 0, 480, "see"),
            note(2, 480, 240, "-"),
            note(3, 720, 240, "+"),
            note(4, 960, 480, "meant"),
        ]);
        let rows = resolve(&input, Language::English, &frontend, &tree);
        assert_eq!(rows[0].kind, 0);
        assert_eq!(rows[0].error, None);
        assert_eq!(rows[1].kind, 2);
        assert_eq!(rows[1].error, None);
        assert_eq!(rows[2].kind, 2);
        assert_eq!(rows[2].error, None);
        assert!(rows[2].syllables.iter().all(Vec::is_empty));
        assert_eq!(rows[3].kind, 0);
        assert_eq!(rows[3].error, None);
        assert_syllables(&rows[0].syllables, &[&["s", "iy"]]);
    }

    #[test]
    fn closed_last_syllables_split_at_their_own_vowel() {
        let dir = TempDir::new("closed");
        catalog(&dir.0);
        let frontend = frontend(&dir.0, "english", &["english"]);
        let tree = test_tree();
        for (lyric, word, tail) in [
            ("heart", &["hh", "aa"][..], &["r", "t"][..]),
            ("world", &["w", "er"][..], &["l", "d"][..]),
        ] {
            let input = owner(vec![note(1, 0, 480, lyric), note(2, 480, 480, "+")]);
            let rows = resolve(&input, Language::English, &frontend, &tree);
            assert_eq!(rows[0].kind, 0, "{lyric}");
            assert_eq!(rows[0].error, None, "{lyric}");
            assert_syllables(&rows[0].syllables, &[word]);
            assert_eq!(rows[1].kind, 0, "{lyric}");
            assert_eq!(rows[1].error, None, "{lyric}");
            assert_syllables(&rows[1].syllables, &[tail]);
        }
        for (lyric, word, rest) in [
            ("today", &["t", "ax"][..], &["d", "ey"][..]),
            ("window", &["w", "ih", "n"][..], &["d", "ow"][..]),
        ] {
            let input = owner(vec![note(1, 0, 480, lyric), note(2, 480, 480, "+")]);
            let rows = resolve(&input, Language::English, &frontend, &tree);
            assert_eq!(rows[0].kind, 0, "{lyric}");
            assert_eq!(rows[0].error, None, "{lyric}");
            assert_syllables(&rows[0].syllables, &[word]);
            assert_eq!(rows[1].kind, 0, "{lyric}");
            assert_eq!(rows[1].error, None, "{lyric}");
            assert_syllables(&rows[1].syllables, &[rest]);
        }
    }

    #[test]
    fn open_syllable_plus_sustains_without_error() {
        let dir = TempDir::new("open");
        catalog(&dir.0);
        let frontend = frontend(&dir.0, "english", &["english"]);
        let tree = test_tree();
        for (lyric, word) in [("see", &["s", "iy"][..]), ("do", &["d", "uw"][..])] {
            let input = owner(vec![note(1, 0, 480, lyric), note(2, 480, 480, "+")]);
            let rows = resolve(&input, Language::English, &frontend, &tree);
            assert_eq!(rows[0].kind, 0, "{lyric}");
            assert_eq!(rows[0].error, None, "{lyric}");
            assert_syllables(&rows[0].syllables, &[word]);
            assert_eq!(rows[1].kind, 2, "{lyric}");
            assert_eq!(rows[1].error, None, "{lyric}");
            assert!(rows[1].syllables.iter().all(Vec::is_empty), "{lyric}");
        }
        let input = owner(vec![note(1, 0, 480, "see"), note(2, 480, 480, "+"), note(3, 960, 480, "+")]);
        let rows = resolve(&input, Language::English, &frontend, &tree);
        assert_syllables(&rows[0].syllables, &[&["s", "iy"]]);
        for row in &rows[1..] {
            assert_eq!(row.kind, 2);
            assert_eq!(row.error, None);
            assert!(row.syllables.iter().all(Vec::is_empty));
        }
    }

    #[test]
    fn phoneme_override_and_xsampa_split_at_vowel() {
        let dir = TempDir::new("override");
        catalog(&dir.0);
        let frontend = frontend(&dir.0, "english", &["english"]);
        let tree = test_tree();
        let mut system = note(1, 0, 480, "heart");
        system.phonemes = "hh aa r t".into();
        let input = owner(vec![system, note(2, 480, 480, "+")]);
        let rows = resolve(&input, Language::English, &frontend, &tree);
        assert_eq!(rows[0].kind, 0);
        assert_eq!(rows[0].error, None);
        assert_syllables(&rows[0].syllables, &[&["hh", "aa"]]);
        assert_eq!(rows[1].kind, 0);
        assert_eq!(rows[1].error, None);
        assert_syllables(&rows[1].syllables, &[&["r", "t"]]);

        let mut xsampa = note(1, 0, 480, "heart");
        xsampa.phonemes = "h A: r t".into();
        xsampa.attributes.insert("phoneset".into(), "xsampa".into());
        let input = owner(vec![xsampa, note(2, 480, 480, "+")]);
        let rows = resolve(&input, Language::English, &frontend, &tree);
        assert_eq!(rows[0].kind, 0);
        assert_eq!(rows[0].error, None);
        assert_syllables(&rows[0].syllables, &[&["hh", "aa"]]);
        assert_eq!(rows[1].kind, 0);
        assert_eq!(rows[1].error, None);
        assert_syllables(&rows[1].syllables, &[&["r", "t"]]);

        for (phones, xsampa) in [("hh aa r t", false), ("h A: r t", true)] {
            let dictionary = crate::model::PronunciationDictionary {
                language: Language::English,
                model: None,
                target_model: None,
                apply_suggested_singing: false,
                readings: Default::default(),
                entries: std::sync::Arc::new(std::collections::BTreeMap::from([("heart".to_owned(), phones.to_owned())])),
                xsampa_entries: std::sync::Arc::new(if xsampa {
                    std::collections::BTreeSet::from(["heart".to_owned()])
                } else {
                    std::collections::BTreeSet::new()
                }),
                legacy_entries: Default::default(),
            };
            let mut input = owner(vec![note(1, 0, 480, "heart"), note(2, 480, 480, "+")]);
            input.voice.dictionary = Some(dictionary);
            let rows = resolve(&input, Language::English, &frontend, &tree);
            assert_eq!(rows[0].kind, 0, "{phones}");
            assert_eq!(rows[0].error, None, "{phones}");
            assert_syllables(&rows[0].syllables, &[&["hh", "aa"]]);
            assert_eq!(rows[1].kind, 0, "{phones}");
            assert_eq!(rows[1].error, None, "{phones}");
            assert_syllables(&rows[1].syllables, &[&["r", "t"]]);
        }
    }

    #[test]
    fn manual_phoneme_sustain_links_to_previous_note() {
        let dir = TempDir::new("manual-sustain");
        catalog(&dir.0);
        let mut frontend = frontend(&dir.0, "japanese", &["japanese", "english"]);
        frontend.incremental = false;
        let tree = test_tree();
        let mut word = english_note(note(1, 0, 480, "always"));
        word.phonemes = "ao".into();
        let sustain = note(2, 480, 480, "-");
        let mut plus = english_note(note(3, 960, 240, "+"));
        plus.phonemes = "l w ey z".into();
        let input = owner(vec![word, sustain, plus]);
        let rows = resolve(&input, Language::Japanese, &frontend, &tree);
        assert_eq!(rows[0].kind, 0);
        assert_eq!(rows[0].error, None);
        assert_syllables(&rows[0].syllables, &[&["ao"]]);
        assert_eq!(rows[1].kind, 2);
        assert_eq!(rows[1].error, None);
        assert!(rows[1].syllables.iter().all(Vec::is_empty));
        assert_eq!(rows[2].kind, 0);
        assert_eq!(rows[2].error, None);
        assert_syllables(&rows[2].syllables, &[&["l", "w", "ey", "z"]]);

        let score = ExplicitScore::from_owner(&input, &frontend, &tree, VoiceFamily::Sv2).unwrap();
        assert_eq!(score.notes.iter().map(|note| note.kind).collect::<Vec<_>>(), vec![0, 2, 0]);
        assert!(score.notes.iter().all(|note| note.note_error.is_none()));
        let phrase = score.prepare(&tree, VoiceFamily::Sv2, frontend.default_language_key()).unwrap();
        let sustain_index = phrase.notes.iter().position(|note| note.kind == 2)
            .expect("the sustain note must not be dropped");
        assert!(sustain_index > 0 && sustain_index + 1 < phrase.notes.len());
        assert!(phrase.notes[sustain_index].phones.is_empty());
        assert!(!phrase.notes[sustain_index - 1].phones.is_empty());
        assert!(!phrase.notes[sustain_index + 1].phones.is_empty());
        let owner = sustain_index - 1;
        assert!(!phrase.records[owner].phones.is_empty());
        assert_eq!(phrase.records[owner].linked_durations_seconds.len(), 1);
        assert!(phrase.records[owner].linked_durations_seconds[0] > 0.0);
        assert!(!phrase.records[sustain_index + 1].phones.is_empty());
    }
}
