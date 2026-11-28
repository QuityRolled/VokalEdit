use super::MidiNote;
use crate::model::QUARTER;

// Instrument X's import cleanup uses 88,200,000 blicks: one eighth of a beat.
pub const SHORT_SILENCE: i64 = QUARTER / 8;

pub fn needs_cleanup(notes: &[MidiNote]) -> bool {
    let mut ordered: Vec<_> = notes.iter().collect();
    ordered.sort_by_key(|note| (note.onset, note.pitch));
    let mut short_silences = 0;
    for pair in ordered.windows(2) {
        let Some(end) = pair[0].onset.checked_add(pair[0].duration) else {
            return true;
        };
        let gap = pair[1].onset - end;
        if gap < 0 {
            return true;
        }
        if (1..=SHORT_SILENCE).contains(&gap) {
            short_silences += 1;
        }
    }
    short_silences > notes.len() / 10
}

pub fn automatic(notes: &mut [MidiNote]) {
    notes.sort_by_key(|note| (note.onset, note.pitch));
    for index in 0..notes.len().saturating_sub(1) {
        let next_start = notes[index + 1].onset;
        let note = &mut notes[index];
        let Some(end) = note.onset.checked_add(note.duration) else {
            continue;
        };
        // Leave simultaneous chord notes intact. Splitting voices is a separate operation.
        if next_start > note.onset && next_start - end <= SHORT_SILENCE {
            note.duration = next_start - note.onset;
        }
    }
}
