//! Flat 341030, 342350, 340a30: note latent, frame expansion, feedback policy.
use super::{
    Error, Phrase, PitchCurve, Record, Result, baseline, correction,
    legacy::{Tree, children, error, features},
    model::{float, word},
    network::Normal,
    predict_sections,
};
use crate::synthesis::{
    inference::{ModelRuntime, Sequence},
    voice::{TensorStorage, embedded::matches_tag},
};
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) struct Variational {
    tree: Tree,
    hop: f32,
    margin: f32,
    latent: usize,
}

impl Variational {
    pub(crate) fn load(bytes: &[u8]) -> Result<Self> {
        let tree = Tree::prepare_embedded_execution(bytes, true).map_err(error)?;
        let root = tree.root_index();
        let [format, _, _, position, _, _, _] = children(&tree, root)?;
        if !matches_tag(tree.node(position).map_err(error)?.type_id, "_cosev0") {
            return Err(Error::Unsupported("G3 positional encoding"));
        }
        let latent = word(&tree.payload(root).map_err(error)?, 0)? as usize;
        let body = tree.payload(format).map_err(error)?;
        let hop = float(&body, 4)?;
        let margin = float(&body, 8)?;
        if latent == 0
            || !matches!(body.len(), 12 | 16)
            || word(&body, 0)? != 6
            || hop <= 0.0
            || latent > 65536
        {
            return Err(Error::Format("G3 model dimensions"));
        }
        drop(body);
        Ok(Self {
            tree,
            hop,
            margin,
            latent,
        })
    }

    pub(crate) fn predict(
        &self,
        phrase: &Phrase,
        prepared: &[Vec<String>],
        cancel: &AtomicBool,
    ) -> Result<PitchCurve> {
        let hop = f64::from(self.hop);
        let mut random = Normal::new(0);
        let mut feedback = Normal::new(0);
        predict_sections(phrase, prepared, cancel, hop, |records| {
            let mut pitch = self.section(records, &mut random, &mut feedback, cancel)?;
            correction::apply(records, hop, &mut pitch);
            let base = baseline::build(records, hop, pitch.len())?;
            Ok(pitch.into_iter().zip(base).map(|(p, b)| p - b).collect())
        })
    }

    fn section(
        &self,
        records: &[Record],
        random: &mut Normal,
        feedback: &mut Normal,
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>> {
        let tree = &self.tree;
        let [format, encoder, recurrent, _, decoder, frame_net, style] =
            children(tree, tree.root_index())?;
        let [phones, .., normalizer] = tree.node(format).map_err(error)?.children.as_slice() else {
            return Err(Error::Format("G3 formatter children"));
        };
        let [min, max, _] = children(tree, *normalizer)?;
        let vector = |index| match tree.tensor(index).map_err(error)? {
            TensorStorage::FloatVector { values } => Ok(values.as_ref()),
            _ => Err(Error::Format("G3 vector")),
        };
        let low = *vector(min)?
            .get(4)
            .ok_or(Error::Format("G3 minimum pitch"))?;
        let high = *vector(max)?
            .get(4)
            .ok_or(Error::Format("G3 maximum pitch"))?;
        let pad = (high - low) * self.margin;
        let width = (high + pad) - (low - pad);
        if width <= 0.0 {
            return Err(Error::Format("G3 pitch range"));
        }
        let mut inputs = features(tree, *phones, records)?;
        let mut counts = Vec::with_capacity(inputs.len());
        let mut time = records[0].duration as f32;
        let mut total = 0;
        for (record, row) in records.iter().zip(&mut inputs) {
            row[4] = (row[4] - (low - pad)) * width.recip() * (high - low) + low;
            let next = time + record.duration as f32;
            let frames = ((next / self.hop).round() - (time / self.hop).round()) as usize;
            if frames > 100000 - total {
                return Err(Error::Format("G3 raster extent"));
            }
            total += frames;
            counts.push(frames);
            time = next;
        }
        let mut input = Sequence::zeros(inputs.len(), 6).map_err(error)?;
        tree.range_normalizer(*normalizer)
            .map_err(error)?
            .normalize_native(inputs.as_flattened(), &mut input.values, true)
            .map_err(|e| Error::Archive(e.to_string()))?;
        let mut runtime = ModelRuntime::new(tree);
        let parameters = runtime.execute(encoder, &input, true).map_err(error)?;
        if parameters.frames != records.len() || parameters.channels < self.latent * 2 {
            return Err(Error::Format("G3 latent distribution"));
        }
        let style = vector(style)?;
        let mut codes = Sequence::zeros(records.len(), self.latent + style.len()).map_err(error)?;
        for (row, params) in codes
            .values
            .chunks_exact_mut(codes.channels)
            .zip(parameters.values.chunks_exact(parameters.channels))
        {
            for i in 0..self.latent {
                row[i] = random.draw() * params[self.latent + i].exp() + params[i];
            }
            row[self.latent..].copy_from_slice(style);
        }
        let notes = runtime.execute(decoder, &codes, true).map_err(error)?;
        if notes.frames != records.len() || total.saturating_mul(notes.channels + 3) > 32000000 {
            return Err(Error::Format("G3 decoder shape"));
        }
        let mut frames = Vec::with_capacity(total * (notes.channels + 3));
        for (i, &count) in counts.iter().enumerate() {
            let note = notes.frame(i).map_err(error)?;
            for j in 0..count {
                let t = if count == 1 {
                    0.5
                } else {
                    j as f32 / (count - 1) as f32
                };
                let q = 1.0 - t;
                frames.extend_from_slice(note);
                frames.extend([t, q, (q * q + q * q) + (t * t + t * t) - 1.0]);
            }
        }
        let frames = Sequence::new(total, notes.channels + 3, frames).map_err(error)?;
        let drive = runtime.execute(frame_net, &frames, true).map_err(error)?;
        if drive.frames != total {
            return Err(Error::Format("G3 frame network length"));
        }
        let centers = centers(&input, &counts, self.hop);
        let mut result = policy(tree, recurrent, &drive, &centers, feedback, cancel)?;
        for sample in &mut result {
            *sample = *sample * width + (low - pad);
        }
        Ok(result)
    }
}
// 33f340 queues the second half of the previous note and the first half
// of the next note. The final unpaired half has no pitch constraint.
fn centers(rows: &Sequence, counts: &[usize], hop: f32) -> Vec<Constraint> {
    let mut output = Vec::new();
    let mut previous = 0.5;
    let mut rest = true;
    let mut count = 0usize;
    for (row, &next) in rows.values.chunks_exact(rows.channels).zip(counts) {
        let silent = row[0] > 0.5;
        let mut target = row[4];
        if rest {
            previous = target;
        } else if silent {
            target = previous;
        }
        let width = (count / 2).min((0.05 / f64::from(hop)) as usize);
        for i in count / 2..count {
            let ratio = if i < count - width {
                0.0
            } else {
                (i + width - count) as f32 / width as f32
            };
            output.push(Constraint::note(
                (target - previous) * ratio * 0.5 + previous,
            ));
        }
        for i in 0..next / 2 {
            let ratio = if i < width {
                i as f32 / width as f32
            } else {
                1.0
            };
            output.push(Constraint::note(
                (target - previous) * (ratio + 1.0) * 0.5 + previous,
            ));
        }
        previous = target;
        rest = silent;
        count = next;
    }
    output
}

#[derive(Clone, Copy)]
pub(super) struct Constraint {
    pub center: f32,
    pub width: f32,
    pub temperature: f32,
    pub seed: Option<u32>,
}
impl Constraint {
    fn note(center: f32) -> Self {
        Self {
            center,
            width: 1.0,
            temperature: 1.0,
            seed: None,
        }
    }
}
pub(super) fn policy(
    tree: &Tree,
    index: usize,
    drive: &Sequence,
    centers: &[Constraint],
    random: &mut Normal,
    cancel: &AtomicBool,
) -> Result<Vec<f32>> {
    let [feedback, input, policy, gru] = children(tree, index)?;
    let [projection, distribution] = children(tree, policy)?;
    let [head] = children(tree, distribution)?;
    if !matches_tag(tree.node(index).map_err(error)?.type_id, "_wgv0")
        || !matches_tag(tree.node(policy).map_err(error)?.type_id, "_fpolv0")
        || !matches_tag(tree.node(distribution).map_err(error)?.type_id, "_gaolv0")
    {
        return Err(Error::Unsupported("Pitch feedback policy"));
    }
    let mut runtime = ModelRuntime::new(tree);
    let mut output = Vec::with_capacity(drive.frames);
    let mut last = 0.0;
    for i in 0..drive.frames {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let mut state = runtime
            .execute(
                feedback,
                &Sequence::new(1, 1, vec![last]).map_err(error)?,
                false,
            )
            .map_err(error)?;
        let condition = runtime
            .execute(input, &drive.slice_frames(i..i + 1).map_err(error)?, false)
            .map_err(error)?;
        if state.frames != 1 || condition.frames != 1 || state.channels != condition.channels {
            return Err(Error::Format("Pitch feedback dimensions"));
        }
        for (value, addition) in state.values.iter_mut().zip(condition.values) {
            *value += addition;
        }
        let hidden = runtime.execute(gru, &state, false).map_err(error)?;
        let feature = runtime.execute(projection, &hidden, false).map_err(error)?;
        let pair = runtime.execute(head, &feature, false).map_err(error)?;
        let [mean, scale] = pair.values.as_slice() else {
            return Err(Error::Format("Pitch Gaussian head"));
        };
        let temperature = centers.get(i).map_or(1.0, |c| c.temperature);
        if let Some(seed) = centers.get(i).and_then(|control| control.seed) {
            *random = Normal::new(seed);
        }
        last = if temperature > 0.0 {
            random.draw().clamp(-3.0, 3.0) * (scale.exp() * temperature) + mean
        } else {
            *mean
        };
        if let Some(constraint) = centers.get(i) {
            let center = constraint.center;
            for (width, alpha) in [(0.25, 0.1), (0.5, 0.2), (2.0, 0.4)] {
                let width = width * constraint.width;
                let below = (center - width - last).max(0.0);
                let above = (last - (center + width)).max(0.0);
                last = (below * alpha + last) - above * alpha;
            }
        }
        output.push(last);
    }
    Ok(output)
}
