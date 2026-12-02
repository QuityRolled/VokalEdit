use super::{Result, archive::Archive, room_response};
use rustfft::{Fft, FftPlanner, num_complex::Complex};
use rayon::prelude::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
pub struct Microphones {
    width: usize,
    fft: usize,
    block_size: usize,
    filters: Vec<Vec<Complex<f64>>>,
    tails: Vec<Vec<f64>>,
    input: Vec<f32>,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    source_frames: usize,
    pub emitted: usize,
}
impl Microphones {
    pub fn from_room(path: &std::path::Path, selected: &[String],
        room: Option<&str>, pack: Option<&std::path::Path>, accept_any_v4_signature: bool) -> Result<Self> {
        let archive=Archive::open(path, accept_any_v4_signature)?;
        Self::from_response(room_response::prepare(&archive, selected, room, pack)?)
    }
    pub fn new(a: &Archive, selected: &[String]) -> Result<Self> {
        Self::from_response(room_response::prepare(a, selected, None, None)?)
    }
    fn from_response(response: room_response::Response) -> Result<Self> {
        let width=response.width;
        let fft=(2*width-1).next_power_of_two().max(65536);
        let mut planner = FftPlanner::<f64>::new();
        let forward = planner.plan_fft_forward(fft);
        let inverse = planner.plan_fft_inverse(fft);
        let mic_count = response.mics.len();
        let filters = response.mics
            .into_iter()
            .flat_map(|dirs| dirs.into_iter())
            .map(|r| {
                let mut v = vec![Complex::new(0., 0.); fft];
                for (x, r) in v.iter_mut().zip(r) {
                    x.re = r as f64;
                }
                forward.process(&mut v);
                v
            })
            .collect();
        Ok(Self {
            width,
            fft,
            block_size: fft-width+1,
            filters,
            tails: vec![vec![0.; width - 1]; mic_count],
            input: Vec::new(),
            forward,
            inverse,
            source_frames: 0,
            emitted: 0,
        })
    }
    pub fn feed_mixed(
        &mut self,
        input: &[[f32; 4]],
        final_block: bool,
        cancel: &AtomicBool,
        emit: &mut impl FnMut(usize, Vec<Vec<f32>>) -> Result<()>,
    ) -> Result<()> {
        self.input.extend(input.iter().flatten().copied());
        self.source_frames += input.len();
        while self.input.len() >= self.block_size * 4 {
            self.block(self.block_size, false, cancel, emit)?;
        }
        if final_block {
            self.block(self.input.len() / 4, true, cancel, emit)?;
        }
        Ok(())
    }
    fn block(
        &mut self,
        n: usize,
        last: bool,
        cancel: &AtomicBool,
        emit: &mut impl FnMut(usize, Vec<Vec<f32>>) -> Result<()>,
    ) -> Result<()> {
        let width=self.width;
        let fft=self.fft;
        let count = if last { n + width - 1 } else { n };
        if self.tails.is_empty() {
            emit(self.emitted, Vec::new())?;
            self.emitted += count;
            self.input.drain(..n * 4);
            return Ok(());
        }
        let input = &self.input;
        let filters = &self.filters;
        let forward = &self.forward;
        let inverse = &self.inverse;
        let spectra: Vec<Vec<Complex<f64>>> = (0..4)
            .into_par_iter()
            .map(|c| {
                let mut source = vec![Complex::new(0., 0.); fft];
                for j in 0..n {
                    source[j].re = input[j * 4 + c] as f64;
                }
                forward.process(&mut source);
                source
            })
            .collect();
        let stems = self
            .tails
            .par_iter_mut()
            .enumerate()
            .map(|(m, tail)| {
                if cancel.load(Ordering::Relaxed) {
                    return Err(String::from("Instrument render cancelled"));
                }
                let mut spectrum = vec![Complex::new(0., 0.); fft];
                for c in 0..4 {
                    for ((dst, &src), &filter) in
                        spectrum.iter_mut().zip(&spectra[c]).zip(&filters[m * 4 + c])
                    {
                        *dst += src * filter;
                    }
                }
                inverse.process(&mut spectrum);
                let mut convolution: Vec<_> = spectrum
                    .iter()
                    .take(n + width - 1)
                    .map(|v| v.re / fft as f64)
                    .collect();
                for (value, overlap) in convolution.iter_mut().zip(tail.iter()) {
                    *value += overlap;
                }
                tail.copy_from_slice(&convolution[n..n + width - 1]);
                convolution.truncate(count);
                let mono: Vec<f32> = convolution.into_iter().map(|v| v as f32).collect();
                if mono.iter().any(|x| !x.is_finite()) {
                    return Err("Nonfinite instrument PCM".into());
                }
                Ok(mono)
            })
            .collect::<Result<Vec<_>>>()?;
        emit(self.emitted, stems)?;
        self.emitted += count;
        self.input.drain(..n * 4);
        Ok(())
    }
}
