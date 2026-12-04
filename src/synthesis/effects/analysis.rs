use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::{collections::BTreeMap, sync::Arc};

const FFT_SIZE: usize = 2048;
pub const SPECTRUM_BINS: usize = 128;

/// Measured at the EQ input and immediately before/after compression, before reverb.
#[derive(Clone)]
pub struct Analysis {
    pub spectrum: Arc<[f32; SPECTRUM_BINS]>,
    pub input_db: f32,
    pub output_db: f32,
}

impl Analysis {
    pub(crate) fn combine(values: &[(Self, f32)]) -> Self {
        let sum = |value: &dyn Fn(&Self) -> f32| {
            let power = values
                .iter()
                .map(|(analysis, gain)| 10.0_f32.powf(value(analysis) / 10.0) * gain * gain)
                .sum::<f32>();
            (10.0 * power.max(1e-12).log10()).clamp(-120.0, 24.0)
        };
        Self {
            spectrum: Arc::new(std::array::from_fn(|bin| {
                sum(&|analysis| analysis.spectrum[bin])
            })),
            input_db: sum(&|analysis| analysis.input_db),
            output_db: sum(&|analysis| analysis.output_db),
        }
    }
}

pub(crate) struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    buffer: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Default for Analyzer {
    fn default() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        Self {
            scratch: vec![Complex32::default(); fft.get_inplace_scratch_len()],
            fft,
            buffer: vec![Complex32::default(); FFT_SIZE],
        }
    }
}

impl Analyzer {
    pub fn spectrum(&mut self, frames: &[[f32; 4]]) -> Arc<[f32; SPECTRUM_BINS]> {
        let count = frames.len().min(FFT_SIZE);
        self.buffer.fill(Complex32::default());
        for (index, frame) in frames[frames.len() - count..].iter().enumerate() {
            let window = 0.5 - 0.5 * (std::f32::consts::TAU * index as f32 / FFT_SIZE as f32).cos();
            self.buffer[index].re = frame[0] * window;
        }
        self.fft
            .process_with_scratch(&mut self.buffer, &mut self.scratch);
        Arc::new(std::array::from_fn(|index| {
            let frequency =
                19.0 * (24000.0_f32 / 19.0).powf(index as f32 / (SPECTRUM_BINS - 1) as f32);
            let bin = (frequency * FFT_SIZE as f32 / 48000.0).round() as usize;
            let amplitude = self.buffer[bin.min(FFT_SIZE / 2)].norm() * (4.0 / FFT_SIZE as f32);
            (20.0 * amplitude.max(1e-6).log10()).clamp(-120.0, 24.0)
        }))
    }
}

pub(crate) fn level(frames: &[[f32; 4]]) -> f32 {
    let energy = frames
        .iter()
        .map(|frame| frame.iter().map(|x| x * x).fold(0.0_f32, f32::max))
        .sum::<f32>()
        / frames.len().max(1) as f32;
    (10.0 * energy.max(1e-10).log10()).clamp(-100.0, 24.0)
}

/// Indexed by audio time, so graphs follow playback rather than background render speed.
#[derive(Default)]
pub(crate) struct Timeline(BTreeMap<i64, Analysis>);

impl Timeline {
    pub fn insert(&mut self, frame: i64, analysis: Analysis) {
        self.0.insert(frame, analysis);
    }

    pub fn range(&self, start: i64, end: i64) -> Vec<(f64, Analysis)> {
        self.0
            .range(start..=end)
            .map(|(frame, value)| (*frame as f64 / 48000.0, value.clone()))
            .collect()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn invalidate(&mut self, start: i64, end: i64) {
        self.0.retain(|frame, _| *frame < start || *frame >= end);
    }
}
