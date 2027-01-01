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
        && (rows[left].language == rows[right].language || marker(&notes[right].lyrics).is_some())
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

pub(super) fn distribute(notes: &[&NoteInput], rows: &mut [ResolvedNote],
    automatic_tails: &mut std::collections::BTreeMap<usize, ResolvedNote>, tree: &PreparedTree,
    frontend: &super::LyricFrontend, default_language: crate::model::Language) -> Result<()> {
    distribute_with_tails(notes, rows, Some(automatic_tails), default_language,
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

#[allow(dead_code)]
pub(in crate::synthesis::score) fn distribute_with(notes: &[&NoteInput], rows: &mut [ResolvedNote], default_language: crate::model::Language, validate_row: RowCheck, is_vowel: VowelCheck) -> Result<()> {
    distribute_with_tails(notes, rows, None, default_language, validate_row, is_vowel)
}

#[allow(unused_assignments)]
fn distribute_with_tails(notes: &[&NoteInput], rows: &mut [ResolvedNote],
    mut automatic_tails: Option<&mut std::collections::BTreeMap<usize, ResolvedNote>>,
    default_language: crate::model::Language, validate_row: RowCheck, is_vowel: VowelCheck) -> Result<()> {

    let mut pending: std::collections::VecDeque<Continuation> = std::collections::VecDeque::new();
    let mut previous_tail: Option<Vec<Phone>> = None;
    let mut previous_tail_alphabet=None;
    let mut previous_tail_vietnamese = None;
    let mut previous_fallback=false;
    let mut previous_tail_owner:Option<usize>=None;
    let mut connected_word:Option<usize>=None;
    let mut word_owner:Option<usize>=None;
    let mut split_eligible=false;
    let mut tail_split=false;
    for index in 0..rows.len() {
        let contiguous = index > 0 && notes[index-1].onset.0.checked_add(notes[index-1].duration) == Some(notes[index].onset.0);
        let marker_note = marker(&notes[index].lyrics).is_some();
        let linked = contiguous && (rows[index-1].language == rows[index].language || marker_note);
        if !linked { pending.clear(); previous_tail = None; previous_tail_owner=None;previous_tail_alphabet=None; previous_tail_vietnamese = None; connected_word=None; word_owner=None; split_eligible=false; tail_split=false; }
        else if marker_note && rows[index].language != rows[index-1].language {
            rows[index].language = rows[index-1].language;
        }
        let reattack = notes[index].lyrics.trim().starts_with(['\'', '’']);
        let manual = !notes[index].phonemes.trim().is_empty();
        // An explicit + replaces its allotted syllable (if any); explicit -
        // is a normal phoneme row, rather than an automatic sustain.
        match marker(&notes[index].lyrics) {
            Some(Marker::Syllable) => {
                if manual {
                    pending.pop_front();
                } else if let Some(part) = pending.pop_front() {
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
                    let owner = connected_word.expect("checked connected word");
                    let mut split_done = false;
                    if !tail_split && split_eligible && word_owner == Some(owner) {
                        let language = rows[owner].language;
                        let last = rows[owner].syllables.last().cloned().unwrap_or_default();
                        let mut nucleus = None;
                        for (position, token) in last.iter().enumerate() {
                            if is_vowel(token, language)? { nucleus = Some(position); break; }
                        }
                        if let Some(position) = nucleus
                            && position + 1 < last.len() {
                            let tail = last[position + 1..].to_vec();
                            let (earlier, later) = rows.split_at_mut(index);
                            let owner_row = &mut earlier[owner];
                            if let Some(owner_last) = owner_row.syllables.last_mut() {
                                owner_last.truncate(position + 1);
                            }
                            let current = &mut later[0];
                            current.language = owner_row.language;
                            current.syllables = vec![tail];
                            current.vietnamese.clear();
                            current.kind = 0;
                            current.error = None;
                            current.xsampa = owner_row.xsampa;
                            current.dictionary_alphabet = owner_row.dictionary_alphabet;
                            current.dictionary_fallback = owner_row.dictionary_fallback;
                            split_done = true;
                            tail_split = true;
                            let phones: Vec<_> = owner_row.syllables.iter().flatten().cloned().collect();
                            let owner_language = owner_row.language;
                            for (at, token) in phones.iter().enumerate() {
                                if is_vowel(token, owner_language)? {
                                    previous_tail = Some(phones[at..].to_vec());
                                    previous_tail_alphabet = owner_row.dictionary_alphabet;
                                    previous_tail_vietnamese = owner_row.vietnamese.last().copied().flatten();
                                    previous_fallback = owner_row.dictionary_fallback;
                                    previous_tail_owner = Some(owner);
                                }
                            }
                        }
                    }
                    if !split_done {
                        // Open syllable (or a word whose whole syllables were
                        // already distributed): the "+" sustains like before.
                        rows[index].syllables=vec![Vec::new()];rows[index].kind=2;rows[index].error=None;
                        if split_eligible && word_owner == Some(owner) { tail_split = true; }
                    }
                } else { fail(&mut rows[index], "The preceding lyrics have no syllable left to distribute"); }
            }
            Some(Marker::Sustain) => {
                if manual {
                    // Keep the explicitly authored row intact.
                } else if !linked {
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
                word_owner = None;
                split_eligible = false;
                tail_split = false;
                if !manual && reattack && spelling(&notes[index].lyrics).is_empty() {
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
                split_eligible = pending.is_empty();
                // A one-syllable override can edit only the current note of
                // an already split word. Preserve that word's automatic
                // trailing syllables when the override has none to distribute.
                if pluses > 0 && pending.is_empty() && rows[index].error.is_none()
                    && let Some(mut automatic) = automatic_tails.as_mut().and_then(|tails| tails.remove(&index)) {
                    super::codas::allocate_tail(&mut automatic.syllables, pluses);
                    pending = continuations(&mut automatic, pluses);
                }
            }
        }
        if !manual && reattack && rows[index].kind == 0
            && let Some(first) = rows[index].syllables.first_mut() { first.insert(0,"cl".into()); }
        if rows[index].kind != 2 && rows[index].error.is_none() {
            if !manual && notes[index].lyrics.trim().is_empty() {
                pending.clear();
                continue;
            }
            validate_row(&mut rows[index])?;
            if rows[index].error.is_some() {previous_tail=None;previous_tail_owner=None;previous_tail_alphabet=None;previous_tail_vietnamese=None;pending.clear();word_owner=None;split_eligible=false;tail_split=false;}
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
                if marker(&notes[index].lyrics).is_none() {
                    word_owner = Some(index);
                }
            }
        }
        if rows[index].kind == 2 {
        } else if rows[index].kind == 0 && rows[index].error.is_none() && !rows[index].syllables.iter().all(Vec::is_empty) {
            connected_word = Some(index);
        } else if rows[index].error.is_some() || rows[index].kind == 1 {
            connected_word = None; word_owner=None; split_eligible=false; tail_split=false;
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
            notices: Vec::new(),
            turkish: false,
        }
    }

    #[test]
    fn leftover_plus_after_open_syllable_sustains() {
        let notes = vec![
            note(1, 0, 480, "see"),
            note(2, 480, 240, "-"),
            note(3, 720, 240, "+"),
            note(4, 960, 480, "meant"),
        ];
        let refs: Vec<&NoteInput> = notes.iter().collect();
        let mut rows = vec![
            row(crate::model::Language::English, &[&["s", "iy"]]),
            row(crate::model::Language::English, &[&["sil"]]),
            row(crate::model::Language::English, &[&["sil"]]),
            row(crate::model::Language::English, &[&["m", "eh", "n", "t"]]),
        ];
        let is_vowel = |token: &Phone, _: crate::model::Language| Ok(matches!(token, Phone::Stock(value) if matches!(value.as_str(), "aa" | "iy" | "ey" | "eh")));
        distribute_with(&refs, &mut rows, crate::model::Language::English, &mut |_| Ok(()), &is_vowel).unwrap();
        assert_eq!(rows[1].kind, 2);
        assert_eq!(rows[2].error, None);
        assert_ne!(rows[2].kind, 1);
        assert_eq!(rows[2].kind, 2);
        assert!(rows[2].syllables.iter().all(Vec::is_empty));
        assert!(rows[3].error.is_none());
        assert_eq!(rows[3].kind, 0);
        assert_eq!(rows[0].syllables, vec![vec![Phone::Stock("s".into()), Phone::Stock("iy".into())]]);
    }

    #[test]
    fn leftover_plus_splits_closed_last_syllable_at_vowel() {
        let notes = vec![
            note(1, 0, 480, "heart"),
            note(2, 480, 240, "+"),
            note(3, 720, 240, "+"),
        ];
        let refs: Vec<&NoteInput> = notes.iter().collect();
        let mut rows = vec![
            row(crate::model::Language::English, &[&["hh", "aa", "r", "t"]]),
            row(crate::model::Language::English, &[&["sil"]]),
            row(crate::model::Language::English, &[&["sil"]]),
        ];
        let is_vowel = |token: &Phone, _: crate::model::Language| Ok(matches!(token, Phone::Stock(value) if value.as_str() == "aa"));
        distribute_with(&refs, &mut rows, crate::model::Language::English, &mut |_| Ok(()), &is_vowel).unwrap();
        assert_eq!(rows[0].syllables, vec![vec![Phone::Stock("hh".into()), Phone::Stock("aa".into())]]);
        assert_eq!(rows[1].kind, 0);
        assert_eq!(rows[1].error, None);
        assert_eq!(rows[1].syllables, vec![vec![Phone::Stock("r".into()), Phone::Stock("t".into())]]);
        assert_eq!(rows[2].kind, 2);
        assert_eq!(rows[2].error, None);
        assert!(rows[2].syllables.iter().all(Vec::is_empty));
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
