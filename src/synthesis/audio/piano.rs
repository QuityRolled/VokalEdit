pub(crate) mod preset;
pub(crate) mod voice;
mod cache;
pub(crate) mod score;

use preset::NotePreset;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use voice::Voice;

const HELD: u64 = 0x80;
const SERIAL_MASK: u64 = !0xff;
const VOICES: usize = 4;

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

pub(super) struct PianoSynth {
    control: PianoControl,
    presets: Box<[NotePreset]>,
    voices: [Voice; VOICES],
    serial: u64,
    pressed: Option<usize>,
    attack_frames: u32,
    minimum_frames: u32,
    release_decay: f32,
}

impl PianoSynth {

    pub fn new(sample_rate: u32, control: PianoControl) -> Self {
        let sample_rate = f64::from(sample_rate);

        let serial = control.state.consumed.load(Ordering::Acquire);
        Self {
            control,
            presets: (0..=127)
                .map(|note| NotePreset::new(note, sample_rate))
                .collect(),
            voices: std::array::from_fn(|_| Voice::default()),
            serial,
            pressed: None,
            attack_frames: (sample_rate * 0.002).round().max(1.0) as u32,
            minimum_frames: (sample_rate * 0.055).round().max(1.0) as u32,
            release_decay: (-6.907_755 / (sample_rate * 0.12)).exp() as f32,
        }
    }

    pub fn begin_buffer(&mut self) {
        for voice in &mut self.voices {
            voice.prune_partials();
        }
        let event = self.control.state.event.load(Ordering::Acquire);
        let serial = event & SERIAL_MASK;
        if serial != self.serial {
            self.serial = serial;
            if let Some(pressed) = self.pressed.take() {
                self.voices[pressed].release();
            }
            let index = self
                .voices
                .iter()
                .position(|voice| !voice.active())
                .unwrap_or_else(|| {

                    self.voices
                        .iter()
                        .enumerate()
                        .max_by_key(|(_, voice)| voice.age())
                        .map_or(0, |(index, _)| index)
                });
            self.voices[index] =
                Voice::strike(&self.presets[(event & 0x7f) as usize], event as u32);
            self.pressed = Some(index);
            self.control.state.consumed.store(serial, Ordering::Release);
        }
        if event & HELD == 0
            && let Some(pressed) = self.pressed.take()
        {
            self.voices[pressed].release();
        }
    }

    pub fn sample(&mut self) -> f32 {
        self.voices
            .iter_mut()
            .map(|voice| voice.sample(self.attack_frames, self.minimum_frames, self.release_decay))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthesis::audio::TrackGains;
    use crate::synthesis::audio::piano::score::{PianoNote, PianoScore};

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

    const SCALE: [u8; 13] = [60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72];

    #[test]
    fn piano_presets_render_equal_tempered_pitch() {
        let rate = 48_000.0;
        for note in (45u8..=96).step_by(3) {
            let preset = NotePreset::new(note, rate);
            let mut voice = Voice::strike(&preset, u32::from(note));
            let samples: Vec<f32> = (0..48_000)
                .map(|_| voice.sample(96, 2640, (-6.907_755_f32 / 5760.0).exp()))
                .collect();
            let cents = peak_cents(&samples, expected_hz(note), rate);
            assert!(cents.abs() < 4.0, "note {note} is {cents:.2} cents off");
        }
    }

    #[test]
    fn piano_audition_at_device_rates_matches_score() {
        for rate in [44_100u32, 48_000, 96_000] {
            for note in SCALE {
                let control = PianoControl::default();
                let mut synth = PianoSynth::new(rate, control.clone());
                control.set_note(Some(note));
                synth.begin_buffer();
                let samples: Vec<f32> = (0..rate / 2).map(|_| synth.sample()).collect();
                let cents = peak_cents(&samples, expected_hz(note), f64::from(rate));
                assert!(
                    cents.abs() < 4.0,
                    "audition note {note} at {rate} Hz is {cents:.2} cents off"
                );
            }
        }
    }

    #[test]
    fn piano_score_playback_resamples_without_pitch_drift() {
        for rate in [44_100u32, 48_000, 96_000] {
            let step = 48_000.0 / f64::from(rate);
            for note in SCALE {
                cache::warm(std::iter::once(note)).unwrap();
                while cache::get(note).is_none() {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                let score = PianoScore::new(vec![PianoNote {
                    pitch: f64::from(note),
                    start: 0,
                    end: 48_000,
                    gains: Arc::new(TrackGains::new()),
                }])
                .unwrap();
                let samples: Vec<f32> = (0..rate / 2)
                    .map(|frame| score.sample(frame as f64 * step).unwrap()[0])
                    .collect();
                let cents = peak_cents(&samples, expected_hz(note), f64::from(rate));
                assert!(
                    cents.abs() < 4.0,
                    "playback note {note} at {rate} Hz is {cents:.2} cents off"
                );
            }
        }
    }
}
