//! Growl v2 synthesis-output effect.
//!
//! The pitched component is driven with a subharmonic oscillator locked to the
//! sung pitch (period doubling), shaped with a soft saturator, and passed
//! through a pitch-preserving spectral-envelope formant shift. A controlled,
//! band-limited aperiodic noise layer adds the rough edge. The wet signal is
//! RMS-matched to the dry voice with one static gain, and a soft-knee limiter
//! keeps the published sum at or below full scale. There is no amplitude
//! pumping, and silence stays silent.
//!
//! Amount 0 or a missing growl amount curve leaves every sample untouched.

use super::PcmComponents;
use crate::synthesis::{
    score::{PreparedAutomation, PreparedPhrase, SAMPLE_RATE},
    stages::f0::PitchResult,
    voice::{Result, VoiceError},
};
use rustfft::{FftPlanner, num_complex::Complex};
use std::f64::consts::{PI, TAU};

const CONTROL_BLOCK: usize = 32;
const STFT_SIZE: usize = 2048;
const STFT_HOP: usize = STFT_SIZE / 4;
const STFT_SMOOTH_BINS: isize = 8;
const FALLBACK_F0: f32 = 110.0;

#[derive(Clone, Copy)]
struct BlockControl {
    amount: f32,
    roughness: f32,
    pitch_depth: f32,
    mix: f32,
    f0: f32,
}

impl BlockControl {
    fn active(self) -> bool {
        self.amount > 0.0 && self.mix > 0.0
    }
}

pub(in crate::synthesis::engine) fn apply(
    components: &mut PcmComponents,
    phrase: &PreparedPhrase,
    pitch: &PitchResult,
) -> Result<bool> {
    apply_with_curves(
        components,
        phrase.automation.as_ref(),
        phrase.start_seconds,
        Some(pitch),
    )
}

fn apply_with_curves(
    components: &mut PcmComponents,
    curves: Option<&PreparedAutomation>,
    start_seconds: f64,
    pitch: Option<&PitchResult>,
) -> Result<bool> {
    let Some(curves) = curves.filter(|curves| curves.has("growl_amount")) else {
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
    let blocks = (0..frames.div_ceil(CONTROL_BLOCK))
        .map(|block| {
            let time = start_seconds + (block * CONTROL_BLOCK) as f64 / rate;
            let amount = read_control(curves, "growl_amount", time, 0.0)?;
            let roughness = read_control(curves, "growl_roughness", time, 0.5)?;
            let pitch_depth = read_control(curves, "growl_pitch_depth", time, 0.5)?;
            let mix = read_control(curves, "growl_mix", time, 1.0)?;
            Ok(BlockControl {
                amount,
                roughness,
                pitch_depth,
                mix,
                f0: f0_at(pitch, start_seconds, time),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if !blocks.iter().any(|block| block.active()) {
        return Ok(false);
    }

    let mut wet_primary = components.primary.to_vec();
    let mut wet_secondary = components.secondary.to_vec();
    let attack = (1.0 - (-1.0 / (0.002 * rate)).exp()) as f32;
    let release = (1.0 - (-1.0 / (0.035 * rate)).exp()) as f32;
    let mut envelope = 0.0_f32;
    let mut sub_phase = 0.0_f64;
    let mut noise_states = vec![(0.0_f32, 0.0_f32); channels];

    for (block_index, block) in blocks.iter().enumerate() {
        let active = block.active();
        let start = block_index * CONTROL_BLOCK;
        let end = (start + CONTROL_BLOCK).min(frames);
        let gain = 1.0 + block.amount * (1.0 + 3.5 * block.roughness);
        let drive_norm = gain.tanh().max(0.1);
        let sub_gain = 0.45 * block.amount * block.pitch_depth;
        let noise_gain = 0.8 * block.amount * block.roughness;
        let noise_frequency = 1100.0 + 2600.0 * block.roughness;
        let coefficient = (2.0 * (PI * f64::from(noise_frequency) / rate).sin()) as f32;
        for frame in start..end {
            sub_phase += PI * f64::from(block.f0) / rate;
            if sub_phase >= TAU {
                sub_phase -= TAU;
            }
            let sub = (sub_phase.sin() as f32) + 0.25 * ((2.0 * sub_phase).sin() as f32);
            let mut level = 0.0_f32;
            for channel in 0..channels {
                let index = frame * channels + channel;
                level = level.max((components.primary[index] + components.secondary[index]).abs());
            }
            let coefficient_env = if level > envelope { attack } else { release };
            envelope += (level - envelope) * coefficient_env;
            for channel in 0..channels {
                let index = frame * channels + channel;
                let dry = components.primary[index];
                let breath = components.secondary[index];
                let white = white_noise(frame, channel);
                let (low, band) = &mut noise_states[channel];
                *low += coefficient * *band;
                let high = white - *low - 0.9 * *band;
                *band += coefficient * high;
                let filtered = *band;
                if active {
                    let driven_input = dry + sub * sub_gain * envelope;
                    let shaped = (gain * driven_input).tanh() / drive_norm;
                    wet_primary[index] = shaped;
                    let noise = if envelope > 1e-4 {
                        filtered * noise_gain * envelope
                    } else {
                        0.0
                    };
                    wet_secondary[index] = breath + noise;
                }
            }
        }
    }

    formant_shift(
        &mut wet_primary,
        channels,
        frames,
        start_seconds,
        curves,
    )?;

    let mut dry_energy = 0.0_f64;
    let mut wet_energy = 0.0_f64;
    for (block_index, block) in blocks.iter().enumerate() {
        if !block.active() {
            continue;
        }
        let start = block_index * CONTROL_BLOCK;
        let end = (start + CONTROL_BLOCK).min(frames);
        for index in start * channels..end * channels {
            let dry = f64::from(components.primary[index]);
            let wet = f64::from(wet_primary[index]);
            dry_energy += dry * dry;
            wet_energy += wet * wet;
        }
    }
    let wet_gain = if dry_energy > 1e-12 && wet_energy > 1e-12 {
        ((dry_energy / wet_energy).sqrt()).clamp(0.5, 2.0) as f32
    } else {
        1.0
    };

    let mut primary = components.primary.to_vec();
    let mut secondary = components.secondary.to_vec();
    for (block_index, block) in blocks.iter().enumerate() {
        if !block.active() {
            continue;
        }
        let start = block_index * CONTROL_BLOCK;
        let end = (start + CONTROL_BLOCK).min(frames);
        let mix = block.mix;
        for index in start * channels..end * channels {
            let pitched =
                components.primary[index] * (1.0 - mix) + wet_primary[index] * wet_gain * mix;
            let noise = components.secondary[index] * (1.0 - mix) + wet_secondary[index] * mix;
            let sum = pitched + noise;
            let limited = soft_limit(sum);
            if limited != sum {
                let scale = if sum.abs() > 1e-12 {
                    limited / sum
                } else {
                    0.0
                };
                primary[index] = pitched * scale;
                secondary[index] = noise * scale;
            } else {
                primary[index] = pitched;
                secondary[index] = noise;
            }
        }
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

fn read_control(curves: &PreparedAutomation, key: &str, time: f64, default: f32) -> Result<f32> {
    let value = f64::from(curves.value(key, time, default));
    if !value.is_finite() {
        return Err(VoiceError::new("Invalid growl audio controls"));
    }
    Ok(value.clamp(0.0, 1.0) as f32)
}

fn f0_at(pitch: Option<&PitchResult>, start_seconds: f64, time: f64) -> f32 {
    let Some(pitch) = pitch else {
        return FALLBACK_F0;
    };
    if !pitch.frame_seconds.is_finite()
        || pitch.frame_seconds <= 0.0
        || pitch.pitch.is_empty()
    {
        return FALLBACK_F0;
    }
    let position = (time - start_seconds) / pitch.frame_seconds;
    if !position.is_finite() {
        return FALLBACK_F0;
    }
    let midi = if position <= 0.0 {
        pitch.pitch[0]
    } else {
        let index = position.floor();
        let first = (index as usize).min(pitch.pitch.len() - 1);
        let fraction = (position - index) as f32;
        if first + 1 < pitch.pitch.len() {
            pitch.pitch[first] * (1.0 - fraction) + pitch.pitch[first + 1] * fraction
        } else {
            pitch.pitch[first]
        }
    };
    if !midi.is_finite() {
        return FALLBACK_F0;
    }
    let hz = 440.0 * 2.0_f64.powf((f64::from(midi) - 69.0) / 12.0);
    if hz.is_finite() {
        (hz as f32).clamp(30.0, 1200.0)
    } else {
        FALLBACK_F0
    }
}

fn white_noise(frame: usize, channel: usize) -> f32 {
    let mut value = (frame as u32)
        .wrapping_mul(0x9E37_79B1)
        ^ (channel as u32 + 1).wrapping_mul(0x85EB_CA6B)
        ^ 0x27D4_EB2D;
    value ^= value >> 16;
    value = value.wrapping_mul(0x7FEB_352D);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846C_A68B);
    value ^= value >> 16;
    (value as f32 / u32::MAX as f32) * 2.0 - 1.0
}

fn soft_limit(value: f32) -> f32 {
    const KNEE: f32 = 0.95;
    const CEILING: f32 = 0.999;
    let magnitude = value.abs();
    if magnitude <= KNEE {
        value
    } else {
        let limited = KNEE + (CEILING - KNEE) * ((magnitude - KNEE) / (CEILING - KNEE)).tanh();
        limited.copysign(value)
    }
}

/// Shift the spectral envelope while keeping the harmonic frequencies and
/// their phases, so the sung pitch period is unchanged.
fn formant_shift(
    samples: &mut [f32],
    channels: usize,
    frames: usize,
    start_seconds: f64,
    curves: &PreparedAutomation,
) -> Result<()> {
    let rate = f64::from(SAMPLE_RATE);
    let mut planner = FftPlanner::<f64>::new();
    let forward = planner.plan_fft_forward(STFT_SIZE);
    let inverse = planner.plan_fft_inverse(STFT_SIZE);
    let window: Vec<f64> = (0..STFT_SIZE)
        .map(|index| {
            0.5 - 0.5 * (TAU * index as f64 / (STFT_SIZE - 1) as f64).cos()
        })
        .collect();
    let bins = STFT_SIZE / 2 + 1;
    let inverse_scale = 1.0 / STFT_SIZE as f64;

    for channel in 0..channels {
        let mut output = vec![0.0_f64; frames];
        let mut weights = vec![0.0_f64; frames];
        let mut buffer = vec![Complex::new(0.0, 0.0); STFT_SIZE];
        let mut log_mag = vec![0.0_f64; bins];
        let mut prefix = vec![0.0_f64; bins + 1];
        let mut smooth = vec![0.0_f64; bins];
        let mut gain = vec![1.0_f64; bins];
        let mut frame_index = 0_usize;
        loop {
            let origin =
                frame_index as isize * STFT_HOP as isize - (STFT_SIZE / 2) as isize;
            if origin >= frames as isize {
                break;
            }
            let center = frame_index * STFT_HOP;
            let time = start_seconds + center as f64 / rate;
            let amount = f64::from(read_control(curves, "growl_amount", time, 0.0)?);
            let roughness = f64::from(read_control(curves, "growl_roughness", time, 0.5)?);
            let shift = if amount > 0.0 {
                1.0 - amount * (0.07 + 0.04 * roughness)
            } else {
                1.0
            };
            buffer.fill(Complex::new(0.0, 0.0));
            for (offset, slot) in buffer.iter_mut().enumerate() {
                let position = origin + offset as isize;
                let value = if position >= 0 && position < frames as isize {
                    f64::from(samples[position as usize * channels + channel])
                } else {
                    0.0
                };
                *slot = Complex::new(value * window[offset], 0.0);
            }
            forward.process(&mut buffer);
            for (index, slot) in log_mag.iter_mut().enumerate() {
                *slot = (buffer[index].norm() + 1e-9).ln();
            }
            prefix[0] = 0.0;
            for index in 0..bins {
                prefix[index + 1] = prefix[index] + log_mag[index];
            }
            for index in 0..bins {
                let low = (index as isize - STFT_SMOOTH_BINS).max(0) as usize;
                let high = (index as isize + STFT_SMOOTH_BINS).min((bins - 1) as isize) as usize;
                smooth[index] = (prefix[high + 1] - prefix[low]) / (high - low + 1) as f64;
            }
            if shift < 1.0 {
                for index in 0..bins {
                    let source = (index as f64 / shift).min((bins - 1) as f64);
                    let first = source.floor() as usize;
                    let second = (first + 1).min(bins - 1);
                    let fraction = source - first as f64;
                    let target = smooth[first] * (1.0 - fraction) + smooth[second] * fraction;
                    gain[index] = (target - smooth[index]).exp().clamp(0.25, 4.0);
                }
            } else {
                gain.fill(1.0);
            }
            for index in 0..STFT_SIZE {
                let bin = index.min(STFT_SIZE - index);
                buffer[index] *= gain[bin];
            }
            inverse.process(&mut buffer);
            for (offset, slot) in buffer.iter().enumerate() {
                let position = origin + offset as isize;
                if position >= 0 && position < frames as isize {
                    let sample = position as usize;
                    let window_value = window[offset];
                    output[sample] += slot.re * inverse_scale * window_value;
                    weights[sample] += window_value * window_value;
                }
            }
            frame_index += 1;
        }
        for sample in 0..frames {
            let value = if weights[sample] > 1e-12 {
                output[sample] / weights[sample]
            } else {
                f64::from(samples[sample * channels + channel])
            };
            samples[sample * channels + channel] = value as f32;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Automation, QUARTER};
    use crate::synthesis::{
        audio::ChannelLayout,
        plan::{GlobalBlick, OwnerInput, TempoMapping, TempoPoint, VoiceInput},
        score::FRAME_SECONDS,
        stages::f0::statistics::SamplerStatistics,
    };
    use std::collections::BTreeMap;

    fn curves(amount: f64, roughness: f64, pitch_depth: f64, mix: f64) -> PreparedAutomation {
        let mut automation = BTreeMap::new();
        for (key, value) in [
            ("growl_amount", amount),
            ("growl_roughness", roughness),
            ("growl_pitch_depth", pitch_depth),
            ("growl_mix", mix),
        ] {
            automation.insert(
                key.into(),
                Automation {
                    mode: "linear".into(),
                    points: vec![(0, value), (QUARTER, value)],
                    extra: Default::default(),
                },
            );
        }
        prepared(automation)
    }

    fn prepared(automation: BTreeMap<String, Automation>) -> PreparedAutomation {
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

    fn pitch_at(hz: f32, frames: usize) -> PitchResult {
        let midi = 69.0 + 12.0 * (hz / 440.0).log2();
        PitchResult {
            frame_seconds: FRAME_SECONDS,
            pitch: vec![midi; frames],
            predicted_controls: SamplerStatistics {
                slope: Vec::new(),
                offset: Vec::new(),
            },
        }
    }

    fn components() -> PcmComponents {
        let frames = 9600usize;
        let rate = SAMPLE_RATE as f32;
        let primary: Vec<f32> = (0..frames)
            .map(|index| {
                let time = index as f32 / rate;
                let phase = std::f32::consts::TAU * 200.0 * time;
                0.35 * phase.sin() + 0.08 * (2.0 * phase).sin()
            })
            .collect();
        let secondary: Vec<f32> = (0..frames)
            .map(|index| {
                let time = index as f32 / rate;
                0.008 * (std::f32::consts::TAU * 100.0 * time).sin()
            })
            .collect();
        PcmComponents {
            start_seconds: 0.0,
            layout: ChannelLayout::Mono,
            primary: primary.into(),
            secondary: secondary.into(),
        }
    }

    fn rendered(components: &PcmComponents) -> Vec<f32> {
        components
            .primary
            .iter()
            .zip(components.secondary.iter())
            .map(|(&a, &b)| a + b)
            .collect()
    }

    #[test]
    fn growl_off_and_amount_zero_are_bit_identical() {
        let pitch = pitch_at(200.0, 64);
        let original = components();
        let dry_primary = original.primary.to_vec();
        let dry_secondary = original.secondary.to_vec();

        let mut off = original.clone();
        assert!(!apply_with_curves(&mut off, None, 0.0, Some(&pitch)).unwrap());
        assert_eq!(off.primary.to_vec(), dry_primary);
        assert_eq!(off.secondary.to_vec(), dry_secondary);

        let mut silent = original;
        let zero = curves(0.0, 0.9, 0.9, 1.0);
        assert!(!apply_with_curves(&mut silent, Some(&zero), 0.0, Some(&pitch)).unwrap());
        assert_eq!(silent.primary.to_vec(), dry_primary);
        assert_eq!(silent.secondary.to_vec(), dry_secondary);
    }

    #[test]
    fn growl_amplitude_changes_rendered_audio_without_exceeding_full_scale() {
        let pitch = pitch_at(200.0, 64);
        let original = components();
        let dry = rendered(&original);
        let mut loud = original;
        let loud_curves = curves(0.9, 0.8, 0.8, 0.9);
        assert!(apply_with_curves(&mut loud, Some(&loud_curves), 0.0, Some(&pitch)).unwrap());
        let wet = rendered(&loud);
        let diff_energy: f64 = wet
            .iter()
            .zip(&dry)
            .map(|(&wet, &dry)| f64::from(wet - dry).powi(2))
            .sum();
        assert!(
            diff_energy > 0.01,
            "growl must audibly change the rendered audio, diff energy={diff_energy}"
        );
        assert!(loud.primary.iter().all(|value| value.is_finite()));
        assert!(loud.secondary.iter().all(|value| value.is_finite()));
        assert!(wet.iter().all(|value| value.abs() <= 1.0));

        let frames = 4800usize;
        let rate = SAMPLE_RATE as f32;
        let hot = PcmComponents {
            start_seconds: 0.0,
            layout: ChannelLayout::Mono,
            primary: (0..frames)
                .map(|index| 0.98 * (std::f32::consts::TAU * 220.0 * index as f32 / rate).sin())
                .collect::<Vec<_>>()
                .into(),
            secondary: vec![0.02_f32; frames].into(),
        };
        let mut hot_wet = hot;
        let hot_curves = curves(1.0, 1.0, 1.0, 1.0);
        assert!(apply_with_curves(&mut hot_wet, Some(&hot_curves), 0.0, Some(&pitch)).unwrap());
        assert!(rendered(&hot_wet).iter().all(|value| value.abs() <= 1.0));
    }

    #[test]
    fn growl_preserves_the_original_pitch_period() {
        let pitch = pitch_at(200.0, 64);
        let mut processed = components();
        let processed_curves = curves(0.8, 0.7, 0.8, 0.9);
        assert!(apply_with_curves(&mut processed, Some(&processed_curves), 0.0, Some(&pitch)).unwrap());
        let wet = rendered(&processed);
        let period = (SAMPLE_RATE / 200) as usize;
        let begin = 1200usize;
        let end = wet.len() - period - 1200;
        let mut numerator = 0.0_f64;
        let mut left = 0.0_f64;
        let mut right = 0.0_f64;
        for index in begin..end {
            let a = f64::from(wet[index]);
            let b = f64::from(wet[index + period]);
            numerator += a * b;
            left += a * a;
            right += b * b;
        }
        let correlation = numerator / (left * right).sqrt().max(1e-12);
        assert!(
            correlation > 0.5,
            "growl must preserve the original pitch period, correlation={correlation}"
        );
    }

    #[test]
    fn growl_reads_automation_values_at_the_right_time() {
        let pitch = pitch_at(200.0, 64);
        let original = components();
        let rate = f64::from(SAMPLE_RATE);
        let switch = (QUARTER as f64 * 0.05 / 0.5).round() as i64;
        let mut automation = BTreeMap::new();
        automation.insert(
            "growl_amount".into(),
            Automation {
                mode: "linear".into(),
                points: vec![(0, 0.0), (switch, 0.0), (switch + 1, 1.0), (QUARTER, 1.0)],
                extra: Default::default(),
            },
        );
        automation.insert(
            "growl_roughness".into(),
            Automation {
                mode: "linear".into(),
                points: vec![(0, 0.6), (QUARTER, 0.6)],
                extra: Default::default(),
            },
        );
        automation.insert(
            "growl_pitch_depth".into(),
            Automation {
                mode: "linear".into(),
                points: vec![(0, 0.6), (QUARTER, 0.6)],
                extra: Default::default(),
            },
        );
        automation.insert(
            "growl_mix".into(),
            Automation {
                mode: "linear".into(),
                points: vec![(0, 0.8), (QUARTER, 0.8)],
                extra: Default::default(),
            },
        );
        let curves = prepared(automation);
        let mut processed = original.clone();
        assert!(apply_with_curves(&mut processed, Some(&curves), 0.0, Some(&pitch)).unwrap());
        let dry = rendered(&original);
        let wet = rendered(&processed);
        let switch_frame = (switch as f64 / QUARTER as f64 * 0.5 * rate) as usize;
        for index in 0..switch_frame.min(dry.len()) {
            assert_eq!(wet[index].to_bits(), dry[index].to_bits(), "dry before automation starts");
        }
        let changed = (switch_frame + 1000).min(dry.len() - 1);
        assert_ne!(wet[changed].to_bits(), dry[changed].to_bits());
    }
}
