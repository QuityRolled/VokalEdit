//! SV2 holds notes across rests shorter than 250 ms before phoneme allocation,
//! while keeping rests longer than 100 ms visible to the pitch predictor.

use std::ops::Range;

use super::ScoreNote;
use crate::synthesis::voice::{Result, VoiceError};

const F0_SHORT_REST_MIN_SECONDS: f64 = 0.105;

#[derive(Clone, Debug)]
pub(crate) struct FoldedRest {
    pub note_range: Range<usize>,
    pub duration_seconds: f64,
}

pub(super) fn fold_short_rests(notes: &mut Vec<ScoreNote>) -> Result<Vec<FoldedRest>> {
    let mut folded_for_f0 = Vec::new();
    let mut index = 1;
    while index + 1 < notes.len() {
        let gap = &notes[index];
        let previous = &notes[index - 1];
        let following = &notes[index + 1];
        if gap.kind != 1
            || gap.parts != 1
            || gap.phones.len() != 1
            || gap.phones[0].token != "sil"
            || !gap.duration_seconds.is_finite()
            || gap.duration_seconds <= 0.0
            || gap.duration_seconds >= 0.250 - 1e-9
            || !matches!(previous.kind, 0 | 2)
            || !matches!(following.kind, 0 | 2)
        {
            index += 1;
            continue;
        }
        let seconds = gap.duration_seconds;
        let parts = previous.parts as usize;
        let start = index
            .checked_sub(parts)
            .filter(|_| parts > 0)
            .ok_or_else(|| VoiceError::new("Invalid syllable parts before a short rest"))?;
        if notes[start..index].iter().enumerate().any(|(part, note)| {
            note.source_note_id != previous.source_note_id
                || note.kind != previous.kind
                || note.parts != previous.parts
                || note.part_index as usize != part
                || note.duration_seconds != previous.duration_seconds
        }) {
            return Err(VoiceError::new(
                "Inconsistent syllable parts before a short rest",
            ));
        }
        // Each syllable stores the whole physical note's duration. Increasing
        // all parts extends the note once after their equal-time division.
        for note in &mut notes[start..index] {
            note.duration_seconds += seconds;
        }
        notes.remove(index);
        if seconds >= F0_SHORT_REST_MIN_SECONDS {
            folded_for_f0.push(FoldedRest {
                note_range: start..index,
                duration_seconds: seconds,
            });
        }
    }
    Ok(folded_for_f0)
}
