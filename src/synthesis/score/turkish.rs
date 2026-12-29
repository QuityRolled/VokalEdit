//! Turkish timing in a Japanese or other bank. Short words spend most of a
//! note on consonants when the duration model follows its native phonology,
//! so the vowel starts late. For Turkish notes, consonants keep less than half
//! of the note and the vowel receives the freed time.
use crate::synthesis::{
    score::{FRAME_SECONDS, PreparedPhrase},
    stages::duration::DurationResult,
    voice::{PreparedTree, Result},
};

/// Apply Turkish timing to every Turkish note in the phrase.
pub(crate) fn apply_timing(
    phrase: &PreparedPhrase,
    duration: &mut DurationResult,
    tree: &PreparedTree,
) -> Result<()> {
    let source = &phrase.provider_source;
    for (record, note) in source.iter().enumerate() {
        if !note.turkish || note.kind != 0 {
            continue;
        }
        let Some(note_id) = note.source_note_id else {
            continue;
        };
        let own: Vec<usize> = duration
            .durations
            .iter()
            .enumerate()
            .filter(|(_, phone)| phone.record_index == record)
            .filter(|(_, phone)| {
                phrase
                    .phone_sources
                    .get(record)
                    .and_then(|sources| sources.get(phone.phone_index))
                    .copied()
                    .flatten()
                    .is_some_and(|source| source.note_id == note_id)
            })
            .map(|(index, _)| index)
            .collect();
        if own.is_empty() {
            continue;
        }
        // Manual phoneme timing overrides the Turkish timing.
        let manual = own.iter().any(|&index| {
            let phone = &duration.durations[index];
            phrase.phone_sources[record][phone.phone_index]
                .and_then(|source| phrase.phoneme_controls.get(&source))
                .is_some_and(|control| control.onset_seconds.is_some())
        });
        if manual {
            continue;
        }
        let mut vowels = Vec::with_capacity(own.len());
        for &index in &own {
            let phone = &duration.durations[index];
            let token = &phrase.records[record].phones[phone.phone_index];
            let resolved =
                tree.resolve_phone_alphabet(&token.language, &token.token, token.xsampa)?;
            vowels.push(matches!(resolved.source_class, Some("vowel" | "diphthong")));
        }
        balance(duration, &own, &vowels);
    }
    Ok(())
}

/// Keep consonant time below half of the note and give the rest to vowels.
/// Returns true when any phone duration changed.
pub(crate) fn balance(
    duration: &mut DurationResult,
    indices: &[usize],
    vowels: &[bool],
) -> bool {
    if indices.len() != vowels.len() || indices.is_empty() {
        return false;
    }
    let total: usize = indices
        .iter()
        .map(|&index| duration.durations[index].frames)
        .sum();
    if total < 2 {
        return false;
    }
    let consonants: Vec<usize> = indices
        .iter()
        .zip(vowels)
        .filter_map(|(&index, &vowel)| (!vowel).then_some(index))
        .collect();
    let nuclei: Vec<usize> = indices
        .iter()
        .zip(vowels)
        .filter_map(|(&index, &vowel)| vowel.then_some(index))
        .collect();
    if consonants.is_empty() || nuclei.is_empty() {
        return false;
    }
    let consonant_total: usize = consonants
        .iter()
        .map(|&index| duration.durations[index].frames)
        .sum();
    // Strictly less than half of the note belongs to consonants.
    let budget = ((total.saturating_sub(1)) / 2).min(consonant_total);
    if consonant_total <= budget {
        return false;
    }
    if budget < consonants.len() {
        return false;
    }
    let original: Vec<usize> = consonants
        .iter()
        .map(|&index| duration.durations[index].frames)
        .collect();
    let mut next: Vec<usize> = original
        .iter()
        .map(|&frames| {
            let share = frames * budget / consonant_total;
            share.max(1)
        })
        .collect();
    let mut assigned: usize = next.iter().sum();
    while assigned > budget {
        let Some(position) = next
            .iter()
            .enumerate()
            .filter(|(_, frames)| **frames > 1)
            .max_by_key(|(position, frames)| (**frames, *position))
            .map(|(position, _)| position)
        else {
            break;
        };
        next[position] -= 1;
        assigned -= 1;
    }
    while assigned < budget {
        let position = original
            .iter()
            .enumerate()
            .max_by_key(|(position, frames)| (**frames, *position))
            .map(|(position, _)| position)
            .unwrap_or(0);
        next[position] += 1;
        assigned += 1;
    }
    let freed = consonant_total - budget;
    let nucleus_total: usize = nuclei
        .iter()
        .map(|&index| duration.durations[index].frames)
        .sum();
    let mut added = vec![0_usize; nuclei.len()];
    let mut distributed = 0;
    for (position, &index) in nuclei.iter().enumerate() {
        let extra = if position + 1 == nuclei.len() {
            freed - distributed
        } else {
            duration.durations[index].frames * freed / nucleus_total.max(1)
        };
        added[position] = extra;
        distributed += extra;
    }

    let mut changed = false;
    for ((&index, &frames), &old) in consonants.iter().zip(&next).zip(&original) {
        if frames != old {
            set(duration, index, frames);
            changed = true;
        }
    }
    for (&index, extra) in nuclei.iter().zip(added) {
        if extra > 0 {
            let frames = duration.durations[index].frames + extra;
            set(duration, index, frames);
            changed = true;
        }
    }
    changed
}

fn set(duration: &mut DurationResult, index: usize, frames: usize) {
    duration.durations[index].frames = frames;
    duration.durations[index].duration_seconds = frames as f64 * FRAME_SECONDS;
}
