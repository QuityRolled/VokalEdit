//! Flat 345d30: G2b samples one latent per three-note context.
//! G2a decodes the latent in both directions before crossfading adjacent notes.
use super::{
    Error, Phrase, PitchCurve, Result, baseline, correction,
    model::{float, word},
    network::Normal,
    predict_sections,
};
use crate::synthesis::{
    inference::{ModelRuntime, Sequence},
    voice::{PreparedModule, TensorStorage, embedded::matches_tag},
};
use std::sync::atomic::{AtomicBool, Ordering};

use super::legacy::{Tree, children, error, features};
pub(crate) struct Pair {
    decoder: Tree,
    sampler: Tree,
    hop: f32,
    padding: usize,
    latent: usize,
    context: usize,
}

impl Pair {
    pub(crate) fn matches(id: [u8; 16]) -> bool {
        matches_tag(id, "_f0gdv0")
    }

    pub(crate) fn load(a: &[u8], b: &[u8]) -> Result<Self> {
        let decoder = Tree::prepare_embedded_execution(a, true).map_err(error)?;
        let sampler = Tree::prepare_embedded_execution(b, true).map_err(error)?;
        let root = sampler.root_index();
        if !matches_tag(sampler.node(root).map_err(error)?.type_id, "_f0env0") {
            return Err(Error::Format("G2b pitch graph"));
        }
        let [format, _, _, _, _] = children(&sampler, root)?;
        let [decode_format, _, _, _] = children(&decoder, decoder.root_index())?;
        let config = sampler.payload(root).map_err(error)?;
        let latent = word(&config, 0)? as usize;
        let context = word(&config, 4)? as usize;
        if config.len() != 8 || !(1..=65536).contains(&latent) || context > 65536 {
            return Err(Error::Format("G2b latent dimensions"));
        }
        let settings = |tree: &Tree, index: usize, sampling: bool| -> Result<(usize, f32)> {
            let node = tree.node(index).map_err(error)?;
            let body = tree.payload(index).map_err(error)?;
            if !matches_tag(node.type_id, "_nf0fv0")
                || node.children.len() != 3
                || body.len() != 20
                || (sampling && word(&body, 0)? != 18)
            {
                return Err(Error::Format("G2 context formatter"));
            }
            let hop = float(&body, 16)?;
            let padding = word(&body, 8)? as usize;
            if hop <= 0.0 || padding > 100000 {
                return Err(Error::Format("G2 frame clock"));
            }
            Ok((padding, hop))
        };
        let (padding, hop) = settings(&sampler, format, true)?;
        if settings(&decoder, decode_format, false)? != (padding, hop) {
            return Err(Error::Format("G2a and G2b clocks differ"));
        }
        drop(config);
        Ok(Self {
            decoder,
            sampler,
            hop,
            padding,
            latent,
            context,
        })
    }

    pub(crate) fn predict(
        &self,
        phrase: &Phrase,
        prepared: &[Vec<String>],
        cancel: &AtomicBool,
    ) -> Result<PitchCurve> {
        let mut random = Normal::new(0);
        predict_sections(phrase, prepared, cancel, f64::from(self.hop), |records| {
            let [format, _, _, _, _] = children(&self.sampler, self.sampler.root_index())?;
            let [phones, _, _] = children(&self.sampler, format)?;
            let rows = features(&self.sampler, phones, records)?;
            let mut sampler = Sampler::new(self, &mut random);
            let mut decoder = ModelRuntime::new(&self.decoder);
            let rate = self.hop.recip();
            let mut time = records[0].duration as f32;
            let mut pitch = Vec::new();
            for (index, window) in rows.windows(3).enumerate() {
                let start = ((time * rate).round() as usize)
                    .checked_sub(self.padding)
                    .ok_or(Error::Format("G2 leading padding"))?;
                time += records[index + 1].duration as f32;
                let end = ((time * rate).round() as usize)
                    .checked_add(self.padding)
                    .filter(|n| *n <= 32000000)
                    .ok_or(Error::Format("G2 frame extent"))?;
                let latent = sampler.sample(window, cancel)?;
                let values = self.decode(&mut decoder, latent, end - start)?;
                pitch.resize(end, 60.0);
                for (i, delta) in values.into_iter().enumerate() {
                    let value = delta + records[index + 1].pitch;
                    let slot = &mut pitch[start + i];
                    if i < 2 * self.padding {
                        let mix = i as f32 * (self.padding as f32).recip() * 0.5;
                        *slot = (1.0 - mix) * *slot + value * mix;
                    } else {
                        *slot = value;
                    }
                }
            }
            let hop = f64::from(self.hop);
            correction::apply(records, hop, &mut pitch);
            let base = baseline::build(records, hop, pitch.len())?;
            Ok(pitch.into_iter().zip(base).map(|(p, b)| p - b).collect())
        })
    }

    // Flat 3457c0 and 229070. Both GRUs emit their initial state first.
    fn decode(
        &self,
        runtime: &mut ModelRuntime<'_>,
        latent: &[f32],
        count: usize,
    ) -> Result<Vec<f32>> {
        let tree = &self.decoder;
        let [format, recurrent, projection, output] = children(tree, tree.root_index())?;
        let [_, _, norm] = children(tree, format)?;
        let [forward, backward] = children(tree, recurrent)?;
        let input = Sequence::new(1, latent.len(), latent.to_vec()).map_err(error)?;
        let initial = runtime.execute(projection, &input, false).map_err(error)?;
        if initial.frames != 1
            || !initial.channels.is_multiple_of(2)
            || count.saturating_mul(initial.channels) > 32000000
        {
            return Err(Error::Format("G2 recurrent projection"));
        }
        let width = initial.channels / 2;
        let mut frames = Sequence::zeros(count, initial.channels).map_err(error)?;
        for (direction, index) in [forward, backward].into_iter().enumerate() {
            let PreparedModule::Gru(gru) = &tree.node(index).map_err(error)?.module else {
                return Err(Error::Format("G2 direction GRU"));
            };
            let mut state = gru.new_state();
            state
                .restore_hidden(&initial.values[direction * width..(direction + 1) * width])
                .map_err(|e| Error::Archive(e.to_string()))?;
            for t in 0..count {
                let frame = if direction == 0 { t } else { count - 1 - t };
                for (i, value) in state.hidden().iter().enumerate() {
                    frames.values[frame * initial.channels + 2 * i + direction] = *value;
                }
                gru.step(&[0.0], &mut state)
                    .map_err(|e| Error::Archive(e.to_string()))?;
            }
        }
        let result = runtime.execute(output, &frames, false).map_err(error)?;
        if result.frames != count || result.channels != 1 {
            return Err(Error::Format("G2 decoder output"));
        }

        result
            .values
            .into_iter()
            .map(|value| super::legacy::denormalize(tree, norm, 1, value))
            .collect()
    }
}

struct Sampler<'a> {
    pair: &'a Pair,
    runtime: ModelRuntime<'a>,
    random: &'a mut Normal,
    previous: Vec<f32>,
}

impl<'a> Sampler<'a> {
    fn new(pair: &'a Pair, random: &'a mut Normal) -> Self {
        Self {
            pair,
            runtime: ModelRuntime::new(&pair.sampler),
            random,
            previous: vec![0.0; pair.latent],
        }
    }

    // 346350: carry the preceding note into the conditioner, then sample
    // a new latent with the embedded noise schedule and step embeddings.
    fn sample(&mut self, window: &[[f32; 6]], cancel: &AtomicBool) -> Result<&[f32]> {
        let tree = &self.pair.sampler;
        let [format, schedule, conditioner, network, embedding] =
            children(tree, tree.root_index())?;
        let [_, norm, _] = children(tree, format)?;
        let mut input = vec![0.0; 18];
        super::legacy::normalize(tree, norm, window.as_flattened(), &mut input)?;
        input.extend_from_slice(&self.previous);
        let input = Sequence::new(1, input.len(), input).map_err(error)?;
        let state = self
            .runtime
            .execute(conditioner, &input, false)
            .map_err(error)?;
        if state.frames != 1 || state.channels < self.pair.context {
            return Err(Error::Format("G2b condition dimensions"));
        }
        let TensorStorage::FloatVector { values } = tree.tensor(schedule).map_err(error)? else {
            return Err(Error::Format("G2b noise schedule"));
        };
        let PreparedModule::Embedding(table) = &tree.node(embedding).map_err(error)?.module else {
            return Err(Error::Format("G2b step embedding"));
        };
        if table.entries() != values.len() || table.features() == 0 {
            return Err(Error::Format("G2b step count"));
        }
        let width = self.pair.latent;
        let mut row = Sequence::zeros(1, width + self.pair.context + 1).map_err(error)?;
        row.values[width..width + self.pair.context]
            .copy_from_slice(&state.values[..self.pair.context]);
        let mut entry = vec![0.0; table.features()];
        for value in &mut self.previous {
            *value = self.random.draw();
        }
        for (index, &sigma) in values.iter().enumerate() {
            table
                .execute(&[index as f32], &mut entry)
                .map_err(|e| Error::Archive(e.to_string()))?;
            row.values[width + self.pair.context] = entry[0];
            let variance = sigma * sigma * 0.19999999;
            for _ in 0..100 {
                if cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                for value in &mut self.previous {
                    *value += self.random.draw() * (variance.sqrt() * 0.5);
                }
                row.values[..width].copy_from_slice(&self.previous);
                let score = self.runtime.execute(network, &row, false).map_err(error)?;
                if score.frames != 1 || score.channels != width {
                    return Err(Error::Format("G2b score dimensions"));
                }
                for (value, gradient) in self.previous.iter_mut().zip(score.values) {
                    *value = (*value + gradient * (variance * 0.5)).clamp(-3.0, 3.0);
                }
            }
        }
        Ok(&self.previous)
    }
}
