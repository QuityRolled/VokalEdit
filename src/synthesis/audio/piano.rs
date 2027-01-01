pub(crate) mod preset;
pub(crate) mod score;
pub(crate) mod voice;

use score::oscillator;
#[cfg(test)]
use score::RATE;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

const HELD: u64 = 0x80;
const SERIAL_MASK: u64 = !0xff;

#[derive(Clone, Default)]
pub struct PianoControl {
    state: Arc<ControlState>,
}

#[derive(Default)]
struct ControlState {
    event: AtomicU64,
    consumed: AtomicU64,
}

impl PianoControl {
    pub fn set_note(&self, note: Option<u8>) {
        if let Some(note) = note {
            let _ = self
                .state
                .event
                .try_update(Ordering::AcqRel, Ordering::Acquire, |previous| {
                    Some(
                        (previous.wrapping_add(0x100) & SERIAL_MASK)
                            | HELD
                            | u64::from(note.min(127)),
                    )
                });
        } else {
            self.state.event.fetch_and(!HELD, Ordering::AcqRel);
        }
    }
}

/// Clean 8-bit keyboard audition voice for MIDI input and key clicks.
pub(super) struct PianoSynth {
    control: PianoControl,
    sample_rate: f64,
    serial: u64,
    phase: f64,
    step: f64,
    age: u64,
    active: bool,
    held: bool,
    release: f32,
    release_step: f32,
    attack_frames: u32,
}

impl PianoSynth {
    pub fn new(sample_rate: u32, control: PianoControl) -> Self {
        let sample_rate = f64::from(sample_rate);
        let serial = control.state.consumed.load(Ordering::Acquire);
        Self {
            control,
            sample_rate,
            serial,
            phase: 0.0,
            step: 440.0 / sample_rate,
            age: 0,
            active: false,
            held: false,
            release: 0.0,
            release_step: 1.0 / (sample_rate * 0.06).max(1.0) as f32,
            attack_frames: (sample_rate * 0.003).round().max(1.0) as u32,
        }
    }

    pub fn begin_buffer(&mut self) {
        let event = self.control.state.event.load(Ordering::Acquire);
        let serial = event & SERIAL_MASK;
        if serial != self.serial {
            self.serial = serial;
            let note = (event & 0x7f) as f64;
            let frequency = 440.0 * 2.0_f64.powf((note - 69.0) / 12.0);
            self.phase = 0.0;
            self.step = frequency / self.sample_rate;
            self.age = 0;
            self.active = true;
            self.held = true;
            self.release = 1.0;
            self.control.state.consumed.store(serial, Ordering::Release);
        }
        if event & HELD == 0 {
            self.held = false;
        }
    }

    pub fn sample(&mut self) -> f32 {
        if !self.active {
            return 0.0;
        }
        if !self.held {
            self.release = (self.release - self.release_step).max(0.0);
            if self.release <= 0.0 {
                self.active = false;
                return 0.0;
            }
        }
        let attack = (self.age as f32 / self.attack_frames as f32).min(1.0);
        let steady = 0.86 + 0.14 * (-(self.age as f32) / (self.sample_rate as f32 * 0.12)).exp();
        let wave = oscillator(self.phase, self.step, 0.25, 0.25);
        self.phase += self.step;
        self.age += 1;
        let release = self.release * self.release;
        (wave * attack * steady * release * 0.32 * 127.0).round() / 127.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthesis::audio::TrackGains;
    use crate::synthesis::audio::piano::score::{ControlPoint, PianoNote, PianoScore};

    fn peak_cents(samples: &[f32], expected: f64, rate: f64) -> f64 {
        let start = samples.len() / 4;
        let len = samples.len() / 2;
        let window = &samples[start..start + len];
        let mut best = (0usize, 0.0f64);
        let bin_hz = rate / len as f64;
        let first = ((expected * 0.94 / bin_hz).floor() as usize).max(1);
        let last = ((expected * 1.06 / bin_hz).ceil() as usize).min(len / 2);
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
            let mag = re * re + im * im;
            mags.push((bin, mag));
            if mag > best.1 { best = (bin, mag); }
        }
        let index = mags.iter().position(|&(b, _)| b == best.0).unwrap();
        let left = if index > 0 { mags[index - 1].1 } else { best.1 };
        let right = mags.get(index + 1).map_or(best.1, |&(_, m)| m);
        let denominator = left - 2.0 * best.1 + right;
        let delta = if left.is_finite() && right.is_finite() && denominator != 0.0 {
            0.5 * (left - right) / denominator
        } else { 0.0 };
        let hz = (best.0 as f64 + delta) * bin_hz;
        1200.0 * (hz / expected).log2()
    }

    fn expected_hz(note: u8) -> f64 {
        440.0 * 2.0f64.powf((f64::from(note) - 69.0) / 12.0)
    }

    #[test]
    fn piano_audition_renders_equal_tempered_pitch() {
        for rate in [44_100u32, 48_000, 96_000] {
            for note in [60u8, 64, 67, 72] {
                let control = PianoControl::default();
                let mut synth = PianoSynth::new(rate, control.clone());
                control.set_note(Some(note));
                synth.begin_buffer();
                let samples: Vec<f32> = (0..rate / 2).map(|_| synth.sample()).collect();
                let cents = peak_cents(&samples, expected_hz(note), f64::from(rate));
                assert!(
                    cents.abs() < 5.0,
                    "playback note {note} at {rate} Hz is {cents:.2} cents off"
                );
            }
        }
    }

    #[test]
    fn fallback_score_keeps_pitch_under_three_dbfs() {
        let note = PianoNote {
            track_id: 1,
            pitch: 69.0,
            start: 0,
            end: RATE / 2,
            gains: Arc::new(TrackGains::new()),
            controls: Arc::from(vec![ControlPoint {
                step: 440.0 / RATE as f32,
                ..ControlPoint::default()
            }]),
        };
        let score = PianoScore::new(vec![note]).unwrap();
        let mut peak = 0.0_f32;
        for frame in 0..score.end_frame() {
            let sample = score.sample(frame as f64).unwrap()[0];
            assert!(sample.is_finite());
            peak = peak.max(sample.abs());
        }
        assert!(peak > 0.05, "fallback note is silent");
        assert!(peak <= 0.707_946, "fallback peak {peak} exceeds -3 dBFS");
    }
}
