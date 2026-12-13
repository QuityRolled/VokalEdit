use super::{Error, Phrase, Result, preparation::Prepared};
use crate::synthesis::{
    stages::{
        f0::{PitchResult, TimedPhone, frontend::FrontendNote},
        sv1_f0::Sv1F0Stage,
    },
    voice::{PreparedTree, Sv1F0ModelConfig, Sv1VoiceFeatures, VoiceError},
};
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) struct DdsPitch {
    tree: PreparedTree,
    features: Sv1VoiceFeatures,
}

fn model_error(error: VoiceError) -> Error {
    Error::Archive(error.to_string())
}

impl DdsPitch {
    pub fn load(bytes: &[u8], config: Option<&[u8]>) -> Result<Self> {
        let config = config
            .map(std::str::from_utf8)
            .transpose()
            .map_err(|_| Error::Format("Invalid embedded pitch configuration"))?;
        let features = Sv1VoiceFeatures {
            f0_configs: Sv1F0ModelConfig::parse(config.map(|text| text.trim_end_matches('\0')))
                .map_err(model_error)?,
            ..Default::default()
        };
        Ok(Self {
            tree: PreparedTree::prepare_embedded_execution(bytes, true).map_err(model_error)?,
            features,
        })
    }

    pub fn predict(
        &self,
        phrase: &Phrase,
        prepared: &Prepared,
        language: &str,
        cancel: &AtomicBool,
    ) -> Result<PitchResult> {
        let stage = Sv1F0Stage::prepare_native_with_features(&self.tree, 0.0, &self.features)
            .map_err(model_error)?;
        let Score {
            notes,
            note_rows,
            phones,
            durations,
        } = score(phrase, prepared, language, stage.frame_seconds())?;
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let mut seeds = vec![0; notes.len()];
        let mut expression = vec![phrase.group_expression; notes.len()];
        let mut enhancement = vec![phrase.group_enhancement.clamp(0.0, 1.0); notes.len()];
        let languages = vec![language.to_owned(); notes.len()];
        for (note, row) in phrase.notes.iter().zip(note_rows) {
            seeds[row] = note.pitch_seed;
            expression[row] += note.pitch_expression;
            enhancement[row] = (phrase.group_enhancement + note.pitch_enhancement).clamp(0.0, 1.0);
        }
        let output = stage
            .predict_native_with_sv1(
                &notes,
                &languages,
                &phones,
                &durations,
                &seeds,
                None,
                Some(&expression),
                Some(&enhancement),
                phrase.improvise,
            )
            .map_err(model_error)?;
        if output.pitch.is_empty() || output.pitch.iter().any(|v| !v.is_finite()) {
            return Err(Error::Format("Invalid embedded DDS pitch output"));
        }
        Ok(output)
    }
}

fn record(
    pitch: f32,
    duration_seconds: f64,
    frame_seconds: f64,
    kind: u32,
    phones: Vec<String>,
) -> FrontendNote {
    FrontendNote {
        pitch,
        duration_seconds,
        frame_seconds,
        kind,
        phones,
        pitch_offset: 0.0,
        leading_gap_seconds: 0.0,
        gap_prefix: Vec::new(),
        gap_suffix: 0,
        even_syllable_duration: false,
        sv2_parts: false,
        flag: false,
        tag: None,
        parts: 1,
        part_index: 0,
        appended_durations: Vec::new(),
        performance: Default::default(),
    }
}

pub(super) struct Score {
    pub notes: Vec<FrontendNote>,
    pub note_rows: Vec<usize>,
    pub phones: Vec<TimedPhone>,
    pub durations: Vec<f64>,
}

pub(super) fn score(
    phrase: &Phrase,
    prepared: &Prepared,
    language: &str,
    frame_seconds: f64,
) -> Result<Score> {
    let mut notes = Vec::new();
    let mut note_rows = Vec::with_capacity(phrase.notes.len());
    let mut cursor = prepared.origin;

    for (index, note) in phrase.notes.iter().enumerate() {
        let tick = phrase.anchor_tick + note.local_tick;
        let start = phrase.seconds_at(tick)?;
        let end = phrase.seconds_at(tick + note.duration_ticks)?;
        let midi = f32::from(note.midi_pitch);
        if start > cursor {
            notes.push(record(
                midi,
                start - cursor,
                frame_seconds,
                1,
                vec!["sil".into()],
            ));
        }
        let symbols = prepared.note_phones[index].clone();
        let kind = if !prepared.active_notes[index] {
            1
        } else if symbols.is_empty() {
            2
        } else {
            0
        };
        note_rows.push(notes.len());
        notes.push(record(midi, end - start, frame_seconds, kind, symbols));
        cursor = end;
    }
    let last = notes.last().ok_or(Error::Format("Empty DDS score"))?.pitch;
    // Keep the two trailing silence packets distinct, as in prepare().
    for duration in [1.0, 0.1] {
        notes.push(record(last, duration, frame_seconds, 1, vec!["sil".into()]));
    }

    let mut phones = Vec::new();
    let mut durations = Vec::new();
    for (phone, timing) in prepared.phones.iter().zip(&prepared.timing) {
        // Ownership is assigned before consonant relocation and timing edits.
        let note_index = phone.score_row;
        phones.push(TimedPhone {
            xsampa: false,
            note_index,
            language: language.to_owned(),
            token: phone.symbol.clone(),
            frames: 0,
        });
        durations.push(timing.duration);
    }
    Ok(Score {
        notes,
        note_rows,
        phones,
        durations,
    })
}
