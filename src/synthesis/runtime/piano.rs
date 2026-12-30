use super::Runtime;
use crate::{
    model::{Extra, Group, GroupRef, Note, NotePerformance, PitchControl, Project, Track},
    synthesis::{
        audio::piano::score::{CONTROL_HOP, ControlPoint, PianoNote, PianoScore},
        experiments::{ExperimentControls, GrowlControls},
        plan::OwnerId,
    },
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

fn curve(group: &Group, key: &str, tick: i64, default: f32) -> f32 {
    group
        .parameters
        .get(key)
        .map_or(default, |automation| automation.sample(tick, default))
}

fn has_curve(group: &Group, key: &str) -> bool {
    group
        .parameters
        .get(key)
        .is_some_and(|automation| !automation.points.is_empty())
}

fn growl_controls(track: &Track, reference: &GroupRef) -> GrowlControls {
    let local = ExperimentControls::from_extra(&reference.extra)
        .ok()
        .and_then(|controls| controls.growl);
    let inherited = ExperimentControls::from_extra(&track.main_ref.extra)
        .ok()
        .and_then(|controls| controls.growl);
    local.or(inherited).unwrap_or_default()
}

fn growl_curve(
    group: &Group,
    key: &str,
    tick: i64,
    constant: f32,
    default: f32,
) -> f32 {
    if has_curve(group, key) {
        (curve(group, key, tick, default) + constant - default).clamp(0.0, 1.0)
    } else {
        constant.clamp(0.0, 1.0)
    }
}

fn pitch_at(
    group: &Group,
    note: &Note,
    reference: &GroupRef,
    track: &Track,
    tick: i64,
    fallback: f64,
) -> f64 {
    let detune = note
        .extra
        .get("detune")
        .and_then(serde_json::Value::as_f64)
        .filter(|value| value.is_finite())
        .unwrap_or(0.0);
    let tuning = voice_number(track, reference, "transposeCents")
        + 100.0 * voice_number(track, reference, "transposeSemitones");
    let mut pitch =
        f64::from(note.pitch) + detune / 100.0 + f64::from(reference.pitch_offset) + tuning / 100.0;
    for control in &group.pitch_controls {
        if let PitchControl::Curve(curve) = control
            && let Some(value) = curve.sample(tick as f64)
        {
            pitch = value;
        }
    }
    let delta = group
        .parameters
        .get("pitchDelta")
        .filter(|curve| !curve.points.is_empty())
        .map_or(0.0, |curve| f64::from(curve.sample(tick, 0.0)));
    let absolute = pitch + delta / 100.0;
    if absolute.is_finite() { absolute } else { fallback }
}

impl Runtime {
    pub(super) fn prepare_piano(&mut self, project: &Project) -> Result<(), String> {
        self.sync_mixer(project);
        let mut notes = Vec::new();
        let mut fallback_owners = Vec::new();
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
                let owner = OwnerId::new(reference.id);
                // Banked notes stay on their normal voice pipeline. The 8-bit
                // fallback fills gaps for unassigned notes, missing banks, or
                // references that never acquired a voice worker.
                if self.routes.contains_key(&owner) || self.pending_voices.contains(&owner) {
                    continue;
                }
                let Some(group) = project.group(&reference.group_id) else {
                    continue;
                };
                let growl = growl_controls(track, reference);
                for note in group.notes.iter().filter(|note| !note.muted()) {
                    let Some((begin, end)) = reference.note_range(note) else {
                        continue;
                    };
                    let frame = |ticks| {
                        (project.time.seconds_at(ticks).max(0.0) * 48_000.0).round() as usize
                    };
                    let (start, stop) = (frame(begin), frame(end));
                    if stop <= start {
                        continue;
                    }
                    let center = note.onset.checked_add(note.duration / 2).unwrap_or(note.onset);
                    let fallback_pitch = f64::from(note.pitch) + f64::from(reference.pitch_offset);
                    let pitch = pitch_at(group, note, reference, track, center, fallback_pitch);
                    let performance = NotePerformance::from_note(note).unwrap_or_default();
                    let points = (stop - start + crate::synthesis::audio::piano::score::RELEASE)
                        .div_ceil(CONTROL_HOP)
                        + 2;
                    let mut controls = Vec::with_capacity(points);
                    let mut phase = 0.0_f64;
                    let seed = (track.id as u32)
                        ^ (reference.id as u32)
                        ^ (note.onset as u32).rotate_left(7);
                    for index in 0..points {
                        let local = (index * CONTROL_HOP) as f64;
                        let absolute_frame = start as f64 + local;
                        let seconds = absolute_frame / 48_000.0;
                        let tick = project.time.position_at(seconds);
                        let mut note_pitch = pitch_at(group, note, reference, track, tick, pitch);
                        let vibrato_curve = if has_curve(group, "vibratoEnv") {
                            curve(group, "vibratoEnv", tick, 1.0)
                        } else {
                            0.0
                        };
                        let vibrato = (vibrato_curve * performance.vibrato as f32
                            + (performance.vibrato as f32 - 1.0).max(0.0))
                        .clamp(0.0, 3.0);
                        let local_seconds = local / 48_000.0;
                        let fade_in = ((local_seconds - 0.08) / 0.28).clamp(0.0, 1.0);
                        let vibrato_depth = 0.35
                            * f64::from(vibrato)
                            * fade_in
                            * fade_in
                            * (3.0 - 2.0 * fade_in);
                        note_pitch +=
                            vibrato_depth * (std::f64::consts::TAU * 5.5 * seconds).sin();

                        let loudness = (curve(group, "loudness", tick, 0.0)
                            + performance.expression_y as f32 * 6.0)
                            .clamp(-24.0, 12.0);
                        let gain = 10.0_f32.powf(loudness / 20.0).clamp(0.08, 3.5);
                        let voicing = curve(group, "voicing", tick, 1.0).clamp(0.0, 1.0);
                        let tension = (curve(group, "tension", tick, 0.0)
                            + performance.expression_x as f32 * 0.35)
                            .clamp(-1.0, 1.0);
                        let breath = curve(group, "breathiness", tick, 0.0).clamp(0.0, 2.0);
                        let gender = curve(group, "gender", tick, 0.0).clamp(-1.0, 1.0);
                        let tone = (curve(group, "toneShift", tick, 0.0) / 400.0).clamp(-1.0, 1.0);
                        let brightness = (tone
                            + tension * 0.45
                            + gender * 0.35
                            + performance.expression_x as f32 * 0.3)
                            .clamp(-1.0, 1.0);
                        let duty = (0.25 - 0.16 * brightness).clamp(0.06, 0.5);
                        let triangle = (0.28 - 0.16 * brightness).clamp(0.0, 0.65);

                        let growl_amount = if has_curve(group, "growl_amount") {
                            growl_curve(
                                group,
                                "growl_amount",
                                tick,
                                growl.amount / 100.0,
                                0.0,
                            )
                        } else if has_curve(group, "growl_amplitude") {
                            growl_curve(
                                group,
                                "growl_amplitude",
                                tick,
                                growl.amount / 100.0,
                                0.0,
                            )
                        } else {
                            (growl.amount / 100.0).clamp(0.0, 1.0)
                        };
                        let roughness = growl_curve(
                            group,
                            "growl_roughness",
                            tick,
                            growl.roughness / 100.0,
                            0.5,
                        );
                        let pitch_depth = growl_curve(
                            group,
                            "growl_pitch_depth",
                            tick,
                            growl.pitch_depth / 100.0,
                            0.5,
                        );
                        let mix = growl_curve(
                            group,
                            "growl_mix",
                            tick,
                            growl.mix / 100.0,
                            1.0,
                        );
                        let growl_frequency = curve(group, "growl_frequency", tick, 60.0)
                            .clamp(30.0, 90.0);
                        if growl_amount > 0.0 {
                            note_pitch += f64::from(
                                0.75 * growl_amount
                                    * pitch_depth
                                    * (std::f64::consts::TAU
                                        * f64::from(growl_frequency)
                                        * seconds)
                                        .sin() as f32,
                            );
                        }
                        let frequency = (440.0
                            * 2.0_f64.powf((note_pitch - 69.0) / 12.0))
                            .clamp(20.0, 18_000.0);
                        let step = (frequency / 48_000.0) as f32;
                        controls.push(ControlPoint {
                            phase,
                            step,
                            level: gain * voicing,
                            duty,
                            triangle,
                            breath,
                            growl: growl_amount * mix,
                            growl_frequency,
                            growl_roughness: roughness,
                            seed,
                        });
                        phase += f64::from(step) * CONTROL_HOP as f64;
                    }
                    notes.push(PianoNote {
                        track_id: track.id,
                        pitch,
                        start,
                        end: stop,
                        gains: Arc::clone(gains),
                        controls: Arc::from(controls),
                    });
                }
                if self.binding_errors.contains_key(&owner) {
                    fallback_owners.push(owner);
                }
            }
        }
        for owner in fallback_owners {
            self.binding_errors.remove(&owner);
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
        let first = ((expected * 0.90 / bin_hz).floor() as usize).max(1);
        let last = ((expected * 1.10 / bin_hz).ceil() as usize).min(len / 2 - 1);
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
        let piano = runtime.piano.clone().expect("8-bit fallback score");
        notes
            .iter()
            .map(|&(start, seconds)| {
                (0..(seconds * RATE) as usize)
                    .map(|offset| {
                        let s = piano.sample((start + offset) as f64).unwrap();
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

    fn single_note_project(seconds: f64) -> Project {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 120.0;
        let mut note = Note::new(0, QUARTER * (seconds * 2.0).round() as i64, 69);
        note.extra.insert("detune".into(), json!(0));
        project.tracks[0].main_group.notes.push(note);
        project
    }

    fn set_curve(project: &mut Project, key: &str, points: Vec<(i64, f64)>) {
        project.tracks[0]
            .main_group
            .parameters
            .entry(key.into())
            .or_default()
            .points = points;
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt()
    }

    fn difference(left: &[f32], right: &[f32]) -> f32 {
        rms(&left
            .iter()
            .zip(right)
            .map(|(a, b)| a - b)
            .collect::<Vec<_>>())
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
            assert!(energy > 1e-4, "8-bit fallback note {midi} is silent");
            let cents = peak_cents(window, expected_hz(midi));
            assert!(
                cents.abs() < 5.0,
                "8-bit fallback note {midi} is {cents:.2} cents off"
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
                "tuned 8-bit fallback note {midi} is {cents:.2} cents off"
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
                "8-bit fallback pitch-curve note {midi} is {cents:.2} cents off"
            );
        }
    }

    #[test]
    fn fallback_tracks_pitch_curve_within_a_note() {
        let mut project = single_note_project(2.0);
        project.tracks[0]
            .main_group
            .pitch_controls
            .push(PitchControl::Curve(PitchCurve {
                pos: 0,
                pitch: 60.0,
                id: "1".into(),
                points: vec![(0, 0.0), (QUARTER * 4, 2.0)],
                extra: Extra::new(),
            }));
        let piano = {
            let mut runtime = Runtime::new(eframe::egui::Context::default());
            runtime.prepare_piano(&project).unwrap();
            runtime.piano.clone().unwrap()
        };
        let early: Vec<f32> = (4_800..12_000)
            .map(|f| piano.sample(f as f64).unwrap()[0])
            .collect();
        let late: Vec<f32> = (76_800..84_000)
            .map(|f| piano.sample(f as f64).unwrap()[0])
            .collect();
        let early_cents = peak_cents(&early, expected_hz(60.175));
        let late_cents = peak_cents(&late, expected_hz(61.675));
        assert!(
            early_cents.abs() < 25.0 && late_cents.abs() < 25.0,
            "pitch curve drift: early {early_cents:.1} cents, late {late_cents:.1} cents"
        );
    }

    #[test]
    fn fallback_parameters_audibly_bend_the_voice() {
        let baseline_project = single_note_project(0.6);
        let baseline = render_windows(&baseline_project, &[(0, 0.45)])[0].clone();
        let baseline_rms = rms(&baseline);

        let mut loud = baseline_project.clone();
        set_curve(&mut loud, "loudness", vec![(0, 6.0)]);
        let loud = render_windows(&loud, &[(0, 0.45)])[0].clone();
        assert!(
            rms(&loud) > baseline_rms * 1.4,
            "loudness did not raise level: {} vs {baseline_rms}",
            rms(&loud)
        );

        for (key, value, threshold) in [
            ("toneShift", 400.0, 0.015),
            ("breathiness", 0.8, 0.008),
            ("growl_amount", 0.8, 0.02),
            ("vibratoEnv", 1.0, 0.01),
        ] {
            let mut variant = baseline_project.clone();
            set_curve(&mut variant, key, vec![(0, value), (QUARTER * 2, value)]);
            let rendered = render_windows(&variant, &[(0, 0.45)])[0].clone();
            let diff = difference(&baseline, &rendered);
            assert!(
                diff > threshold,
                "{key} did not audibly change the 8-bit voice (diff {diff} <= {threshold})"
            );
            assert!(
                rendered.iter().all(|s| s.is_finite()),
                "{key} produced a non-finite sample"
            );
        }
    }

    #[test]
    fn fallback_is_click_free_clean_and_below_three_dbfs() {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 120.0;
        for (index, pitch) in [48, 60, 64, 67, 72].into_iter().enumerate() {
            let mut note = Note::new(index as i64 * QUARTER / 2, QUARTER, pitch);
            note.extra.insert("detune".into(), json!(0));
            project.tracks[0].main_group.notes.push(note);
        }
        set_curve(&mut project, "loudness", vec![(0, 12.0)]);
        set_curve(&mut project, "growl_amount", vec![(0, 0.7)]);
        set_curve(&mut project, "breathiness", vec![(0, 0.5)]);
        let mut runtime = Runtime::new(eframe::egui::Context::default());
        runtime.prepare_piano(&project).unwrap();
        let piano = runtime.piano.clone().unwrap();
        let samples: Vec<[f32; 2]> = (0..piano.end_frame())
            .map(|frame| piano.sample(frame as f64).unwrap())
            .collect();
        let mut peak = 0.0_f32;
        for (index, pair) in samples.iter().enumerate() {
            assert!(pair[0].is_finite() && pair[1].is_finite());
            peak = peak.max(pair[0].abs()).max(pair[1].abs());
            if index > 0 {
                let step = (pair[0] - samples[index - 1][0]).abs();
                assert!(step < 1.0, "click detected at frame {index}: step {step}");
            }
        }
        assert!(peak <= 0.707_946, "fallback peak {peak} exceeds -3 dBFS");
        assert!(peak > 0.2, "fallback chord is too quiet");
        assert!(samples[0][0].abs() < 1e-6, "fallback starts with a click");
        assert!(
            samples.last().unwrap()[0].abs() < 1e-3,
            "fallback ends with a click"
        );
    }

    #[test]
    fn missing_bank_reference_uses_fallback_without_a_binding_error() {
        let mut project = single_note_project(0.5);
        project.tracks[0].main_ref.database = json!({
            "id": "missing-bank",
            "name": "Missing",
            "version": "-2"
        });
        let owner = OwnerId::new(project.tracks[0].main_ref.id);
        let mut runtime = Runtime::new(eframe::egui::Context::default());
        runtime
            .binding_errors
            .insert(owner, "Voice Missing not found".into());
        runtime.prepare_piano(&project).unwrap();
        assert!(runtime.piano.is_some(), "missing bank must use 8-bit fallback");
        assert!(
            !runtime.binding_errors.contains_key(&owner),
            "fallback must replace the missing-bank binding error"
        );
    }

    #[test]
    fn fallback_playback_and_export_render_the_same_samples() {
        let mut project = single_note_project(1.0);
        set_curve(&mut project, "toneShift", vec![(0, 250.0)]);
        let mut runtime = Runtime::new(eframe::egui::Context::default());
        runtime.prepare_piano(&project).unwrap();
        let piano = runtime.piano.clone().unwrap();
        let gains = runtime
            .track_gains
            .get(&project.tracks[0].id)
            .unwrap()
            .get(crate::synthesis::audio::ChannelLayout::Mono);
        let layers = piano.render_track_layers();
        assert_eq!(layers.len(), 1);
        let layer = &layers[0];
        let rendered = layer.audio.samples();
        for (frame, expected) in rendered.iter().enumerate() {
            let playback = piano.sample(frame as f64).unwrap()[0];
            let expected = expected * gains[0];
            assert!(
                (playback - expected).abs() < 1e-5,
                "playback and render differ at frame {frame}: {playback} vs {expected}"
            );
        }
    }
}
