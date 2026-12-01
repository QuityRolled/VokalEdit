//! Restore rests on the phoneme clock, including vowels spanning sustain notes.
mod rests;

use crate::synthesis::{
    score::{FRAME_SECONDS, PreparedPhrase},
    stages::duration::{DurationPrediction, DurationResult, ExplicitPhone, PhoneDuration},
    voice::{Result, VoiceError},
};

pub(super) fn restore(phrase: &mut PreparedPhrase, duration: &mut DurationResult) -> Result<()> {
    if phrase.f0_short_rests.is_empty() {
        return Ok(());
    }
    // Make room for a folded rest by proportionally shrinking every phone
    // of the host record rather than cutting silence solely from the vowel.
    let first = rests::locate(phrase, duration)?;
    scale_hosts(duration, &first.intervals);
    let windows = rests::locate(phrase, duration)?;
    let old_records = phrase.records.clone();
    let old_sources = phrase.phone_sources.clone();
    let old_durations = std::mem::take(&mut duration.durations);
    let old_prediction = std::mem::replace(
        &mut duration.prediction,
        DurationPrediction {
            phones: Vec::new(),
            scalars: Vec::new(),
            impulse_values: Vec::new(),
            impulse_positions: Vec::new(),
        },
    );
    for record in &mut phrase.records {
        record.phones.clear();
    }
    for sources in &mut phrase.phone_sources {
        sources.clear();
    }

    let mut cursor = 0_usize;
    let mut window_index = 0_usize;
    let mut previous_silent = false;
    for (index, allocation) in old_durations.iter().enumerate() {
        let end = cursor + allocation.frames;
        let original_phone = &old_records[allocation.record_index].phones[allocation.phone_index];
        let original_source = old_sources[allocation.record_index][allocation.phone_index];
        let mut pending_zero = allocation.frames == 0;
        while cursor < end || pending_zero {
            let zero_length = pending_zero;
            pending_zero = false;
            while window_index < windows.intervals.len()
                && windows.intervals[window_index].end <= cursor
            {
                window_index += 1;
            }
            let window = windows.intervals.get(window_index);
            let silent = !zero_length && window.is_some_and(|window| window.start <= cursor);
            let stop = match window {
                Some(window) if silent => end.min(window.end),
                Some(window) if !zero_length => end.min(window.start),
                _ => end,
            };
            if !zero_length && stop <= cursor {
                return Err(VoiceError::new(
                    "Articulation contains an empty intersection",
                ));
            }
            let frames = stop - cursor;
            let record_index = allocation.record_index;
            // A rest that swallows several phones of one record is one silence,
            // not a run of fragments with their own phoneme rows.
            if silent
                && previous_silent
                && duration
                    .durations
                    .last()
                    .is_some_and(|last| last.record_index == record_index)
            {
                let last = duration.durations.last_mut().unwrap();
                last.frames += frames;
                last.duration_seconds = last.frames as f64 * FRAME_SECONDS;
                duration.prediction.phones.last_mut().unwrap().duration = last.frames as f32;
                cursor = stop;
                continue;
            }
            previous_silent = silent;
            let phone_index = phrase.records[record_index].phones.len();
            phrase.records[record_index].phones.push(if silent {
                ExplicitPhone {
                    xsampa: false,
                    language: original_phone.language.clone(),
                    token: "sil".into(),
                    onset_offset_seconds: None,
                }
            } else {
                original_phone.clone()
            });
            phrase.phone_sources[record_index].push(if silent { None } else { original_source });
            duration.durations.push(PhoneDuration {
                record_index,
                phone_index,
                duration_seconds: frames as f64 * FRAME_SECONDS,
                frames,
            });
            let mut features = old_prediction.phones[index].clone();
            if silent {
                features.duration = frames as f32;
                features.used_silence_fallback = false;
            }
            duration.prediction.phones.push(features);
            duration.prediction.scalars.push(if silent {
                0.0
            } else {
                old_prediction.scalars[index]
            });
            duration.prediction.impulse_values.push(if silent {
                0.0
            } else {
                old_prediction.impulse_values[index]
            });
            duration.prediction.impulse_positions.push(if silent {
                0.5
            } else {
                old_prediction.impulse_positions[index]
            });
            cursor = stop;
        }
    }
    for (note, record) in phrase.notes.iter_mut().zip(&phrase.records) {
        note.phones = record
            .phones
            .iter()
            .map(|phone| phone.token.clone())
            .collect();
    }
    if duration
        .durations
        .iter()
        .map(|phone| phone.frames)
        .sum::<usize>()
        != cursor
    {
        return Err(VoiceError::new("Articulation changed the phrase length"));
    }
    phrase.f0_post_rest_splits = windows.post_rest_splits;
    phrase.f0_short_rests.clear();
    duration.natural_frames = duration
        .durations
        .iter()
        .map(|phone| phone.frames)
        .collect();
    Ok(())
}

/// Shrinks every phone of the record that hosts a folded rest so the record
/// keeps room for the silence, then hands the rest's frames to the phone just
/// before the next note's attack (where the carve turns them into `sil`).
fn scale_hosts(duration: &mut DurationResult, windows: &[std::ops::Range<usize>]) {
    for window in windows {
        let rest = window.end - window.start;
        let attack = window.end;
        if rest == 0 || attack == 0 {
            continue;
        }
        let mut starts = Vec::with_capacity(duration.durations.len());
        let mut cursor = 0;
        for phone in &duration.durations {
            starts.push(cursor);
            cursor += phone.frames;
        }
        let Some(covering) = (0..duration.durations.len())
            .find(|&i| starts[i] <= attack - 1 && attack - 1 < starts[i] + duration.durations[i].frames)
        else {
            continue;
        };
        let host = duration.durations[covering].record_index;
        let members: Vec<usize> = (0..duration.durations.len())
            .filter(|&i| duration.durations[i].record_index == host)
            .collect();
        let total: usize = members.iter().map(|&i| duration.durations[i].frames).sum();
        let Some(&last_before) = members.iter().rev().find(|&&i| starts[i] + duration.durations[i].frames <= attack) else {
            continue;
        };
        if total <= rest {
            continue;
        }
        let target = (total - rest) as f64;
        let mut accumulated = 0.0;
        let mut previous = 0usize;
        for (k, &i) in members.iter().enumerate() {
            accumulated += duration.durations[i].frames as f64 * target / total as f64;
            let end = if k + 1 == members.len() { total - rest } else { accumulated.round() as usize };
            duration.durations[i].frames = end - previous;
            previous = end;
        }
        duration.durations[last_before].frames += rest;
        for &i in &members {
            duration.durations[i].duration_seconds = duration.durations[i].frames as f64 * FRAME_SECONDS;
        }
    }
}
