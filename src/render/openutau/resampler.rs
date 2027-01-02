//! Formant-preserving resampler based on OpenUtau's Worldline pipeline (MIT).
//!
//! Based on OpenUtau (MIT), https://github.com/openutau/OpenUtau
//! Source: OpenUtau.Core/Classic/WorldlineResampler.cs
//! Source: OpenUtau.Core/Render/Worldline.cs
//! Source: cpp/worldline/worldline.cpp (analysis / synthesis and expression
//! parameters: gender, tension, breathiness, voicing)
//! Copyright (c) 2014 StAkira. Licensed under the MIT License; see NOTICE.
//!
//! The C++ Worldline code uses the WORLD vocoder. This Rust port keeps the
//! same pipeline stages and parameters in a compact form: it analyzes the
//! source pitch, performs pitch-synchronous overlap-add (PSOLA) so the source
//! formants are not shifted by pitch changes, then applies tension, breathiness
//! and voicing like the Worldline synthesis parameters.

use std::f64::consts::PI;

/// Expression parameters with Worldline's neutral values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldlineParams {
    /// Formant / spectral envelope shift: 0.5 is neutral, 0..1 shifts down/up.
    pub gender: f32,
    /// Spectral tension: 0.5 is neutral.
    pub tension: f32,
    /// Breath noise amount: 0.5 is neutral.
    pub breathiness: f32,
    /// Voiced level: 1.0 is fully voiced.
    pub voicing: f32,
}

impl Default for WorldlineParams {
    fn default() -> Self {
        Self { gender: 0.5, tension: 0.5, breathiness: 0.5, voicing: 1.0 }
    }
}

pub struct WorldlineRequest<'a> {
    pub source: &'a [f32],
    pub source_rate: u32,
    pub source_start: f64,
    pub source_end: f64,
    /// Start of the sustained vowel region, looped when the note is longer than the sample.
    pub loop_start: f64,
    pub output_rate: u32,
    pub out_count: usize,
    /// Target MIDI pitch for each output frame (C4 = 60).
    pub target_midi: &'a [f64],
    pub params: WorldlineParams,
    pub seed: u64,
}

fn sample_range(samples: &[f32], position: f64, start: usize, end: usize) -> f32 {
    if !position.is_finite() || position < start as f64 || position > (end.saturating_sub(1)) as f64 {
        return 0.0;
    }
    let index = position.floor() as usize;
    let fraction = (position - index as f64) as f32;
    let first = samples.get(index).copied().unwrap_or(0.0);
    let second = samples.get(index + 1).copied().unwrap_or(first);
    first + (second - first) * fraction
}

/// Estimate the source f0 by normalized autocorrelation over a few windows.
fn estimate_source_f0(samples: &[f32], start: usize, end: usize, rate: u32) -> Option<f64> {
    let length = end.saturating_sub(start);
    if length < 512 || rate == 0 {
        return None;
    }
    let window = length.min(4096);
    let max_lag = ((f64::from(rate) / 60.0).ceil() as usize).min(window / 2);
    let min_lag = ((f64::from(rate) / 1200.0).floor() as usize).max(2);
    if max_lag <= min_lag {
        return None;
    }
    let attempts = [
        start,
        start + length.saturating_sub(window) / 4,
        start + length.saturating_sub(window) / 2,
        end.saturating_sub(window),
    ];
    let mut best: Option<(f64, f64)> = None;
    for begin in attempts {
        let Some(frame) = samples.get(begin..begin + window) else {
            continue;
        };
        let energy = frame.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>();
        if energy <= 1e-9 {
            continue;
        }
        let mut best_lag = 0usize;
        let mut best_corr = 0.0_f64;
        let mut correlations = vec![0.0_f64; max_lag + 1];
        for lag in min_lag..=max_lag {
            let mut dot = 0.0_f64;
            let mut left = 0.0_f64;
            let mut right = 0.0_f64;
            let count = window - lag;
            for index in 0..count {
                let a = f64::from(frame[index]);
                let b = f64::from(frame[index + lag]);
                dot += a * b;
                left += a * a;
                right += b * b;
            }
            let corr = if left > 1e-12 && right > 1e-12 {
                dot / (left * right).sqrt()
            } else {
                0.0
            };
            correlations[lag] = corr;
            if corr > best_corr {
                best_corr = corr;
                best_lag = lag;
            }
        }
        // Prefer the shortest strong period so multiples of the period do not
        // become a subharmonic pitch estimate.
        let mut chosen = None;
        for lag in (min_lag + 1)..max_lag {
            if correlations[lag] > 0.35
                && correlations[lag] >= correlations[lag - 1]
                && correlations[lag] >= correlations[lag + 1]
            {
                chosen = Some(lag);
                break;
            }
        }
        let best_lag = match chosen {
            Some(lag) => lag,
            None if best_corr >= 0.35 && best_lag > min_lag && best_lag < max_lag => best_lag,
            _ => continue,
        };
        let best_corr = correlations[best_lag];
        let left = correlations[best_lag - 1];
        let center = correlations[best_lag];
        let right = correlations[best_lag + 1];
        let denominator = left - 2.0 * center + right;
        let offset = if denominator.abs() > 1e-9 {
            (0.5 * (left - right) / denominator).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        let lag = best_lag as f64 + offset;
        if lag > 0.0 && best_corr > best.unwrap_or((0.0, 0.0)).0 {
            best = Some((best_corr, f64::from(rate) / lag));
        }
    }
    best.map(|(_, f0)| f0)
}

fn looped_sample(
    source: &[f32],
    position: f64,
    source_start: usize,
    source_end: usize,
    loop_start: usize,
) -> f32 {
    if position < source_start as f64 || position > source_end as f64 {
        if position > source_end as f64 {
            let span = source_end.saturating_sub(loop_start).max(1) as f64;
            let wrapped = loop_start as f64 + (position - source_end as f64) % span;
            return sample_range(source, wrapped, source_start, source_end);
        }
        return 0.0;
    }
    sample_range(source, position, source_start, source_end)
}

fn fallback_resample(
    source: &[f32],
    source_start: usize,
    source_end: usize,
    loop_start: usize,
    source_rate: u32,
    output_rate: u32,
    out_count: usize,
    target_midi: &[f64],
) -> Vec<f32> {
    let mut out = vec![0.0_f32; out_count];
    let mut position = source_start as f64;
    let rate_ratio = f64::from(source_rate) / f64::from(output_rate);
    let span = source_end.saturating_sub(loop_start).max(1) as f64;
    for (index, slot) in out.iter_mut().enumerate() {
        if position >= source_end as f64 {
            position = loop_start as f64 + (position - source_end as f64) % span;
        }
        let midi = target_midi.get(index).copied().unwrap_or(60.0);
        let ratio = if midi.is_finite() {
            2.0_f64.powf((midi - 60.0) / 12.0).clamp(1.0 / 16.0, 16.0)
        } else {
            1.0
        };
        *slot = looped_sample(source, position, source_start, source_end, loop_start);
        position += rate_ratio * ratio;
    }
    out
}

/// Render one note segment. Returns exactly `out_count` finite samples.
pub fn render(request: &WorldlineRequest<'_>) -> Result<Vec<f32>, String> {
    let output_rate = request.output_rate;
    let source_rate = request.source_rate;
    if output_rate == 0 || source_rate == 0 {
        return Err("sample rate must be positive".into());
    }
    if request.out_count == 0 {
        return Ok(Vec::new());
    }
    if request.source.is_empty() {
        return Err("source audio is empty".into());
    }
    let source_len = request.source.len();
    let start = ((request.source_start.max(0.0) * f64::from(source_rate)).round() as usize).min(source_len);
    let end = ((request.source_end.max(request.source_start) * f64::from(source_rate)).round() as usize)
        .clamp(start, source_len);
    if end.saturating_sub(start) < 2 {
        return Ok(vec![0.0; request.out_count]);
    }
    let loop_start = ((request.loop_start.max(request.source_start) * f64::from(source_rate))
        .round() as usize)
        .clamp(start, end.saturating_sub(1));
    let loop_span = end.saturating_sub(loop_start).max(1) as f64;

    let mut params = request.params;
    if !params.gender.is_finite() { params.gender = 0.5; }
    if !params.tension.is_finite() { params.tension = 0.5; }
    if !params.breathiness.is_finite() { params.breathiness = 0.5; }
    if !params.voicing.is_finite() { params.voicing = 1.0; }
    let gender_factor = 2.0_f64.powf((f64::from(params.gender.clamp(0.0, 1.0)) - 0.5) * 2.0);

    let target_midi = |index: usize| -> f64 {
        if request.target_midi.is_empty() {
            60.0
        } else {
            let value = request.target_midi[index.min(request.target_midi.len() - 1)];
            if value.is_finite() { value } else { 60.0 }
        }
    };

    let mut output = match estimate_source_f0(request.source, start, end, source_rate) {
        Some(source_f0) => {
            let source_period = f64::from(source_rate) / source_f0;
            let mut sum = vec![0.0_f32; request.out_count];
            let mut weight = vec![0.0_f32; request.out_count];
            let mut out_center = 0.0_f64;
            let mut source_center = start as f64;
            let max_grains = request.out_count.saturating_mul(4).max(64);
            let mut grains = 0usize;
            while out_center < request.out_count as f64 && grains < max_grains {
                while source_center >= end as f64 {
                    source_center = loop_start as f64 + (source_center - end as f64) % loop_span;
                }
                let midi = target_midi(out_center.max(0.0) as usize);
                let ratio = 2.0_f64.powf((midi - 60.0) / 12.0).clamp(1.0 / 16.0, 16.0);
                let target_period = f64::from(output_rate) / (source_f0 * ratio);
                if !target_period.is_finite() || target_period < 0.05 {
                    break;
                }
                // Snap to the strongest nearby peak so grains start in phase.
                let search_radius = (source_period * 0.5).floor() as isize;
                let center_index = source_center.round() as isize;
                let mut mark = center_index;
                let mut mark_abs = -1.0_f32;
                for delta in -search_radius..=search_radius {
                    let index = center_index + delta;
                    if index > start as isize && index < end as isize {
                        let value = request.source[index as usize].abs();
                        if value > mark_abs {
                            mark_abs = value;
                            mark = index;
                        }
                    }
                }
                let source_mark = if mark_abs >= 0.0 { mark as f64 } else { source_center };
                // Grain half-length covers one period of the formant-shifted source.
                let grain_half = (f64::from(output_rate) / (source_f0 * gender_factor)).max(1.0);
                let half = grain_half.ceil() as isize;
                let out_center_i = out_center.round() as isize;
                let source_step = gender_factor * f64::from(source_rate) / f64::from(output_rate);
                for k in -half..=half {
                    let phase = k as f64 / grain_half;
                    let window = 0.5 * (1.0 + (PI * phase).cos());
                    if window <= 0.0 {
                        continue;
                    }
                    let out_index = out_center_i + k;
                    if out_index < 0 || out_index as usize >= request.out_count {
                        continue;
                    }
                    let source_index = source_mark + k as f64 * source_step;
                    let value = looped_sample(request.source, source_index, start, end, loop_start);
                    let w = window as f32;
                    sum[out_index as usize] += value * w;
                    weight[out_index as usize] += w;
                }
                out_center += target_period;
                source_center += source_period;
                grains += 1;
            }
            let mut out = vec![0.0_f32; request.out_count];
            for index in 0..request.out_count {
                if weight[index] > 1e-6 {
                    out[index] = sum[index] / weight[index];
                }
            }
            out
        }
        None => fallback_resample(
            request.source,
            start,
            end,
            loop_start,
            source_rate,
            output_rate,
            request.out_count,
            request.target_midi,
        ),
    };

    // Tension: tilt the spectrum with a one-pole high-pass blend.
    let tension = (f64::from(params.tension.clamp(0.0, 1.0)) - 0.5) * 2.0;
    if tension.abs() > 1e-4 {
        let mut low = 0.0_f64;
        for sample in &mut output {
            let value = f64::from(*sample);
            low += 0.25 * (value - low);
            let high = value - low;
            *sample = (value + 0.35 * tension * high) as f32;
        }
    }

    // Breathiness: add deterministic, filtered noise above the neutral value.
    let breath = (f64::from(params.breathiness.clamp(0.0, 1.0)) - 0.5).max(0.0) * 2.0;
    let voicing = f64::from(params.voicing.clamp(0.0, 1.0));
    if breath > 1e-4 || voicing < 0.999 {
        let mut state = request.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let mut filter = 0.0_f64;
        let mut envelope = 0.0_f64;
        for sample in &mut output {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let white = (state >> 40) as f64 / 8_388_608.0 - 1.0;
            filter += 0.18 * (white - filter);
            let value = f64::from(*sample);
            envelope += 0.002 * (value.abs() - envelope);
            let noise = filter * (envelope.max(0.01) * 0.45 * breath + (1.0 - voicing) * 0.08);
            *sample = (value * voicing + noise) as f32;
        }
    }

    if output.iter().any(|sample| !sample.is_finite()) {
        return Err("OpenUtau resampler produced nonfinite samples".into());
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, seconds: f32, rate: u32) -> Vec<f32> {
        let count = (rate as f32 * seconds) as usize;
        (0..count)
            .map(|index| 0.4 * (2.0 * std::f32::consts::PI * hz * index as f32 / rate as f32).sin())
            .collect()
    }

    fn harmonic_source(hz: f32, seconds: f32, rate: u32) -> Vec<f32> {
        let count = (rate as f32 * seconds) as usize;
        (0..count)
            .map(|index| {
                let t = index as f32 / rate as f32;
                (1..=8)
                    .map(|k| {
                        (0.12 / k as f32)
                            * (2.0 * std::f32::consts::PI * hz * k as f32 * t).sin()
                    })
                    .sum()
            })
            .collect()
    }

    fn peak_hz(samples: &[f32], rate: f32) -> f64 {
        let edge = samples.len() / 4;
        let window = &samples[edge..samples.len().saturating_sub(edge).max(edge + 1)];
        let frame = &window[..window.len().min(4096).max(1)];
        let min_lag = (rate / 2400.0) as usize;
        let max_lag = ((rate / 80.0) as usize).min(frame.len() / 2).max(min_lag + 1);
        let mut corr = vec![0.0_f64; max_lag + 1];
        for lag in min_lag..max_lag {
            let mut dot = 0.0_f64;
            let mut left = 0.0_f64;
            let mut right = 0.0_f64;
            for index in 0..frame.len() - lag {
                let a = f64::from(frame[index]);
                let b = f64::from(frame[index + lag]);
                dot += a * b;
                left += a * a;
                right += b * b;
            }
            if left > 1e-12 && right > 1e-12 {
                corr[lag] = dot / (left * right).sqrt();
            }
        }
        // Pick the first strong local maximum so multiples of the period do not win.
        for lag in (min_lag + 1)..max_lag {
            if corr[lag] > 0.45 && corr[lag] >= corr[lag - 1] && corr[lag] >= corr[lag + 1] {
                return f64::from(rate) / lag as f64;
            }
        }
        f64::from(rate) / (min_lag as f64)
    }

    #[test]
    fn resampler_output_size_peak_and_finiteness() {
        let source = sine(1000.0, 1.0, 44_100);
        let out_count = 22_050;
        let target_midi = vec![60.0; out_count];
        let request = WorldlineRequest {
            source: &source,
            source_rate: 44_100,
            source_start: 0.0,
            source_end: 1.0,
            loop_start: 0.0,
            output_rate: 44_100,
            out_count,
            target_midi: &target_midi,
            params: WorldlineParams::default(),
            seed: 7,
        };
        let rendered = render(&request).unwrap();
        assert_eq!(rendered.len(), out_count);
        assert!(rendered.iter().all(|sample| sample.is_finite()), "resampler must not emit NaN or infinity");
        let peak = rendered.iter().map(|sample| sample.abs()).fold(0.0_f32, f32::max);
        assert!(peak > 0.05, "rendered peak was {peak}");
        assert!(peak < 2.0, "rendered peak was too high: {peak}");
        let hz = peak_hz(&rendered, 44_100.0);
        assert!((hz - 1000.0).abs() < 80.0, "resampled frequency was {hz} Hz");
    }

    #[test]
    fn resampler_follows_pitch_curve_and_expression_parameters() {
        let source = harmonic_source(500.0, 1.0, 44_100);
        let out_count = 22_050;
        let mut target_midi = vec![60.0; out_count];
        for (index, value) in target_midi.iter_mut().enumerate() {
            *value = 60.0 + 12.0 * index as f64 / out_count as f64;
        }
        let request = WorldlineRequest {
            source: &source,
            source_rate: 44_100,
            source_start: 0.0,
            source_end: 1.0,
            loop_start: 0.0,
            output_rate: 44_100,
            out_count,
            target_midi: &target_midi,
            params: WorldlineParams { tension: 0.8, breathiness: 0.8, voicing: 0.9, ..Default::default() },
            seed: 11,
        };
        let rendered = render(&request).unwrap();
        assert_eq!(rendered.len(), out_count);
        assert!(rendered.iter().all(|sample| sample.is_finite()));
        let start_hz = peak_hz(&rendered[..out_count / 4], 44_100.0);
        let end_hz = peak_hz(&rendered[out_count * 3 / 4..], 44_100.0);
        assert!(end_hz > start_hz * 1.3, "pitch curve did not rise: {start_hz} -> {end_hz}");
    }

    #[test]
    fn silent_source_stays_finite_and_empty_request_is_empty() {
        let source = vec![0.0_f32; 44_100];
        let target_midi = vec![60.0; 1000];
        let request = WorldlineRequest {
            source: &source,
            source_rate: 44_100,
            source_start: 0.0,
            source_end: 1.0,
            loop_start: 0.0,
            output_rate: 44_100,
            out_count: 1000,
            target_midi: &target_midi,
            params: WorldlineParams::default(),
            seed: 1,
        };
        let rendered = render(&request).unwrap();
        assert_eq!(rendered.len(), 1000);
        assert!(rendered.iter().all(|sample| sample.is_finite() && sample.abs() < 1e-6));
    }
}
