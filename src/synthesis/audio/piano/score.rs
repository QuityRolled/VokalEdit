use crate::synthesis::audio::{AudioLayer, ChannelLayout, RenderedAudio, TrackGains};
use std::{
    collections::BTreeMap,
    sync::Arc,
};

pub(crate) const RATE: usize = 48_000;
pub(crate) const CONTROL_HOP: usize = 64;
pub(crate) const RELEASE: usize = RATE * 80 / 1000;
/// Leaves headroom below -3 dBFS after the light 8-bit quantisation.
pub(crate) const PEAK_LIMIT: f32 = 0.70;

#[derive(Clone, Copy, Debug)]
pub(crate) struct ControlPoint {
    /// Unwrapped oscillator phase in cycles.
    pub phase: f64,
    /// Phase advance per sample in cycles.
    pub step: f32,
    pub level: f32,
    pub duty: f32,
    pub triangle: f32,
    pub breath: f32,
    pub growl: f32,
    pub growl_frequency: f32,
    pub growl_roughness: f32,
    pub seed: u32,
}

impl Default for ControlPoint {
    fn default() -> Self {
        Self {
            phase: 0.0,
            step: 440.0 / RATE as f32,
            level: 1.0,
            duty: 0.25,
            triangle: 0.25,
            breath: 0.0,
            growl: 0.0,
            growl_frequency: 60.0,
            growl_roughness: 0.5,
            seed: 0,
        }
    }
}

pub(crate) struct PianoNote {
    pub track_id: u64,
    /// Target pitch in MIDI semitones at the note start.
    #[allow(dead_code)]
    pub pitch: f64,
    pub start: usize,
    pub end: usize,
    pub gains: Arc<TrackGains>,
    pub controls: Arc<[ControlPoint]>,
}

pub(crate) struct PianoScore {
    notes: Vec<PianoNote>,
    blocks: BTreeMap<usize, Vec<usize>>,
    end: usize,
}

#[inline]
fn poly_blep(fraction: f64, step: f64) -> f64 {
    if step <= 0.0 {
        return 0.0;
    }
    if fraction < step {
        let t = fraction / step;
        t + t - t * t - 1.0
    } else if fraction > 1.0 - step {
        let t = (fraction - 1.0) / step;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

/// Band-limited pulse mixed with a triangle wave. Clean chiptune edge, no
/// aliasing hiss; `duty` and `triangle` carry the timbre controls.
pub(crate) fn oscillator(phase: f64, step: f64, duty: f32, triangle: f32) -> f32 {
    let step = step.clamp(1e-7, 0.45);
    let duty = f64::from(duty.clamp(0.05, 0.95));
    let mix = f64::from(triangle.clamp(0.0, 1.0));
    let core = |phase: f64| {
        let fraction = phase.rem_euclid(1.0);
        let mut pulse = if fraction < duty { 1.0 } else { -1.0 };
        pulse += poly_blep(fraction, step);
        pulse -= poly_blep((fraction + 1.0 - duty).rem_euclid(1.0), step);
        pulse -= 2.0 * duty - 1.0;
        let tri = 4.0 * (fraction - 0.5).abs() - 1.0;
        pulse * (1.0 - mix) + tri * 0.8 * mix
    };
    // A two-tap smoothing keeps pulse edges clean and removes the harsh
    // single-sample step without adding state or latency.
    (0.5 * (core(phase) + core(phase - step))) as f32
}

#[inline]
fn hash_noise(frame: i64, seed: u32) -> f32 {
    let mut x = (frame as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(u64::from(seed).wrapping_mul(0xD1B5_4A32_D192_ED03));
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (((x >> 40) & 0x00FF_FFFF) as f32 / 8_388_608.0) - 1.0
}

fn interpolate(left: ControlPoint, right: ControlPoint, amount: f32) -> ControlPoint {
    let amount = amount.clamp(0.0, 1.0);
    let lerp = |a: f32, b: f32| a + (b - a) * amount;
    ControlPoint {
        phase: left.phase + (right.phase - left.phase) * f64::from(amount),
        step: lerp(left.step, right.step),
        level: lerp(left.level, right.level),
        duty: lerp(left.duty, right.duty),
        triangle: lerp(left.triangle, right.triangle),
        breath: lerp(left.breath, right.breath),
        growl: lerp(left.growl, right.growl),
        growl_frequency: lerp(left.growl_frequency, right.growl_frequency),
        growl_roughness: lerp(left.growl_roughness, right.growl_roughness),
        seed: left.seed,
    }
}

fn envelope(local: f64, length: usize) -> f32 {
    const ATTACK: f64 = 0.004;
    const DECAY_TAU: f64 = 0.05;
    const SUSTAIN: f64 = 0.82;
    let seconds = local / RATE as f64;
    let attack = if seconds < ATTACK {
        0.5 - 0.5 * (std::f64::consts::PI * seconds / ATTACK).cos()
    } else {
        1.0
    };
    let decay = if seconds > ATTACK {
        f64::from(SUSTAIN) + f64::from(1.0 - SUSTAIN) * (-(seconds - ATTACK) / DECAY_TAU).exp()
    } else {
        1.0
    };
    let mut value = attack * decay;
    let release_start = length as f64;
    if local >= release_start {
        let release = (local - release_start) / RELEASE as f64;
        if release >= 1.0 {
            return 0.0;
        }
        value *= 0.5 + 0.5 * (std::f64::consts::PI * release).cos();
    }
    value as f32
}

impl PianoNote {
    fn sample(&self, position: f64, unity_gain: bool) -> Option<(f32, [f32; 2])> {
        let local = position - self.start as f64;
        if local < -0.5 || position >= (self.end + RELEASE) as f64 {
            return None;
        }
        if self.controls.is_empty() {
            return None;
        }
        let local = local.max(0.0);
        let last = self.controls.len() - 1;
        let index = ((local / CONTROL_HOP as f64).floor() as usize).min(last);
        let next = (index + 1).min(last);
        let amount = (local / CONTROL_HOP as f64 - index as f64) as f32;
        let control = interpolate(self.controls[index], self.controls[next], amount);
        let env = envelope(local, self.end.saturating_sub(self.start));
        if env <= 0.0 || !control.step.is_finite() || control.step <= 0.0 {
            return None;
        }
        let mut wave = oscillator(
            control.phase,
            f64::from(control.step),
            control.duty,
            control.triangle,
        );
        if control.growl > 0.0 {
            let sub = oscillator(
                control.phase * 0.5,
                f64::from(control.step) * 0.5,
                0.5,
                0.55,
            );
            let seconds = local / RATE as f64;
            let roughness = (std::f64::consts::TAU
                * f64::from(control.growl_frequency)
                * seconds)
                .sin() as f32;
            let amount = control.growl.clamp(0.0, 1.0);
            wave += sub * amount * 0.55;
            wave *= 1.0 - 0.22 * amount * control.growl_roughness.clamp(0.0, 1.0)
                * (0.5 + 0.5 * roughness);
        }
        if control.breath > 0.0 {
            let frame = position.floor() as i64;
            let current = hash_noise(frame, control.seed);
            let previous = hash_noise(frame - 1, control.seed);
            let noise = (current + previous) * 0.5;
            wave += noise * control.breath.clamp(0.0, 2.0) * 0.45;
        }
        let gain = control.level.clamp(0.0, 4.0);
        let sample = (wave * env * gain * 127.0).round() / 127.0;
        if !sample.is_finite() {
            return None;
        }
        let gains = if unity_gain {
            [1.0, 1.0]
        } else {
            self.gains.get(ChannelLayout::Mono)
        };
        Some((sample, [sample * gains[0], sample * gains[1]]))
    }
}

impl PianoScore {
    pub fn new(notes: Vec<PianoNote>) -> Result<Self, String> {
        let mut score = Self {
            notes: Vec::with_capacity(notes.len()),
            blocks: BTreeMap::new(),
            end: 0,
        };
        for note in notes {
            if note.end <= note.start || note.controls.is_empty() {
                continue;
            }
            let index = score.notes.len();
            let end = note.end.saturating_add(RELEASE);
            for block in note.start / RATE..end.div_ceil(RATE) {
                score.blocks.entry(block).or_default().push(index);
            }
            score.end = score.end.max(end);
            score.notes.push(note);
        }
        if score.end == 0 {
            return Err("The 8-bit fallback score has no playable notes".into());
        }
        Ok(score)
    }

    pub fn end_frame(&self) -> usize {
        self.end
    }

    pub(crate) fn track_ids(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self.notes.iter().map(|note| note.track_id).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn sum_at(
        &self,
        position: f64,
        track: Option<u64>,
        unity_gain: bool,
    ) -> Option<[f32; 2]> {
        if !position.is_finite() || position < 0.0 {
            return Some([0.0; 2]);
        }
        let mut output = [0.0_f32; 2];
        let frame = position.floor() as usize;
        if let Some(notes) = self.blocks.get(&(frame / RATE)) {
            let mut tracks: BTreeMap<u64, ([f32; 2], [f32; 2])> = BTreeMap::new();
            for &index in notes {
                let note = &self.notes[index];
                if track.is_some_and(|track| note.track_id != track) {
                    continue;
                }
                if let Some((sample, _)) = note.sample(position, true) {
                    let entry = tracks.entry(note.track_id).or_insert_with(|| {
                        let gains = if unity_gain {
                            [1.0, 1.0]
                        } else {
                            note.gains.get(ChannelLayout::Mono)
                        };
                        ([0.0; 2], gains)
                    });
                    entry.0[0] += sample;
                    entry.0[1] += sample;
                }
            }
            for (_, (raw, gains)) in tracks {
                output[0] += PEAK_LIMIT * raw[0].clamp(-8.0, 8.0).tanh() * gains[0];
                output[1] += PEAK_LIMIT * raw[1].clamp(-8.0, 8.0).tanh() * gains[1];
            }
            return Some(output);
        }
        Some(output)
    }

    /// Stereo preview sample at `position` in 48 kHz frames. Uses live track
    /// gains and keeps the summed fallback while rendering.
    pub fn sample(&self, position: f64) -> Option<[f32; 2]> {
        self.sum_at(position, None, false)
    }

    /// Renders the same samples as playback for every track into mono audio
    /// layers. Export applies the track mixer gains to these layers.
    pub fn render_track_layers(&self) -> Vec<AudioLayer> {
        let mut layers = Vec::new();
        for track in self.track_ids() {
            let end = self
                .notes
                .iter()
                .filter(|note| note.track_id == track)
                .map(|note| note.end.saturating_add(RELEASE))
                .max()
                .unwrap_or(0);
            if end == 0 {
                continue;
            }
            let mut samples = Vec::with_capacity(end);
            for frame in 0..end {
                let sample = self
                    .sum_at(frame as f64, Some(track), true)
                    .map_or(0.0, |value| (value[0] + value[1]) * 0.5);
                samples.push(sample);
            }
            if let Ok(audio) = RenderedAudio::new(
                RATE as u32,
                0.0,
                ChannelLayout::Mono,
                samples,
            ) {
                let frames = audio.frames();
                layers.push(AudioLayer {
                    track_id: track,
                    audio: Arc::new(audio),
                    start_frame: 0,
                    source_start: 0,
                    frames,
                    gains: [1.0; 2],
                    mic_gains: None,
                });
            }
        }
        layers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oscillator_has_clean_bounded_output() {
        let mut peak = 0.0_f32;
        for index in 0..4_800 {
            let phase = index as f64 * 440.0 / RATE as f64;
            let sample = oscillator(phase, 440.0 / RATE as f64, 0.25, 0.25);
            assert!(sample.is_finite());
            peak = peak.max(sample.abs());
        }
        assert!(peak > 0.5 && peak < 1.6, "oscillator peak {peak}");
    }

    #[test]
    fn empty_score_is_rejected() {
        assert!(PianoScore::new(Vec::new()).is_err());
    }
}
