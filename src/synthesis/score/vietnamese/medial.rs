use std::collections::BTreeSet;

use crate::synthesis::{
    score::{FRAME_SECONDS, PreparedPhrase},
    stages::duration::DurationResult,
};

const ONSET_SECONDS: f64 = 0.20;

pub(super) fn apply(phrase: &PreparedPhrase, duration: &mut DurationResult) {
    let notes: BTreeSet<_> = phrase
        .provider_source
        .iter()
        .filter(|note| note.palatal_medial)
        .filter_map(|note| note.source_note_id)
        .collect();
    if notes.is_empty() {
        return;
    }
    for index in 1..duration.durations.len().saturating_sub(2) {
        let preceding = &duration.durations[index - 1];
        let onset = &duration.durations[index..index + 3];
        let record = preceding.record_index;
        if onset.iter().any(|phone| phone.record_index != record) {
            continue;
        }
        let sources: Vec<_> = onset
            .iter()
            .map(|phone| phrase.phone_sources[record][phone.phone_index])
            .collect();
        let Some(source) = sources[0] else { continue };
        if !notes.contains(&source.note_id)
            || sources
                .iter()
                .any(|candidate| candidate.map(|value| value.note_id) != Some(source.note_id))
            || !onset
                .iter()
                .map(|phone| {
                    phrase.records[record].phones[phone.phone_index]
                        .token
                        .as_str()
                })
                .eq(["n", "j", "w"])
        {
            continue;
        }
        let manual = duration.durations[index - 1..index + 3]
            .iter()
            .any(|phone| {
                phrase.phone_sources[record][phone.phone_index]
                    .and_then(|source| phrase.phoneme_controls.get(&source))
                    .is_some_and(|control| control.onset_seconds.is_some())
            });
        if manual {
            continue;
        }
        let available = preceding.frames + onset.iter().map(|phone| phone.frames).sum::<usize>();
        let target = ((ONSET_SECONDS / FRAME_SECONDS).round() as usize).min(available);
        let nasal = (target as f64 * 0.30).round() as usize;
        let palatal = (target as f64 * 0.45).round() as usize;
        let rounded = target.saturating_sub(nasal + palatal);
        // Borrow from the preceding held sound or rest. The vowel onset and
        // total record duration stay fixed; the j has time to become audible.
        for (offset, frames) in [available - target, nasal, palatal, rounded]
            .into_iter()
            .enumerate()
        {
            let phone = &mut duration.durations[index - 1 + offset];
            phone.frames = frames;
            phone.duration_seconds = frames as f64 * FRAME_SECONDS;
        }
    }
}
