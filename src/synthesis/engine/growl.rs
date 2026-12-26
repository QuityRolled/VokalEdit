//! Growl rework: a pitch-locked second voice built from the sung pitch.
//!
//! The growl layer is not added noise. A periodic source at f0/2 (with a
//! smaller f0 and f0/3 mix) is driven by the note's pitch contour, smoothed
//! period jitter and shimmer follow Roughness, and the source is shaped by a
//! soft nonlinearity before it gets the dry vowel's spectral envelope with
//! lowered formants. The result is a rough voice in the same tuning and vowel
//! as the sung note. No broadband noise is added, so high frequencies do not
//! rise.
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
const STFT_SMOOTH_BINS: isize = 12;
const JITTER_SEGMENT: usize = 1024;
const FALLBACK_F0: f32 = 110.0;
const HF_KNEE_HZ: f64 = 7500.0;
const HF_ROLLOFF_HZ: f64 = 1200.0;
const JITTER_SEED: u32 = 0x47_52_4F_57;
const SHIMMER_SEED: u32 = 0x53_48_49_4D;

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

    // The periodic growl source follows the note's f0 contour, including
    // vibrato, pitch curves and bends. The harmonic subphase is derived from
    // the accumulated base phase, so f0/2 and f0/3 stay phase-locked to the
    // base period instead of running free.
    let mut source = vec![0.0_f32; frames];
    let mut phase = 0.0_f64;
    for (block_index, block) in blocks.iter().enumerate() {
        let next = blocks.get(block_index + 1).unwrap_or(block);
        let start = block_index * CONTROL_BLOCK;
        let end = (start + CONTROL_BLOCK).min(frames);
        for frame in start..end {
            let fraction = if end > start {
                (frame - start) as f64 / (end - start) as f64
            } else {
                0.0
            };
            let f0 = f64::from(block.f0) * (1.0 - fraction) + f64::from(next.f0) * fraction;
            let roughness = f64::from(block.roughness);
            let depth = f64::from(block.pitch_depth);
            let jitter = roughness * 0.015 * smooth_noise(frame, JITTER_SEED);
            phase += TAU * f0 * (1.0 + jitter) / rate;
            // 6 base periods keep f0, f0/2 and f0/3 phases continuous.
            if phase >= TAU * 6.0 {
                phase -= TAU * 6.0;
            }
            let base = phase.sin();
            let sub2 = 2.0 * (phase / (2.0 * TAU)).fract() - 1.0;
            let sub3 = 2.0 * (phase / (3.0 * TAU)).fract() - 1.0;
            let weight_f0 = 0.65 * (1.0 - 0.7 * depth);
            let weight_sub2 = 0.45 + 0.85 * depth;
            let weight_sub3 = 0.35 * roughness * depth;
            let excitation =
                weight_f0 * base + weight_sub2 * sub2 + weight_sub3 * sub3;
            let drive = 1.2 + 2.2 * roughness + f64::from(block.amount);
            // Nonlinearity on the periodic layer only, before formant shaping.
            let shaped = (drive * excitation).tanh() / drive.tanh();
            let shimmer = 1.0 + roughness * 0.22 * smooth_noise(frame, SHIMMER_SEED);
            source[frame] = (shaped * shimmer) as f32;
        }
    }

    let growl = formant_layer(
        &source,
        &components.primary,
        channels,
        frames,
        start_seconds,
        curves,
        &rate,
    )?;

    let mut dry_energy = 0.0_f64;
    let mut wet_energy = 0.0_f64;
    let mut dry_primary_energy = 0.0_f64;
    for (block_index, block) in blocks.iter().enumerate() {
        if !block.active() {
            continue;
        }
        let start = block_index * CONTROL_BLOCK;
        let end = (start + CONTROL_BLOCK).min(frames);
        for frame in start..end {
            for channel in 0..channels {
                let index = frame * channels + channel;
                let dry = f64::from(components.primary[index]);
                let wet = f64::from(growl[index]);
                dry_primary_energy += dry * dry;
                dry_energy += dry * dry;
                wet_energy += wet * wet;
            }
        }
    }
    if dry_primary_energy <= 1e-12 {
        return Ok(false);
    }
    let wet_gain = if wet_energy > 1e-12 {
        ((dry_energy / wet_energy).sqrt()).clamp(0.35, 2.5) as f32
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
        for frame in start..end {
            for channel in 0..channels {
                let index = frame * channels + channel;
                let dry = components.primary[index];
                let layer = growl[index] * wet_gain;
                let pitched = dry * (1.0 - mix) + layer * mix;
                let noise = components.secondary[index];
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

/// Smooth pseudo-random value in -1..=1. Each segment uses a cubic fade to the
/// next value, so period length and amplitude change slowly and never click.
fn smooth_noise(index: usize, seed: u32) -> f64 {
    let segment = index / JITTER_SEGMENT;
    let t = (index % JITTER_SEGMENT) as f64 / JITTER_SEGMENT as f64;
    let a = hash_signed(segment, seed);
    let b = hash_signed(segment + 1, seed);
    let fade = t * t * (3.0 - 2.0 * t);
    a + (b - a) * fade
}

fn hash_signed(index: usize, seed: u32) -> f64 {
    let mut value = (index as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (u64::from(seed)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value ^= value >> 30;
    value = value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 31;
    (value as f64 / u64::MAX as f64) * 2.0 - 1.0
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

fn lowpass_gain(frequency: f64) -> f64 {
    if frequency <= HF_KNEE_HZ {
        1.0
    } else {
        let q = (frequency - HF_KNEE_HZ) / HF_ROLLOFF_HZ;
        1.0 / (1.0 + q * q)
    }
}

/// Impose the dry vowel's spectral envelope, shifted down by Pitch depth, on
/// the periodic growl source. The source keeps its own harmonic phases and
/// pitch period; only the vowel colour moves. A gentle top roll-off removes
/// any fizz above the voice band.
fn formant_layer(
    source: &[f32],
    dry: &[f32],
    channels: usize,
    frames: usize,
    start_seconds: f64,
    curves: &PreparedAutomation,
    rate: &f64,
) -> Result<Vec<f32>> {
    let mut planner = FftPlanner::<f64>::new();
    let forward = planner.plan_fft_forward(STFT_SIZE);
    let inverse = planner.plan_fft_inverse(STFT_SIZE);
    let window: Vec<f64> = (0..STFT_SIZE)
        .map(|index| 0.5 - 0.5 * (TAU * index as f64 / (STFT_SIZE - 1) as f64).cos())
        .collect();
    let bins = STFT_SIZE / 2 + 1;
    let inverse_scale = 1.0 / STFT_SIZE as f64;
    let lowpass: Vec<f64> = (0..bins)
        .map(|bin| lowpass_gain(bin as f64 * rate / STFT_SIZE as f64))
        .collect();
    let mut output = vec![0.0_f32; frames * channels];

    for channel in 0..channels {
        let mut ch_out = vec![0.0_f64; frames];
        let mut weights = vec![0.0_f64; frames];
        let mut dry_buffer = vec![Complex::new(0.0, 0.0); STFT_SIZE];
        let mut src_buffer = vec![Complex::new(0.0, 0.0); STFT_SIZE];
        let mut dry_log = vec![0.0_f64; bins];
        let mut src_log = vec![0.0_f64; bins];
        let mut dry_smooth = vec![0.0_f64; bins];
        let mut src_smooth = vec![0.0_f64; bins];
        let mut prefix = vec![0.0_f64; bins + 1];
        let mut gain = vec![1.0_f64; bins];
        let mut frame_index = 0_usize;
        loop {
            let origin = frame_index as isize * STFT_HOP as isize - (STFT_SIZE / 2) as isize;
            if origin >= frames as isize {
                break;
            }
            let center = frame_index * STFT_HOP;
            let time = start_seconds + center as f64 / *rate;
            let amount = f64::from(read_control(curves, "growl_amount", time, 0.0)?);
            let roughness = f64::from(read_control(curves, "growl_roughness", time, 0.5)?);
            let depth = f64::from(read_control(curves, "growl_pitch_depth", time, 0.5)?);
            let shift = if amount > 0.0 {
                (1.0 - amount * (0.04 + 0.16 * depth + 0.06 * roughness)).clamp(0.68, 0.99)
            } else {
                1.0
            };
            for (offset, (dry_slot, src_slot)) in dry_buffer
                .iter_mut()
                .zip(src_buffer.iter_mut())
                .enumerate()
            {
                let position = origin + offset as isize;
                let (dry_value, src_value) = if position >= 0 && position < frames as isize {
                    let index = position as usize;
                    (
                        f64::from(dry[index * channels + channel]),
                        f64::from(source[index]),
                    )
                } else {
                    (0.0, 0.0)
                };
                *dry_slot = Complex::new(dry_value * window[offset], 0.0);
                *src_slot = Complex::new(src_value * window[offset], 0.0);
            }
            forward.process(&mut dry_buffer);
            forward.process(&mut src_buffer);
            for index in 0..bins {
                dry_log[index] = (dry_buffer[index].norm() + 1e-9).ln();
                src_log[index] = (src_buffer[index].norm() + 1e-9).ln();
            }
            prefix[0] = 0.0;
            for index in 0..bins {
                prefix[index + 1] = prefix[index] + dry_log[index];
            }
            for index in 0..bins {
                let low = (index as isize - STFT_SMOOTH_BINS).max(0) as usize;
                let high = (index as isize + STFT_SMOOTH_BINS).min((bins - 1) as isize) as usize;
                dry_smooth[index] = (prefix[high + 1] - prefix[low]) / (high - low + 1) as f64;
            }
            prefix[0] = 0.0;
            for index in 0..bins {
                prefix[index + 1] = prefix[index] + src_log[index];
            }
            for index in 0..bins {
                let low = (index as isize - STFT_SMOOTH_BINS).max(0) as usize;
                let high = (index as isize + STFT_SMOOTH_BINS).min((bins - 1) as isize) as usize;
                src_smooth[index] = (prefix[high + 1] - prefix[low]) / (high - low + 1) as f64;
            }
            for index in 0..bins {
                if dry_smooth[index] < -15.0 {
                    gain[index] = 0.0;
                    continue;
                }
                let target = if shift < 1.0 {
                    let source_index = (index as f64 / shift).min((bins - 1) as f64);
                    let first = source_index.floor() as usize;
                    let second = (first + 1).min(bins - 1);
                    let fraction = source_index - first as f64;
                    dry_smooth[first] * (1.0 - fraction) + dry_smooth[second] * fraction
                } else {
                    dry_smooth[index]
                };
                let value = (target - src_smooth[index]).exp().clamp(1e-6, 6.0);
                gain[index] = value * lowpass[index];
            }
            for index in 0..STFT_SIZE {
                let bin = index.min(STFT_SIZE - index);
                src_buffer[index] *= gain[bin];
            }
            inverse.process(&mut src_buffer);
            for (offset, slot) in src_buffer.iter().enumerate() {
                let position = origin + offset as isize;
                if position >= 0 && position < frames as isize {
                    let sample = position as usize;
                    let window_value = window[offset];
                    ch_out[sample] += slot.re * inverse_scale * window_value;
                    weights[sample] += window_value * window_value;
                }
            }
            frame_index += 1;
        }
        for sample in 0..frames {
            let value = if weights[sample] > 1e-12 {
                ch_out[sample] / weights[sample]
            } else {
                0.0
            };
            output[sample * channels + channel] = value as f32;
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Automation, QUARTER};
    use crate::synthesis::{
        audio::ChannelLayout,
        experiments::GrowlPreset,
        plan::{GlobalBlick, OwnerInput, TempoMapping, TempoPoint, VoiceInput},
        score::FRAME_SECONDS,
        stages::f0::statistics::SamplerStatistics,
    };
    use std::collections::BTreeMap;
    use std::f64::consts::TAU as TEST_TAU;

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

    fn preset_curves(preset: GrowlPreset) -> PreparedAutomation {
        let controls = preset.controls();
        curves(
            f64::from(controls.amount) / 100.0,
            f64::from(controls.roughness) / 100.0,
            f64::from(controls.pitch_depth) / 100.0,
            f64::from(controls.mix) / 100.0,
        )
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

    fn pitch_contour(frames: usize, base_hz: f64, vibrato_cents: f64) -> PitchResult {
        let mut pitch = Vec::with_capacity(frames);
        for frame in 0..frames {
            let time = frame as f64 * FRAME_SECONDS;
            let semitones = (vibrato_cents / 100.0) * (TEST_TAU * 5.0 * time).sin();
            let hz = base_hz * 2.0_f64.powf(semitones / 12.0);
            pitch.push((69.0 + 12.0 * (hz / 440.0).log2()) as f32);
        }
        PitchResult {
            frame_seconds: FRAME_SECONDS,
            pitch,
            predicted_controls: SamplerStatistics {
                slope: Vec::new(),
                offset: Vec::new(),
            },
        }
    }

    fn components() -> PcmComponents {
        let frames = SAMPLE_RATE as usize;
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

    fn render_with(curves: &PreparedAutomation, pitch: &PitchResult) -> Vec<f32> {
        let mut processed = components();
        assert!(apply_with_curves(&mut processed, Some(curves), 0.0, Some(pitch)).unwrap());
        rendered(&processed)
    }

    fn rms(samples: &[f32]) -> f64 {
        (samples.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>()
            / samples.len().max(1) as f64)
            .sqrt()
    }

    /// Normalized autocorrelation lag near the expected period, with parabolic
    /// interpolation, used as an f0 estimate for a short window.
    fn estimate_hz(samples: &[f32], expected_hz: f64) -> f64 {
        let rate = f64::from(SAMPLE_RATE);
        let min_lag = ((rate / (expected_hz * 1.5)).floor() as usize).max(1);
        let max_lag = ((rate / (expected_hz / 1.5)).ceil() as usize).min(samples.len() / 2);
        let mut best_lag = min_lag;
        let mut best = f64::NEG_INFINITY;
        let mut score = vec![0.0_f64; max_lag + 2];
        for lag in min_lag..=max_lag + 1 {
            let mut numerator = 0.0_f64;
            let mut left = 0.0_f64;
            let mut right = 0.0_f64;
            for index in 0..samples.len() - lag {
                let a = f64::from(samples[index]);
                let b = f64::from(samples[index + lag]);
                numerator += a * b;
                left += a * a;
                right += b * b;
            }
            let value = numerator / (left * right).sqrt().max(1e-12);
            score[lag] = value;
            if lag <= max_lag && value > best {
                best = value;
                best_lag = lag;
            }
        }
        let refined = if best_lag > min_lag && best_lag < max_lag {
            let a = score[best_lag - 1];
            let b = score[best_lag];
            let c = score[best_lag + 1];
            let denominator = a - 2.0 * b + c;
            let offset = if denominator.abs() > 1e-12 {
                0.5 * (a - c) / denominator
            } else {
                0.0
            };
            best_lag as f64 + offset.clamp(-0.5, 0.5)
        } else {
            best_lag as f64
        };
        rate / refined
    }

    fn band_energy(samples: &[f32], low_hz: f64, high_hz: f64) -> f64 {
        let size = 4096usize;
        let start = samples.len() / 2 - size / 2;
        let mut planner = FftPlanner::<f64>::new();
        let fft = planner.plan_fft_forward(size);
        let mut buffer = vec![Complex::new(0.0, 0.0); size];
        for (index, slot) in buffer.iter_mut().enumerate() {
            let window = 0.5
                - 0.5 * (TEST_TAU * index as f64 / (size - 1) as f64).cos();
            *slot = Complex::new(f64::from(samples[start + index]) * window, 0.0);
        }
        fft.process(&mut buffer);
        let rate = f64::from(SAMPLE_RATE);
        let mut energy = 0.0_f64;
        for (bin, value) in buffer.iter().enumerate().take(size / 2 + 1) {
            let frequency = bin as f64 * rate / size as f64;
            if frequency >= low_hz && frequency <= high_hz {
                energy += value.norm_sqr();
            }
        }
        energy / size as f64
    }

    /// Energy at one frequency (Goertzel-style DFT sum) used for the
    /// subharmonic ratio at f0/2 versus f0.
    fn tone_energy(samples: &[f32], frequency: f64) -> f64 {
        let rate = f64::from(SAMPLE_RATE);
        let start = samples.len() / 4;
        let end = samples.len() * 3 / 4;
        let mut real = 0.0_f64;
        let mut imag = 0.0_f64;
        let omega = TEST_TAU * frequency / rate;
        for (offset, &sample) in samples[start..end].iter().enumerate() {
            let phase = omega * offset as f64;
            real += f64::from(sample) * phase.cos();
            imag += f64::from(sample) * phase.sin();
        }
        (real * real + imag * imag) / (end - start).pow(2) as f64
    }

    fn period_variation(samples: &[f32], expected_hz: f64) -> f64 {
        let rate = f64::from(SAMPLE_RATE);
        let window = 4800usize;
        let mut periods = Vec::new();
        let mut start = 2000usize;
        while start + window <= samples.len() - 2000 && periods.len() < 8 {
            let hz = estimate_hz(&samples[start..start + window], expected_hz);
            periods.push(rate / hz);
            start += window / 2;
        }
        let mean = periods.iter().sum::<f64>() / periods.len().max(1) as f64;
        (periods
            .iter()
            .map(|period| (period - mean).powi(2))
            .sum::<f64>()
            / periods.len().max(1) as f64)
            .sqrt()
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
    fn growl_layer_is_pitch_locked_to_half_f0_on_steady_note() {
        let pitch = pitch_at(200.0, 256);
        let wet = render_with(&curves(1.0, 0.0, 1.0, 1.0), &pitch);
        let window = &wet[12000..16800];
        let estimated = estimate_hz(window, 100.0);
        let cents = 1200.0 * (estimated / 100.0).log2();
        assert!(
            cents.abs() < 8.0,
            "growl f0 must follow f0/2; got {estimated:.2} Hz ({cents:.1} cents)"
        );
    }

    #[test]
    fn growl_layer_follows_vibrato_at_half_f0() {
        let pitch = pitch_contour(256, 200.0, 50.0);
        let wet = render_with(&curves(1.0, 0.15, 1.0, 1.0), &pitch);
        let rate = f64::from(SAMPLE_RATE);
        for center in [12000usize, 24000, 36000] {
            let window = &wet[center - 2400..center + 2400];
            let time = center as f64 / rate;
            let semitones = 0.5 * (TEST_TAU * 5.0 * time).sin();
            let expected = 200.0 * 2.0_f64.powf(semitones / 12.0) / 2.0;
            let estimated = estimate_hz(window, expected);
            let cents = 1200.0 * (estimated / expected).log2();
            assert!(
                cents.abs() < 20.0,
                "growl f0 must follow vibrato/2; expected {expected:.2} Hz, got {estimated:.2} Hz ({cents:.1} cents)"
            );
        }
    }

    #[test]
    fn growl_does_not_raise_high_frequency_broadband_energy() {
        let pitch = pitch_at(200.0, 64);
        let original = components();
        let dry = rendered(&original);
        let wet = render_with(&curves(1.0, 1.0, 1.0, 1.0), &pitch);
        let dry_high = band_energy(&dry, 8000.0, 20000.0);
        let wet_high = band_energy(&wet, 8000.0, 20000.0);
        assert!(
            wet_high <= dry_high * 1.05 + 1e-8,
            "growl added high-frequency broadband energy: dry={dry_high:e}, wet={wet_high:e}"
        );
        let _ = rms(&dry);
    }

    #[test]
    fn growl_presets_are_clearly_different() {
        let pitch = pitch_at(200.0, 256);
        let outputs: Vec<Vec<f32>> = GrowlPreset::ALL
            .iter()
            .map(|preset| render_with(&preset_curves(*preset), &pitch))
            .collect();
        for first in 0..outputs.len() {
            for second in first + 1..outputs.len() {
                let difference = rms(
                    &outputs[first]
                        .iter()
                        .zip(&outputs[second])
                        .map(|(&a, &b)| a - b)
                        .collect::<Vec<_>>(),
                );
                assert!(
                    difference > 0.005,
                    "presets {:?} and {:?} must sound different; difference={difference}",
                    GrowlPreset::ALL[first],
                    GrowlPreset::ALL[second]
                );
            }
        }
        let subharmonic_ratio = |samples: &[f32]| {
            let base = tone_energy(samples, 200.0);
            let half = tone_energy(samples, 100.0);
            half / base.max(1e-12)
        };
        let light_ratio = subharmonic_ratio(&outputs[0]);
        let heavy_ratio = subharmonic_ratio(&outputs[2]);
        let false_cord_ratio = subharmonic_ratio(&outputs[3]);
        assert!(
            heavy_ratio > light_ratio && false_cord_ratio > light_ratio,
            "heavier presets must add more f0/2 energy: light={light_ratio:.3}, heavy={heavy_ratio:.3}, false-cord={false_cord_ratio:.3}"
        );
        let light_jitter = period_variation(&outputs[0], 100.0);
        let false_cord_jitter = period_variation(&outputs[3], 100.0);
        assert!(
            false_cord_jitter > light_jitter * 1.25,
            "false-cord must have more period jitter than light: light={light_jitter:.3}, false-cord={false_cord_jitter:.3}"
        );
    }

    #[test]
    fn growl_reads_automation_values_at_the_right_time() {
        let pitch = pitch_at(200.0, 256);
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
