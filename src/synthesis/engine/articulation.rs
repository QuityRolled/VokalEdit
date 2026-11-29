//! Restore physical articulation gaps after duration inference has used its legato context.
use crate::synthesis::{
    score::{FRAME_SECONDS, PreparedPhrase},
    stages::{
        duration::{
            DurationPrediction, DurationRecord, DurationResult, ExplicitPhone, PhoneDuration,
        },
        f0::frontend::{FrontendNote, frame_count},
    },
    voice::{Result, VoiceError},
};

struct Gap {
    after_record: usize,
    start: usize,
    end: usize,
    attack: usize,
}

struct Segment {
    original: usize,
    note: FrontendNote,
    start: usize,
    end: usize,
    silence: bool,
}

pub(super) fn restore(phrase: &mut PreparedPhrase, duration: &mut DurationResult) -> Result<()> {
    if phrase.f0_short_rests.is_empty() {
        return Ok(());
    }
    let mut ends = vec![0_usize];
    for note in &phrase.notes {
        ends.push(
            ends.last()
                .unwrap()
                .checked_add(frame_count(note)?)
                .ok_or_else(|| VoiceError::new("Articulation clock overflow"))?,
        );
    }
    let total = *ends.last().unwrap();
    if duration.durations.iter().map(|d| d.frames).sum::<usize>() != total {
        return Err(VoiceError::new("Articulation and phoneme clocks differ"));
    }
    let mut notes = phrase.notes.clone();
    let mut gaps = Vec::new();
    for rest in &phrase.f0_short_rests {
        let end = ends[rest.note_range.end];
        let before = end - ends[rest.note_range.start];
        for note in &mut notes[rest.note_range.clone()] {
            note.duration_seconds -= rest.duration_seconds;
            if note.duration_seconds < 0.0 {
                return Err(VoiceError::new("Articulation rest exceeds its note"));
            }
        }
        let after = notes[rest.note_range.clone()]
            .iter()
            .try_fold(0_usize, |sum, note| {
                Ok::<_, VoiceError>(sum + frame_count(note)?)
            })?;
        let start = end
            - before
                .checked_sub(after)
                .ok_or_else(|| VoiceError::new("Articulation rest increased note duration"))?;
        // Keep the next note's anticipatory consonant. Only its preceding vowel
        // tail becomes silence; note ownership alone cannot identify this attack.
        let next_source = phrase
            .source_note_ids
            .get(rest.note_range.end)
            .copied()
            .flatten();
        let mut attack = end;
        let mut cursor = 0;
        for phone in &duration.durations {
            let source = phrase.phone_sources[phone.record_index][phone.phone_index];
            if next_source.is_some() && source.is_some_and(|s| Some(s.note_id) == next_source) {
                attack = attack.min(cursor);
            }
            cursor += phone.frames;
        }
        gaps.push(Gap {
            after_record: rest.note_range.end,
            start,
            end,
            attack: attack.clamp(start, end),
        });
    }
    let mut segments = Vec::new();
    let mut cursor = 0;
    for (index, note) in notes.into_iter().enumerate() {
        let count = frame_count(&note)?;
        segments.push(Segment {
            original: index,
            note: note.clone(),
            start: cursor,
            end: cursor + count,
            silence: false,
        });
        cursor += count;
        if let Some(gap) = gaps.iter().find(|gap| gap.after_record == index + 1) {
            if cursor != gap.start {
                return Err(VoiceError::new("Articulation rest start is inconsistent"));
            }
            let mut silence = note;
            silence.duration_seconds = (gap.end - gap.start) as f64 * FRAME_SECONDS;
            silence.parts = 1;
            silence.part_index = 0;
            silence.appended_durations.clear();
            silence.kind = 1;
            silence.flag = false;
            silence.tag = None;
            silence.performance = Default::default();
            segments.push(Segment {
                original: index,
                note: silence,
                start: gap.start,
                end: gap.end,
                silence: true,
            });
            cursor = gap.end;
        }
    }
    if cursor != total {
        return Err(VoiceError::new("Articulation changed the phrase length"));
    }
    let mut records: Vec<DurationRecord> = segments
        .iter()
        .map(|segment| {
            let mut record = phrase.records[segment.original].clone();
            record.phones.clear();
            record.note.duration_seconds = (segment.end - segment.start) as f64 * FRAME_SECONDS;
            record.parts = 1;
            record.part_index = 0;
            record.linked_durations_seconds.clear();
            record
        })
        .collect();
    let mut sources = vec![Vec::new(); segments.len()];
    let mut prediction = DurationPrediction {
        phones: Vec::new(),
        scalars: Vec::new(),
        impulse_values: Vec::new(),
        impulse_positions: Vec::new(),
    };
    let mut durations: Vec<PhoneDuration> = Vec::new();
    cursor = 0;
    let mut segment_index = 0;
    for (index, allocation) in duration.durations.iter().enumerate() {
        let end = cursor + allocation.frames;
        let phone = &phrase.records[allocation.record_index].phones[allocation.phone_index];
        let source = phrase.phone_sources[allocation.record_index][allocation.phone_index];
        let mut pending_zero = allocation.frames == 0;
        while cursor < end || pending_zero {
            pending_zero = false;
            while segment_index + 1 < segments.len() && cursor >= segments[segment_index].end {
                segment_index += 1;
            }
            let segment = &segments[segment_index];
            let gap = gaps
                .iter()
                .find(|gap| cursor >= gap.start && cursor < gap.end);
            let silent = gap.is_some_and(|gap| cursor < gap.attack);
            let stop = gap
                .filter(|gap| cursor < gap.attack)
                .map_or(end, |gap| end.min(gap.attack))
                .min(segment.end);
            if stop < cursor || (stop == cursor && allocation.frames != 0) {
                return Err(VoiceError::new(
                    "Articulation contains an empty intersection",
                ));
            }
            let frames = stop - cursor;
            let record = &mut records[segment_index];
            let phone_index = record.phones.len();
            record.phones.push(if silent {
                ExplicitPhone {
                    xsampa: false,
                    language: phone.language.clone(),
                    token: "sil".into(),
                    onset_offset_seconds: None,
                }
            } else {
                phone.clone()
            });
            sources[segment_index].push(if silent { None } else { source });
            durations.push(PhoneDuration {
                record_index: segment_index,
                phone_index,
                duration_seconds: frames as f64 * FRAME_SECONDS,
                frames,
            });
            let mut features = duration.prediction.phones[index].clone();
            features.record_index = segment_index;
            prediction.phones.push(features);
            prediction.scalars.push(duration.prediction.scalars[index]);
            prediction.impulse_values.push(if silent {
                0.0
            } else {
                duration.prediction.impulse_values[index]
            });
            prediction.impulse_positions.push(if silent {
                0.5
            } else {
                duration.prediction.impulse_positions[index]
            });
            cursor = stop;
        }
    }
    let mut new_notes = Vec::new();
    let mut note_ids = Vec::new();
    let mut seeds = Vec::new();
    for (segment, record) in segments.into_iter().zip(&records) {
        let mut note = segment.note;
        note.phones = record
            .phones
            .iter()
            .map(|phone| phone.token.clone())
            .collect();
        note_ids.push(if segment.silence {
            None
        } else {
            phrase.source_note_ids[segment.original]
        });
        seeds.push(if segment.silence {
            None
        } else {
            phrase.retake_seeds[segment.original]
        });
        new_notes.push(note);
    }
    phrase.notes = new_notes;
    phrase.records = records;
    phrase.phone_sources = sources;
    phrase.source_note_ids = note_ids;
    phrase.retake_seeds = seeds;
    phrase.f0_short_rests.clear();
    duration.natural_frames = durations.iter().map(|phone| phone.frames).collect();
    duration.durations = durations;
    duration.prediction = prediction;
    Ok(())
}
