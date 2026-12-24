use super::{ResolvedNote, NoteInput, Phone};
use crate::synthesis::voice::{PreparedTree, Result};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Marker { Syllable, Sustain }

pub fn spelling(lyrics: &str) -> &str {
    lyrics.trim().strip_prefix(['\'', '’']).unwrap_or(lyrics.trim())
}
pub(super) fn marker(lyrics: &str) -> Option<Marker> {
    match spelling(lyrics) {
        "+" | "＋" => Some(Marker::Syllable),
        "-" | "ー" => Some(Marker::Sustain),
        _ => None,
    }
}
pub(super) fn direct(lyrics: &str) -> Option<&str> {
    let word = spelling(lyrics);
    word.strip_prefix('.').or_else(|| {
        (matches!(word, "br" | "cl" | "vf") || numbered_breath(word)).then_some(word)
    })
}
pub(in crate::synthesis::score) fn numbered_breath(word:&str)->bool {
    ["brl", "br"].iter().any(|prefix| word.strip_prefix(prefix)
        .and_then(|tail| tail.as_bytes().first()).is_some_and(|b| matches!(b, b'1'..=b'9')))
}
fn fail(row: &mut ResolvedNote, message: impl Into<String>) {
    row.error = Some(message.into());
    row.kind = 1;
    row.syllables = vec![vec!["sil".into()]];
    row.vietnamese.clear();
}
fn adjacent(notes: &[&NoteInput], rows: &[ResolvedNote], left: usize, right: usize) -> bool {
    notes[left].onset.0.checked_add(notes[left].duration) == Some(notes[right].onset.0)
        && rows[left].language == rows[right].language
}

struct Continuation {
    syllables: Vec<Vec<Phone>>,
    vietnamese: Vec<Option<crate::synthesis::score::vietnamese::Syllable>>,
    alphabet: Option<bool>,
    fallback: bool,
}

fn continuations(row: &mut ResolvedNote, pluses: usize) -> std::collections::VecDeque<Continuation> {
    let count = pluses.min(row.syllables.len().saturating_sub(1));
    let mut pending = std::collections::VecDeque::with_capacity(count);
    // Split backwards so the final note retains every remaining syllable.
    for index in (1..=count).rev() {
        let vietnamese = if index < row.vietnamese.len() {
            row.vietnamese.split_off(index)
        } else {
            Vec::new()
        };
        pending.push_front(Continuation {
            syllables: row.syllables.split_off(index),
            vietnamese,
            alphabet: row.dictionary_alphabet,
            fallback: row.dictionary_fallback,
        });
    }
    pending
}

pub(super) fn distribute(notes: &[&NoteInput], rows: &mut [ResolvedNote], tree: &PreparedTree, frontend: &super::LyricFrontend, default_language: crate::model::Language) -> Result<()> {
    distribute_with(notes, rows, default_language,
        &mut |row| validate(row, tree, frontend),
        &|token, language| {
            let class = match token {
                Phone::Stock(s) => frontend.phone_class(language, s, tree)?,
                Phone::Selected(p) => tree.resolve_phone_alphabet(&p.language, &p.token, p.xsampa)?.source_class,
            };
            Ok(matches!(class, Some("vowel" | "diphthong")))
        })
}

pub(in crate::synthesis::score) type RowCheck<'a> = &'a mut dyn FnMut(&mut ResolvedNote) -> Result<()>;
pub(in crate::synthesis::score) type VowelCheck<'a> = &'a dyn Fn(&Phone, crate::model::Language) -> Result<bool>;

pub(in crate::synthesis::score) fn distribute_with(notes: &[&NoteInput], rows: &mut [ResolvedNote], default_language: crate::model::Language, validate_row: RowCheck, is_vowel: VowelCheck) -> Result<()> {

    let mut pending: std::collections::VecDeque<Continuation> = std::collections::VecDeque::new();
    let mut previous_tail: Option<Vec<Phone>> = None;
    let mut previous_tail_alphabet=None;
    let mut previous_tail_vietnamese = None;
    let mut previous_fallback=false;
    let mut previous_tail_owner:Option<usize>=None;
    let mut connected_word:Option<usize>=None;
    for index in 0..rows.len() {
        let linked = index > 0 && adjacent(notes, rows, index-1, index);
        if !linked { pending.clear(); previous_tail = None; previous_tail_owner=None;previous_tail_alphabet=None; previous_tail_vietnamese = None; connected_word=None; }
        let reattack = notes[index].lyrics.trim().starts_with(['\'', '’']);
        match marker(&notes[index].lyrics) {
            Some(Marker::Syllable) => {
                if let Some(part) = pending.pop_front() {
                    let row = &mut rows[index];
                    row.syllables = part.syllables;
                    row.vietnamese = part.vietnamese;
                    row.dictionary_fallback = part.fallback;
                    row.dictionary_alphabet = part.alphabet;
                    if let Some(xsampa) = part.alphabet {
                        row.xsampa = xsampa;
                    }
                } else if reattack {
                    rows[index].syllables=vec![Vec::new()];rows[index].kind=0;rows[index].error=None;
                } else if linked && connected_word.is_some() {
                    // A "+" with no syllable left continues the connected word
                    // like a sustain, as SynthV Flat does.
                    rows[index].syllables=vec![Vec::new()];rows[index].kind=2;rows[index].error=None;
                } else { fail(&mut rows[index], "The preceding lyrics have no syllable left to distribute"); }
            }
            Some(Marker::Sustain) => {
                if !linked {
                    fail(&mut rows[index],"A sustain note lacks a connected preceding note");

                    rows[index].placeholder_language=Some(default_language);
                }
                else {

                    if reattack && let (Some(owner),Some(tail))=(previous_tail_owner,previous_tail.as_ref())
                        && let Some(last)=rows[owner].syllables.last_mut() {
                            last.truncate(last.len().saturating_sub(tail.len().saturating_sub(1)));
                        }
                    rows[index].syllables = if reattack {
                        vec![previous_tail.clone().unwrap_or_else(||vec!["a".into()])]
                    } else {vec![Vec::new()]};
                    rows[index].kind = if reattack {0} else {2};
                    if reattack {
                        rows[index].vietnamese = previous_tail_vietnamese.into_iter().map(Some).collect();
                        rows[index].dictionary_alphabet=previous_tail_alphabet;
                        rows[index].dictionary_fallback=previous_fallback;
                        if let Some(xsampa)=previous_tail_alphabet {rows[index].xsampa=xsampa;}
                    }
                    rows[index].error = None;
                }
            }
            None => {
                if reattack && spelling(&notes[index].lyrics).is_empty() {
                    rows[index].syllables=vec![Vec::new()];rows[index].kind=0;rows[index].error=None;
                }
                let mut end = index+1;
                while end < rows.len() && adjacent(notes, rows, end-1, end)
                    && marker(&notes[end].lyrics).is_some() { end+=1; }
                let pluses = (index+1..end).filter(|&i| marker(&notes[i].lyrics)==Some(Marker::Syllable)).count();
                if pluses > 0 {
                    super::codas::allocate_tail(&mut rows[index].syllables, pluses);
                }

                pending = continuations(&mut rows[index], pluses);
            }
        }
        if reattack && rows[index].kind == 0
            && let Some(first) = rows[index].syllables.first_mut() { first.insert(0,"cl".into()); }
        if rows[index].kind != 2 && rows[index].error.is_none() {
            validate_row(&mut rows[index])?;
            if rows[index].error.is_some() {previous_tail=None;previous_tail_owner=None;previous_tail_alphabet=None;previous_tail_vietnamese=None;pending.clear();}
            else {
                let phones:Vec<_>=rows[index].syllables.iter().flatten().cloned().collect();
                let language=rows[index].language;
                for (i,token) in phones.iter().enumerate() {
                    if is_vowel(token,language)? {
                        previous_tail=Some(phones[i..].to_vec());
                        previous_tail_alphabet=rows[index].dictionary_alphabet;
                        previous_tail_vietnamese=rows[index].vietnamese.last().copied().flatten();
                        previous_fallback=rows[index].dictionary_fallback;
                        previous_tail_owner=Some(index);
                    }
                }
            }
        }
        if rows[index].kind == 2 {
        } else if rows[index].kind == 0 && rows[index].error.is_none() && !rows[index].syllables.iter().all(Vec::is_empty) {
            connected_word = Some(index);
        } else if rows[index].error.is_some() || rows[index].kind == 1 {
            connected_word = None;
        }
    }
    Ok(())
}

pub(super) fn validate(row:&mut ResolvedNote,tree:&PreparedTree,frontend:&super::LyricFrontend)->Result<()> {
    if row.kind==2 || row.error.is_some() {return Ok(());}
    for token in row.syllables.iter().flatten() {
        let Phone::Stock(token)=token else {continue};
        if frontend.converting() {frontend.phone_class(row.language,token,tree)?;continue;}
        if frontend.resolve_token(row.language,token,tree)?.used_silence_fallback {
            if frontend.unmapped_phone_class(row.language,token)?.is_some() {

                continue;
            }

            if row.syllables.len()==1 && row.syllables[0].len()==1 && numbered_breath(token) {
                row.kind=1;return Ok(());
            }
            let error=format!("Unsupported phoneme: {token}");fail(row,error);return Ok(());
        }
    }
    if row.syllables.iter().all(Vec::is_empty) {fail(row,"Lyrics contain no synthesizable phonemes");}
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Extra;
    use crate::synthesis::plan::{LocalBlick, NoteInput};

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
    fn row(language: crate::model::Language, syllables: &[&[&str]]) -> ResolvedNote {
        ResolvedNote {
            language,
            placeholder_language: None,
            syllables: syllables.iter().map(|s| s.iter().map(|t| Phone::Stock((*t).into())).collect()).collect(),
            vietnamese: Vec::new(),
            kind: 0,
            xsampa: false,
            dictionary_alphabet: None,
            dictionary_fallback: false,
            error: None,
        }
    }

    #[test]
    fn leftover_plus_after_single_syllable_word_sustains() {
        let notes = vec![
            note(1, 0, 480, "always"),
            note(2, 480, 240, "-"),
            note(3, 720, 240, "+"),
            note(4, 960, 480, "meant"),
        ];
        let refs: Vec<&NoteInput> = notes.iter().collect();
        let mut rows = vec![
            row(crate::model::Language::English, &[&["ao", "l", "w", "ey", "z"]]),
            row(crate::model::Language::English, &[&["sil"]]),
            row(crate::model::Language::English, &[&["sil"]]),
            row(crate::model::Language::English, &[&["m", "eh", "n", "t"]]),
        ];
        distribute_with(&refs, &mut rows, crate::model::Language::English, &mut |_| Ok(()), &|_, _| Ok(false)).unwrap();
        assert_eq!(rows[1].kind, 2);
        assert_eq!(rows[2].error, None);
        assert_ne!(rows[2].kind, 1);
        assert_eq!(rows[2].kind, 2);
        assert!(rows[2].syllables.iter().all(Vec::is_empty));
        assert!(rows[3].error.is_none());
        assert_eq!(rows[3].kind, 0);
    }

    #[test]
    fn plus_without_a_connected_word_still_errors() {
        let notes = vec![
            note(1, 0, 480, "always"),
            note(2, 960, 240, "+"),
        ];
        let refs: Vec<&NoteInput> = notes.iter().collect();
        let mut rows = vec![
            row(crate::model::Language::English, &[&["ao", "l", "w", "ey", "z"]]),
            row(crate::model::Language::English, &[&["sil"]]),
        ];
        distribute_with(&refs, &mut rows, crate::model::Language::English, &mut |_| Ok(()), &|_, _| Ok(false)).unwrap();
        assert_eq!(rows[1].error.as_deref(), Some("The preceding lyrics have no syllable left to distribute"));
        assert_eq!(rows[1].kind, 1);
    }
}
