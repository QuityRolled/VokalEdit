//! Growl audio effect. The pitch stage adds a slow pitch wobble; this stage
//! turns growl amplitude into the rough, noisy and distorted timbre expected
//! from a growl. At amplitude 0 it leaves every sample untouched.

use super::PcmComponents;
use crate::synthesis::{
    score::{PreparedPhrase, PreparedAutomation, SAMPLE_RATE},
    voice::{Result, VoiceError},
};

const CONTROL_BLOCK: usize = 32;

pub(in crate::synthesis::engine) fn apply(
    components: &mut PcmComponents,
    phrase: &PreparedPhrase,
) -> Result<bool> {
    apply_with_curves(components, phrase.automation.as_ref())
}

pub(in crate::synthesis::engine) fn apply_with_curves(
    components: &mut PcmComponents,
    curves: Option<&PreparedAutomation>,
) -> Result<bool> {
    let Some(curves) = curves.filter(|c| c.has("growl_amplitude")) else {
        return Ok(false);
    };
    let channels = components.layout.channels();
    if components.primary.len() != components.secondary.len()
        || !components.primary.len().is_multiple_of(channels)
    {
        return Err(VoiceError::new("Invalid growl audio component layout"));
    }
    let frames = components.primary.len() / channels;
    if frames == 0 {
        return Ok(false);
    }
    let rate = f64::from(SAMPLE_RATE);
    let mut primary = components.primary.to_vec();
    let mut secondary = components.secondary.to_vec();
    let mut amplitude = 0.0_f64;
    let mut frequency = 60.0_f64;
    let mut phase = 0.0_f64;
    let mut noise = 0.0_f32;
    let mut changed = false;

    for frame in 0..frames {
        if frame % CONTROL_BLOCK == 0 {
            let time = components.start_seconds + frame as f64 / rate;
            amplitude = f64::from(curves.value("growl_amplitude", time, 0.0)).clamp(0.0, 1.0);
            frequency = f64::from(curves.value("growl_frequency", time, 60.0)).clamp(30.0, 90.0);
            if !amplitude.is_finite() || !frequency.is_finite() {
                return Err(VoiceError::new("Invalid growl audio controls"));
            }
        }
        phase += std::f64::consts::TAU * frequency / rate;
        if phase > std::f64::consts::TAU {
            phase -= std::f64::consts::TAU;
        }
        if amplitude == 0.0 {
            continue;
        }
        changed = true;
        let amp = amplitude as f32;
        let p = phase as f32;
        let wobble = 0.5 + 0.5 * (0.7 * p.sin() + 0.3 * (2.0 * p).sin());
        let modulation = 1.0 - 0.6 * amp * wobble;
        let drive = 1.0 + 5.0 * amp;
        let drive_norm = drive.tanh().max(0.1);
        let noise_gain = 0.25 * amp;
        let mut seed = (frame as u32)
            .wrapping_mul(0x9E37_79B1)
            ^ (frequency as u32).wrapping_mul(0x85EB_CA6B);
        seed ^= seed >> 16;
        seed = seed.wrapping_mul(0x7FEB_352D);
        seed ^= seed >> 15;
        let white = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        noise = 0.35 * white + 0.65 * noise;
        for channel in 0..channels {
            let index = frame * channels + channel;
            let dry = primary[index];
            let shaped = (dry * drive).tanh() / drive_norm;
            let wet = (0.55 * dry + 0.45 * shaped) * modulation
                + noise * noise_gain * (0.2 + 0.8 * dry.abs().min(1.0));
            primary[index] = wet;
            secondary[index] = secondary[index] * modulation + noise * noise_gain * 0.6;
        }
    }
    if !changed {
        return Ok(false);
    }
    if primary
        .iter()
        .chain(&secondary)
        .any(|value| !value.is_finite())
    {
        return Err(VoiceError::new("Growl produced non-finite audio samples"));
    }
    components.primary = primary.into();
    components.secondary = secondary.into();
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Automation, QUARTER};
    use crate::synthesis::{
        audio::ChannelLayout,
        plan::{GlobalBlick, OwnerInput, TempoMapping, TempoPoint, VoiceInput},
    };
    use std::collections::BTreeMap;

    fn curves(amplitude: f64) -> PreparedAutomation {
        let mut automation = BTreeMap::new();
        automation.insert(
            "growl_amplitude".into(),
            Automation {
                mode: "linear".into(),
                points: vec![(0, amplitude), (QUARTER, amplitude)],
                extra: Default::default(),
            },
        );
        automation.insert(
            "growl_frequency".into(),
            Automation {
                mode: "linear".into(),
                points: vec![(0, 60.0), (QUARTER, 60.0)],
                extra: Default::default(),
            },
        );
        let input = OwnerInput {
            experiments: Default::default(),
            group_id: String::new(),
            content_offset: GlobalBlick(0),
            visible_begin: GlobalBlick(0),
            visible_end: None,
            section_bounds: None,
            pitch_offset: 0,
            notes: Vec::new(),
            automation,
            pitch_controls: Vec::new(),
            system_pitch_delta: None,
            group_options: Default::default(),
            voice: VoiceInput {
                auto_pronunciation_adjustments: false,
                track_default_is_self: true,
                model_source_identity: None,
                database: Default::default(),
                instance_options: Default::default(),
                track_default_database: Default::default(),
                track_default_options: Default::default(),
                track_options: Default::default(),
                dictionary: None,
            },
            tempo: TempoMapping {
                origin_seconds: 0.0,
                points: vec![TempoPoint {
                    position: GlobalBlick(0),
                    bpm: 120.0,
                }],
                extensions: Default::default(),
                event_extensions: Vec::new(),
            },
            sample_rate: SAMPLE_RATE,
            output_options: Default::default(),
            project_options: Default::default(),
        };
        PreparedAutomation::new(&input).expect("growl automation")
    }

    fn components() -> PcmComponents {
        let frames = 4800usize;
        let primary: Vec<f32> = (0..frames)
            .map(|i| {
                let t = i as f32 / SAMPLE_RATE as f32;
                0.25 * (std::f32::consts::TAU * 220.0 * t).sin()
            })
            .collect();
        let secondary = vec![0.05_f32; frames];
        PcmComponents {
            start_seconds: 0.0,
            layout: ChannelLayout::Mono,
            primary: primary.into(),
            secondary: secondary.into(),
        }
    }

    #[test]
    fn growl_amplitude_changes_rendered_audio_and_zero_is_noop() {
        let original = components();
        let dry_primary: Vec<f32> = original.primary.to_vec();
        let dry_secondary: Vec<f32> = original.secondary.to_vec();

        let mut silent = original.clone();
        let zero = curves(0.0);
        assert!(!apply_with_curves(&mut silent, Some(&zero)).unwrap());
        assert_eq!(silent.primary.to_vec(), dry_primary);
        assert_eq!(silent.secondary.to_vec(), dry_secondary);

        let mut loud = original;
        let loud_curves = curves(0.9);
        assert!(apply_with_curves(&mut loud, Some(&loud_curves)).unwrap());
        let diff_energy: f64 = loud
            .primary
            .iter()
            .zip(&dry_primary)
            .map(|(&wet, &dry)| f64::from(wet - dry).powi(2))
            .sum();
        assert!(
            diff_energy > 0.01,
            "growl must audibly change the rendered audio, diff energy={diff_energy}"
        );
        assert!(loud.primary.iter().all(|value| value.is_finite()));
        assert!(loud.secondary.iter().all(|value| value.is_finite()));
        assert_ne!(loud.secondary.to_vec(), dry_secondary);
    }
}
