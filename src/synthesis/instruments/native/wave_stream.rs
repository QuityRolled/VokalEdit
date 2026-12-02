use super::{
    Result,
    archive::Archive,
    id,
    program::Program,
    render::{PROGRAMS, WAVE_PROGRAM},
    stream::{Graph, buffer::slice},
    tensor::Tensor,
};
use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, atomic::AtomicBool},
};

/// Native stream constructor RVA 6f2d0 initializes the block request to 128 frames.
const BLOCK: usize = 128;
const HOP: usize = 240;

pub struct WaveStream {
    latent: Graph,
    physical: Graph,
    waveform: Graph,
    features: super::score::latent::Features,
    seeds: Tensor,
    pitch_tensor: Tensor,
    phase: Option<Tensor>,
    published: usize,
    pub pitch: Vec<f32>,
    pub controls: Vec<super::super::EffectiveNote>,
}

impl WaveStream {
    pub fn new(
        main: Arc<Archive>,
        wave_archive: Arc<Archive>,
        features: super::score::latent::Features,
        seeds: Tensor,
        pitch: Tensor,
        ambient: u32,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self> {
        let inputs = features.shapes();
        let latent = Graph::new(
            Program::new(main.clone(), id(PROGRAMS[5]), cancel.clone())?,
            &inputs,
            &[420, 430],
            BLOCK,
            cancel.clone(),
        )?;
        let frames = pitch.shape[1];
        let width = latent.shape(420)?[2] + latent.shape(430)?[2] + 1;
        let inputs = HashMap::from([(500, vec![1, frames, width])]);
        let physical = Graph::new(
            Program::new(main, id(PROGRAMS[6]), cancel.clone())?,
            &inputs,
            &[520, 530, 540],
            BLOCK,
            cancel.clone(),
        )?;
        let explicit_phase = super::protocol::Protocol::waveform(&wave_archive)?.explicit_vibrato();
        let phase = explicit_phase.then(|| super::features::phase(&pitch, ambient));
        let width = physical.shape(520)?[2]
            + physical.shape(530)?[2]
            + physical.shape(540)?[2]
            + 2
            + if explicit_phase { 65 } else { 0 };
        let inputs = HashMap::from([(900, vec![1, frames, width]), (910, seeds.shape.clone())]);
        let waveform = Graph::new(
            Program::new(wave_archive, id(WAVE_PROGRAM), cancel.clone())?,
            &inputs,
            &[931, 941],
            BLOCK,
            cancel,
        )?;
        Ok(Self {
            latent,
            physical,
            waveform,
            features,
            seeds,
            pitch: pitch.dense(),
            pitch_tensor: pitch,
            phase,
            published: 0,
            controls: Vec::new(),
        })
    }

    pub fn ready(&self) -> usize {
        self.published
    }

    pub fn advance(
        &mut self,
        cancel: Arc<AtomicBool>,
        emit: &mut impl FnMut(usize, Vec<f32>) -> Result<()>,
    ) -> Result<bool> {
        self.latent.set_cancel(cancel.clone());
        self.physical.set_cancel(cancel.clone());
        self.waveform.set_cancel(cancel);
        let total = self.waveform.shape(931)?[1];
        if self.waveform.shape(941)? != self.waveform.shape(931)? {
            return Err("Instrument source clocks disagree".into());
        }
        let end = (self.published + BLOCK * HOP).min(total);
        if end == self.published {
            return Ok(true);
        }
        let latent = &mut self.latent;
        let physical = &mut self.physical;
        let pitch = &self.pitch_tensor;
        let features = &self.features;
        let phase = &self.phase;
        let seeds = &self.seeds;
        let mut input = |tag, range: Range<usize>| {
            if tag == 910 {
                return slice(seeds, range);
            }
            if tag != 900 {
                return Err("Unknown instrument waveform input".into());
            }
            let mut input = |tag, range: Range<usize>| {
                if tag != 500 {
                    return Err("Unknown instrument physical input".into());
                }
                let mut input = |tag, range: Range<usize>| features.read(tag, range, pitch);
                let excitation = latent.read(420, range.clone(), &mut input)?;
                let conditioning = latent.read(430, range.clone(), &mut input)?;
                Tensor::concat(&[&excitation, &conditioning, &slice(pitch, range)?], 2)
            };
            let excitation = physical.read(520, range.clone(), &mut input)?;
            let timbre = physical.read(540, range.clone(), &mut input)?;
            let dynamics = physical.read(530, range.clone(), &mut input)?;
            let clock = Tensor::new(
                vec![1, range.len(), 1],
                range.clone().map(|v| v as f32).collect(),
            );
            let pitch = slice(pitch, range.clone())?;
            if let Some(phase) = phase {
                let resonance = Tensor::new(vec![1, range.len(), 64], vec![0.; range.len() * 64]);
                Tensor::concat(
                    &[
                        &excitation,
                        &resonance,
                        &timbre,
                        &pitch,
                        &dynamics,
                        &clock,
                        &slice(phase, range)?,
                    ],
                    2,
                )
            } else {
                Tensor::concat(&[&excitation, &timbre, &pitch, &dynamics, &clock], 2)
            }
        };
        let primary = self.waveform.read(931, self.published..end, &mut input)?;
        let noise = self.waveform.read(941, self.published..end, &mut input)?;
        let mut sources = Vec::with_capacity((end - self.published) * 8);
        for frame in 0..end - self.published {
            for value in [&primary, &noise] {
                sources.extend((0..4).map(|channel| value.get(frame * 4 + channel)));
            }
        }
        emit(self.published, sources)?;
        self.published = end;
        self.waveform.release_consumed();
        self.physical.release_consumed();
        self.latent.release_consumed();
        Ok(end == total)
    }
}
