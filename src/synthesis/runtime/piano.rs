use super::Runtime;
use crate::{
    model::{Extra, Group, GroupRef, Note, PitchControl, Project, Track},
    synthesis::audio::piano::score::{PianoNote, PianoScore},
};
use std::sync::Arc;

/// Reads a track/group voice option with the same precedence as
/// `VoiceInput::voice_property`.
fn voice_number(track: &Track, reference: &GroupRef, key: &str) -> f64 {
    let read = |options: &Extra| {
        options
            .get("voice")
            .and_then(|voice| voice.get(key))
            .filter(|value| !value.is_null() && value.as_str() != Some("default"))
            .and_then(serde_json::Value::as_f64)
            .filter(|value| value.is_finite())
    };
    read(&reference.extra)
        .or_else(|| read(&track.main_ref.extra))
        .unwrap_or(0.0)
}

/// Target MIDI pitch for the default piano preview, matching the pitch chain
/// of the voice renderers: drawn pitch, note detune, Tuning (Pitch Shift in
/// cents and Key Shift in semitones), `pitchDelta` automation and the group
/// pitch offset.
fn note_pitch(group: &Group, note: &Note, reference: &GroupRef, track: &Track) -> Option<f64> {
    let center = note.onset.checked_add(note.duration / 2)?;
    let detune = note
        .extra
        .get("detune")
        .and_then(serde_json::Value::as_f64)
        .filter(|value| value.is_finite())
        .unwrap_or(0.0);
    let mut pitch = f64::from(note.pitch) + detune / 100.0;
    for control in &group.pitch_controls {
        if let PitchControl::Curve(curve) = control
            && let Some(value) = curve.sample(center as f64)
        {
            pitch = value;
        }
    }
    let delta = group
        .parameters
        .get("pitchDelta")
        .filter(|curve| !curve.points.is_empty())
        .map_or(0.0, |curve| f64::from(curve.sample(center, 0.0)));
    let tuning = voice_number(track, reference, "transposeCents")
        + 100.0 * voice_number(track, reference, "transposeSemitones");
    let absolute = pitch + f64::from(reference.pitch_offset) + (tuning + delta) / 100.0;
    absolute.is_finite().then_some(absolute)
}

impl Runtime {
    pub(super) fn prepare_piano(&mut self, project: &Project) -> Result<(), String> {
        self.sync_mixer(project);
        let mut notes = Vec::new();
        for track in &project.tracks {
            if track.is_instrumental()
                || track
                    .instrument
                    .as_ref()
                    .is_some_and(|instrument| instrument.selection.is_some())
            {
                continue;
            }
            let Some(gains) = self.track_gains.get(&track.id) else {
                continue;
            };
            for reference in track
                .visible_references()
                .filter(|reference| !reference.mute)
            {
                let database =
                    crate::model::singer_database(&track.main_ref.database, &reference.database);
                if ["id", "name"].iter().any(|key| {
                    database
                        .get(key)
                        .is_some_and(|value| value.as_str().is_none_or(|text| !text.is_empty()))
                }) {
                    continue;
                }
                let Some(group) = project.group(&reference.group_id) else {
                    continue;
                };
                for note in group.notes.iter().filter(|note| !note.muted()) {
                    let Some((begin, end)) = reference.note_range(note) else {
                        continue;
                    };
                    let Some(pitch) = note
                        .pitch
                        .checked_add(reference.pitch_offset)
                        .filter(|pitch| (0..=127).contains(pitch))
                    else {
                        continue;
                    };
                    let Some(pitch) = note_pitch(group, note, reference, track) else {
                        continue;
                    };
                    let frame = |ticks| {
                        (project.time.seconds_at(ticks).max(0.0) * 48_000.0).round() as usize
                    };
                    let (start, end) = (frame(begin), frame(end));
                    if end > start {
                        notes.push(PianoNote {
                            pitch,
                            start,
                            end,
                            gains: Arc::clone(gains),
                        });
                    }
                }
            }
        }
        self.piano = None;
        if !notes.is_empty() {
            self.piano = Some(Arc::new(PianoScore::new(notes)?));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Note, PitchCurve, QUARTER};
    use serde_json::json;

    const RATE: f64 = 48_000.0;

    fn expected_hz(midi: f64) -> f64 {
        440.0 * 2.0_f64.powf((midi - 69.0) / 12.0)
    }

    fn peak_cents(window: &[f32], expected: f64) -> f64 {
        let len = window.len();
        let bin_hz = RATE / len as f64;
        let first = ((expected * 0.94 / bin_hz).floor() as usize).max(1);
        let last = ((expected * 1.06 / bin_hz).ceil() as usize).min(len / 2 - 1);
        let mut best = (first, -1.0_f64);
        let mut mags = Vec::new();
        for bin in first..=last {
            let mut re = 0.0;
            let mut im = 0.0;
            for (i, &s) in window.iter().enumerate() {
                let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / len as f64).cos();
                let angle = std::f64::consts::TAU * bin as f64 * i as f64 / len as f64;
                re += f64::from(s) * w * angle.cos();
                im -= f64::from(s) * w * angle.sin();
            }
            let magnitude = re * re + im * im;
            mags.push((bin, magnitude));
            if magnitude > best.1 {
                best = (bin, magnitude);
            }
        }
        let index = mags.iter().position(|&(b, _)| b == best.0).unwrap();
        let left = if index > 0 { mags[index - 1].1 } else { best.1 };
        let right = mags.get(index + 1).map_or(best.1, |&(_, m)| m);
        let denominator = left - 2.0 * best.1 + right;
        let delta = if denominator != 0.0 {
            0.5 * (left - right) / denominator
        } else {
            0.0
        };
        let hz = (best.0 as f64 + delta) * bin_hz;
        1200.0 * (hz / expected).log2()
    }

    fn render_windows(project: &Project, notes: &[(usize, f64)]) -> Vec<Vec<f32>> {
        let mut runtime = Runtime::new(eframe::egui::Context::default());
        runtime.prepare_piano(project).unwrap();
        let piano = runtime.piano.clone().expect("default piano score");
        let mut sample_at = |frame: usize| loop {
            if let Some(sample) = piano.sample(frame as f64) {
                return sample;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        notes
            .iter()
            .map(|&(start, seconds)| {
                (0..(seconds * RATE) as usize)
                    .map(|offset| {
                        let s = sample_at(start + offset);
                        s[0] + s[1]
                    })
                    .collect()
            })
            .collect()
    }

    fn scale_project(with_tuning: bool) -> Project {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 120.0;
        if with_tuning {
            project.tracks[0].main_ref.extra.insert(
                "voice".into(),
                json!({ "transposeCents": 25.0, "transposeSemitones": 1.0 }),
            );
            project.tracks[0]
                .main_group
                .parameters
                .get_mut("pitchDelta")
                .unwrap()
                .points = vec![(0, -30.0), (QUARTER * 100, -30.0)];
        }
        for (index, note) in (60..=72).enumerate() {
            let mut note = Note::new(index as i64 * QUARTER, QUARTER, note);
            if with_tuning {
                note.extra.insert("detune".into(), json!(20));
            }
            project.tracks[0].main_group.notes.push(note);
        }
        project
    }

    #[test]
    fn default_piano_renders_equal_tempered_scale() {
        let project = scale_project(false);
        let windows = render_windows(
            &project,
            &(0..13)
                .map(|i| {
                    let start = i * 24_000 + 4_800;
                    (start, 0.3)
                })
                .collect::<Vec<_>>(),
        );
        for (index, window) in windows.iter().enumerate() {
            let midi = 60.0 + index as f64;
            let energy: f32 = window.iter().map(|s| s.abs()).fold(0.0, f32::max);
            assert!(energy > 1e-4, "default piano note {midi} is silent");
            let cents = peak_cents(window, expected_hz(midi));
            assert!(
                cents.abs() < 5.0,
                "default piano note {midi} is {cents:.2} cents off"
            );
        }
    }

    #[test]
    fn default_piano_follows_tuning_detune_and_pitch_delta_in_cents() {
        let project = scale_project(true);
        let windows = render_windows(
            &project,
            &(0..13)
                .map(|i| {
                    let start = i * 24_000 + 4_800;
                    (start, 0.3)
                })
                .collect::<Vec<_>>(),
        );
        // +1 semitone Key Shift, +25 cents Pitch Shift, +20 cents detune,
        // -30 cents pitchDelta automation = +1.15 semitones in total.
        for (index, window) in windows.iter().enumerate() {
            let midi = 60.0 + index as f64 + 1.15;
            let cents = peak_cents(window, expected_hz(midi));
            assert!(
                cents.abs() < 5.0,
                "tuned default piano note {midi} is {cents:.2} cents off"
            );
        }
    }

    #[test]
    fn default_piano_follows_drawn_pitch_curve_and_pitch_delta() {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 120.0;
        let mut first = Note::new(0, QUARTER * 2, 60);
        first.extra.insert("detune".into(), json!(0));
        project.tracks[0].main_group.notes.push(first);
        project.tracks[0]
            .main_group
            .notes
            .push(Note::new(QUARTER * 4, QUARTER * 2, 67));
        project.tracks[0]
            .main_group
            .parameters
            .get_mut("pitchDelta")
            .unwrap()
            .points = vec![(0, 50.0), (QUARTER * 20, 50.0)];
        project.tracks[0]
            .main_group
            .pitch_controls
            .push(PitchControl::Curve(PitchCurve {
                pos: QUARTER * 4,
                pitch: 65.25,
                id: "1".into(),
                points: vec![(0, 0.0), (QUARTER * 2, 0.0)],
                extra: Extra::new(),
            }));
        let windows = render_windows(&project, &[(7_200, 0.3), (103_200, 0.3)]);
        // First note: 60 + 50 cents from pitchDelta.
        // Second note: drawn pitch 65.25 + 50 cents from pitchDelta.
        for (window, midi) in windows.iter().zip([60.5, 65.75]) {
            let cents = peak_cents(window, expected_hz(midi));
            assert!(
                cents.abs() < 5.0,
                "default piano pitch-curve note {midi} is {cents:.2} cents off"
            );
        }
    }
}
