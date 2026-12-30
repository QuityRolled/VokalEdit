use crate::synthesis::{
    inference::Sequence,
    voice::{Result, VoiceError},
};

use super::{condition::CHANNELS, excitation::ExcitationFrame};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExcitationRepair {
    pub frames: usize,
    pub f0: usize,
    pub voiced: usize,
    pub logit: usize,
    pub control: usize,
    pub first_frame: Option<usize>,
}

impl ExcitationRepair {
    pub fn changed(&self) -> usize {
        self.f0 + self.voiced + self.logit + self.control
    }
}

fn nearest_valid(raw: &[f32], index: usize, valid: impl Fn(f32) -> bool) -> Option<f32> {
    raw.iter()
        .enumerate()
        .filter(|(_, value)| valid(**value))
        .min_by_key(|(candidate, _)| candidate.abs_diff(index))
        .map(|(_, value)| *value)
}

pub fn excitation_frames(
    physical: &Sequence,
    shape_logits: &Sequence,
    shape_controls: &[f32],
) -> Result<Vec<ExcitationFrame>> {
    excitation_frames_report(physical, shape_logits, shape_controls, 0).map(|(frames, _)| frames)
}

/// Build excitation frames from the vocoder source inputs.
///
/// R3 models can emit a non-finite shape logit (or an out-of-range F0) on a
/// single boundary frame. Saturating those values keeps the valid frames
/// unchanged and lets the group play with real audio instead of falling back
/// to silence. The repair report records the frame and field for diagnostics.
pub fn excitation_frames_report(
    physical: &Sequence,
    shape_logits: &Sequence,
    shape_controls: &[f32],
    frame_offset: usize,
) -> Result<(Vec<ExcitationFrame>, ExcitationRepair)> {
    #[cfg(feature = "synth-profile")]
    let _profile = crate::synthesis::profiling::span("vocoder.source.excitation_frames");
    physical.validate()?;
    shape_logits.validate()?;
    if physical.channels != CHANNELS
        || shape_logits.channels != 1
        || shape_logits.frames != physical.frames
        || shape_controls.len() != physical.frames
    {
        return Err(VoiceError::new(
            "Vocoder LF source inputs have different frame shapes",
        ));
    }
    let rows = physical.values.as_chunks::<CHANNELS>().0;
    let raw_voiced: Vec<f32> = rows.iter().map(|frame| frame[0]).collect();
    let raw_f0: Vec<f32> = rows.iter().map(|frame| frame[1]).collect();
    let raw_logits = &shape_logits.values;
    let f0_valid = |value: f32| value.is_finite() && value > 0.0;
    let finite = |value: f32| value.is_finite();

    let mut repair = ExcitationRepair {
        frames: physical.frames,
        ..Default::default()
    };
    let mut output = Vec::with_capacity(physical.frames);
    let mut logged = 0_usize;
    for (index, ((voiced_raw, f0_raw), &logit_raw)) in raw_voiced
        .iter()
        .zip(&raw_f0)
        .zip(raw_logits)
        .enumerate()
    {
        let control_raw = shape_controls[index];
        let voiced_invalid = !voiced_raw.is_finite();
        let f0_invalid = !f0_valid(*f0_raw);
        let logit_invalid = !logit_raw.is_finite();
        let control_invalid = !control_raw.is_finite();
        if voiced_invalid || f0_invalid || logit_invalid || control_invalid {
            if repair.first_frame.is_none() {
                repair.first_frame = Some(frame_offset.saturating_add(index));
            }
            if logged < 16 {
                logged += 1;
                eprintln!(
                    "[VokalEdit][vocoder-source] module=synthesis/stages/vocoder/source.rs frame={} f0={:.6} logit={:.6} voiced={:.6} control={:.6} f0_invalid={} logit_invalid={} voiced_invalid={} control_invalid={}",
                    frame_offset.saturating_add(index),
                    f0_raw,
                    logit_raw,
                    voiced_raw,
                    control_raw,
                    f0_invalid,
                    logit_invalid,
                    voiced_invalid,
                    control_invalid
                );
            }
        }
        let voiced = if voiced_invalid {
            repair.voiced += 1;
            nearest_valid(&raw_voiced, index, finite).unwrap_or(0.0)
        } else {
            *voiced_raw
        };
        let mut f0_hz = if f0_invalid {
            repair.f0 += 1;
            nearest_valid(&raw_f0, index, f0_valid).unwrap_or(440.0)
        } else {
            *f0_raw
        };
        if !f0_hz.is_finite() || f0_hz <= 0.0 {
            f0_hz = 440.0;
        }
        f0_hz = f0_hz.clamp(1.0, 20_000.0);
        let logit = if logit_invalid {
            repair.logit += 1;
            if logit_raw.is_infinite() {
                if logit_raw.is_sign_positive() { 32.0 } else { -32.0 }
            } else {
                nearest_valid(raw_logits, index, finite).unwrap_or(0.0)
            }
        } else {
            logit_raw
        };
        let logit = if logit.is_finite() { logit } else { 0.0 };
        let control = if control_invalid {
            repair.control += 1;
            0.0
        } else {
            control_raw
        };
        let mut shape: f32 = (0.1 + 2.9 / (1.0 + (-logit).exp())).clamp(0.1, 3.0);
        shape += control
            * if control > 0.0 {
                3.0 - shape
            } else {
                shape - 0.1
            };
        output.push(ExcitationFrame {
            f0_hz,
            shape: shape.clamp(0.1, 3.0),
            voiced: voiced >= 0.5,
        });
    }
    Ok((output, repair))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn physical(frames: &[(f32, f32)]) -> Sequence {
        let mut values = vec![0.0; frames.len() * CHANNELS];
        for (index, (voiced, f0)) in frames.iter().enumerate() {
            values[index * CHANNELS] = *voiced;
            values[index * CHANNELS + 1] = *f0;
        }
        Sequence::new(frames.len(), CHANNELS, values).unwrap()
    }

    #[test]
    fn r3_boundary_nonfinite_logit_and_f0_are_repaired_without_silence() {
        let input = physical(&[(1.0, 261.63), (1.0, f32::NAN), (1.0, 0.0), (1.0, -10.0)]);
        let logits = Sequence::new(
            4,
            1,
            vec![f32::INFINITY, f32::NAN, f32::NEG_INFINITY, 0.5],
        )
        .unwrap();
        let (frames, report) =
            excitation_frames_report(&input, &logits, &[0.0; 4], 1_234).unwrap();
        assert_eq!(frames.len(), 4);
        assert_eq!(report.first_frame, Some(1_234));
        assert_eq!(report.f0, 3);
        assert_eq!(report.logit, 3);
        assert!(frames.iter().all(|frame| frame.f0_hz.is_finite() && frame.f0_hz > 0.0));
        assert!(frames.iter().all(|frame| frame.shape.is_finite()));
        assert_eq!(frames[0].f0_hz, 261.63);
        assert_eq!(frames[1].f0_hz, 261.63);
        assert!(frames[0].shape > frames[2].shape);
    }

    #[test]
    fn healthy_r3_frames_stay_unchanged() {
        let input = physical(&[(1.0, 220.0), (0.0, 330.0)]);
        let logits = Sequence::new(2, 1, vec![0.25, -0.5]).unwrap();
        let controls = [0.0, 0.0];
        let (frames, report) =
            excitation_frames_report(&input, &logits, &controls, 0).unwrap();
        assert_eq!(report, ExcitationRepair { frames: 2, ..Default::default() });
        let plain = excitation_frames(&input, &logits, &controls).unwrap();
        assert_eq!(plain.len(), frames.len());
        for (left, right) in frames.iter().zip(&plain) {
            assert_eq!(left.f0_hz, right.f0_hz);
            assert_eq!(left.shape, right.shape);
            assert_eq!(left.voiced, right.voiced);
        }
        assert_eq!(frames[0].f0_hz, 220.0);
        assert_eq!(frames[1].f0_hz, 330.0);
        assert!(!frames[1].voiced);
    }
}
