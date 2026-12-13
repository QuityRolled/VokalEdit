//! Flat 389870, 38a230 and 38c490. G5 has independent phone and note clocks.
mod duration;
mod frontend;
use super::super::{
    dds_pitch::{Score, score},
    preparation::Prepared,
};
use super::{
    Error, Phrase, Result,
    g3::{Constraint, policy},
    legacy::{Tree, children, denormalize, error},
    model::{float, word},
    network::Normal,
};
use crate::synthesis::{
    inference::{ModelRuntime, Sequence},
    stages::sv1_f0::center_native_pitch,
    voice::{TensorStorage, embedded::matches_tag},
};
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) struct Generator {
    tree: Tree,
    duration: Option<Tree>,
    core: usize,
    step: f32,
    temperature: f32,
    latent: usize,
}

pub(crate) fn duration_version(id: [u8; 16]) -> Option<usize> {
    ["_pdcnv0", "_pdcnv1", "_pdcnv2"]
        .iter()
        .position(|tag| matches_tag(id, tag))
}

impl Generator {
    pub(crate) fn load(bytes: &[u8], duration: Option<&[u8]>) -> Result<Self> {
        let tree = Tree::prepare_embedded_execution(bytes, true).map_err(error)?;
        let root = tree.root_index();
        let [core] = children(&tree, root)?;
        let temperature = float(&tree.payload(root).map_err(error)?, 0)?;
        let node = tree.node(core).map_err(error)?;
        let extra = matches_tag(node.type_id, "_f0g5a0");
        if (!extra && !matches_tag(node.type_id, "_f0g5v0"))
            || node.children.len() != if extra { 13 } else { 11 }
        {
            return Err(Error::Format("G5 pitch core"));
        }
        let format = node.children[0];
        let settings = tree.payload(format).map_err(error)?;
        let id = tree.node(format).map_err(error)?.type_id;
        if !(matches_tag(id, "_ff0pv0") && settings.len() == 8
            || matches_tag(id, "_ff0pv1") && settings.len() == 12)
        {
            return Err(Error::Format("G5 frontend"));
        }
        let step = float(&settings, settings.len() - 4)?;
        let latent = if settings.len() == 12 {
            word(&settings, 4)? as usize
        } else {
            0
        };
        if step <= 0.0 || latent > 65536 || extra != (latent != 0) {
            return Err(Error::Format("G5 frame configuration"));
        }
        drop(settings);
        let duration = duration
            .map(Tree::prepare_embedded)
            .transpose()
            .map_err(error)?;
        if let Some(tree) = &duration {
            duration::validate(tree)?;
        }
        Ok(Self {
            tree,
            duration,
            core,
            step,
            temperature,
            latent,
        })
    }

    pub(crate) fn predict(
        &self,
        phrase: &Phrase,
        prepared: &Prepared,
        language: &str,
        cancel: &AtomicBool,
    ) -> Result<super::super::pitch_model::Prediction> {
        let mut score = score(phrase, prepared, language, f64::from(self.step))?;
        if let Some(tree) = &self.duration {
            score.durations = duration::predict(tree, &score)?;
        }
        let tree = &self.tree;
        let c = &tree.node(self.core).map_err(error)?.children;
        let mut runtime = ModelRuntime::new(tree);
        let (frames, controls) = self.frames(&score, phrase, &mut runtime, c)?;
        let limits = controls.pass(&score, "AR1")?;
        let total = frames.frames;
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let mut drive = frames;
        for &index in &c[5..8] {
            drive = runtime.execute(index, &drive, true).map_err(error)?;
        }
        if drive.frames != total {
            return Err(Error::Format("G5 frame network length"));
        }
        let mut base = gaussian_mean(tree, c[8], &drive, 1)?;
        let residual = if matches_tag(tree.node(c[9]).map_err(error)?.type_id, "_ftsav0") {
            // 38bb50 runs the first policy, combines its result with the drive,
            // then applies a second policy at a fixed temperature.
            let [first, second, combine] = children(tree, c[9])?;
            let first = policy(tree, first, &drive, &limits, &mut Normal::new(0), cancel)?;
            let first = Sequence::new(drive.frames, 1, first).map_err(error)?;
            let combined = runtime
                .execute_conditioned(combine, &first, &drive, true)
                .map_err(error)?;
            if combined.frames != drive.frames {
                return Err(Error::Format("G5 feedback length"));
            }
            let mut second_limits = controls.pass(&score, "AR2")?;
            for limit in &mut second_limits {
                limit.temperature = 0.9;
            }
            policy(
                tree,
                second,
                &combined,
                &second_limits,
                &mut Normal::new(0),
                cancel,
            )?
        } else {
            policy(tree, c[9], &drive, &limits, &mut Normal::new(0), cancel)?
        };
        for (value, delta) in base.values.iter_mut().zip(residual) {
            *value += delta;
        }
        let [_, _, normalizer] = children(tree, c[0])?;
        let mut pitch = Vec::with_capacity(base.frames);
        for i in 0..base.frames {
            // Flat excludes sample zero and centers the filter one frame behind.
            let mut value = 0.0;
            for (tap, bits) in super::FILTER.iter().enumerate() {
                let index = (i + tap).saturating_sub(8);
                if index > 0 && index < base.frames {
                    value += base.values[index] * f32::from_bits(*bits);
                }
            }
            pitch.push(denormalize(tree, normalizer, 2, value)?);
        }
        center_native_pitch(&mut pitch, &score.notes, f64::from(self.step)).map_err(error)?;
        if pitch.is_empty() || pitch.iter().any(|x| !x.is_finite()) {
            return Err(Error::Format("G5 pitch output"));
        }
        Ok(super::super::pitch_model::Prediction::Absolute {
            pitch,
            frame_seconds: f64::from(self.step),
            origin: prepared.origin,
        })
    }
}

fn vector(tree: &Tree, index: usize) -> Result<&[f32]> {
    match tree.tensor(index).map_err(error)? {
        TensorStorage::FloatVector { values } => Ok(values.as_ref()),
        _ => Err(Error::Format("G5 conditioning vector")),
    }
}

fn gaussian_mean(tree: &Tree, index: usize, input: &Sequence, width: usize) -> Result<Sequence> {
    let [head] = children(tree, index)?;
    if !matches_tag(tree.node(index).map_err(error)?.type_id, "_gaolv0") {
        return Err(Error::Unsupported("G5 output distribution"));
    }
    let params = ModelRuntime::new(tree)
        .execute(head, input, true)
        .map_err(error)?;
    if params.channels != 2 * width || params.frames != input.frames {
        return Err(Error::Format("G5 Gaussian dimensions"));
    }
    let mut output = Sequence::zeros(input.frames, width).map_err(error)?;

    for (row, params) in output
        .values
        .chunks_exact_mut(width)
        .zip(params.values.chunks_exact(2 * width))
    {
        // 225650 skips both exponentiation and the RNG at zero temperature.
        row.copy_from_slice(&params[..width]);
    }
    Ok(output)
}
