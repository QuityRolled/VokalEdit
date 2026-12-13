//! Flat 1d89b0 → 331a90: the first generation predicts deviations directly.
use super::{
    Error, Phrase, PitchCurve, Record, Result,
    model::{Node, float, word},
    predict_sections,
};
use std::sync::atomic::{AtomicBool, Ordering};

struct Contour {
    features: [f32; 6],
    pivot: usize,
    frames: Vec<[f32; 2]>,
}

pub(crate) struct ContourModel {
    hop: f64,
    minimum: Vec<f32>,
    maximum: Vec<f32>,
    target: Vec<f32>,
    output_scale: f32,
    contours: Vec<Contour>,
}

fn matrix<const WIDTH: usize>(node: &Node) -> Result<Vec<[f32; WIDTH]>> {
    node.require("prim0", 0)?;
    let rows = word(&node.body, 0)? as usize;
    if rows == 0
        || word(&node.body, 4)? as usize != WIDTH
        || node.body.len() != 8 + rows * WIDTH * 4
    {
        return Err(Error::Format("G1 contour matrix dimensions"));
    }
    let mut values = vec![[0.0; WIDTH]; rows];
    for (index, value) in values.iter_mut().flatten().enumerate() {
        *value = float(&node.body, 8 + index * 4)?;
    }
    Ok(values)
}

impl ContourModel {
    pub(crate) fn matches(id: [u8; 16]) -> bool {
        crate::synthesis::voice::embedded::matches_tag(id, "_f0ebv1")
    }

    pub(crate) fn load(bytes: &[u8]) -> Result<Self> {
        let root = Node::parse(bytes)?;
        let [formatter, bank, features, pivots] = root.children.as_slice() else {
            return Err(Error::Format("G1 pitch model children"));
        };
        if !formatter.is("_f0mov1") || formatter.body.len() != 4 || formatter.children.len() != 3 {
            return Err(Error::Format("G1 pitch formatter"));
        }
        let hop = f64::from(float(&formatter.body, 0)?);
        let pitch = &formatter.children[1];
        let transition = &formatter.children[2];
        pitch.require("cmpu0", 3)?;
        transition.require("cmpu0", 3)?;
        let minimum = transition.children[0].vector()?;
        let maximum = transition.children[1].vector()?;
        let target = transition.children[2].vector()?;
        let low = pitch.children[0].vector()?;
        let high = pitch.children[1].vector()?;
        let range = pitch.children[2].vector()?;
        if hop <= 0.0
            || minimum.len() != 6
            || maximum.len() != 6
            || target.len() != 2
            || low.len() < 5
            || high.len() < 5
            || range.len() != 2
            || minimum.iter().zip(&maximum).any(|(a, b)| a > b)
        {
            return Err(Error::Format("G1 pitch normalization"));
        }
        let output_scale = ((range[1] - range[0]) / (high[4] - low[4])).recip();
        if !output_scale.is_finite() || output_scale == 0.0 {
            return Err(Error::Format("G1 pitch scale"));
        }
        let features = matrix::<6>(features)?;
        let pivots = pivots.vector()?;
        if features.len() != bank.children.len() || features.len() != pivots.len() {
            return Err(Error::Format("G1 contour inventory"));
        }
        let mut contours = Vec::with_capacity(features.len());
        for ((node, features), pivot) in bank.children.iter().zip(features).zip(pivots) {
            let frames = matrix::<2>(node)?;
            if pivot < 0.0 || pivot as usize > frames.len() {
                return Err(Error::Format("G1 contour pivot"));
            }
            contours.push(Contour {
                features,
                pivot: pivot as usize,
                frames,
            });
        }
        Ok(Self {
            hop,
            minimum,
            maximum,
            target,
            output_scale,
            contours,
        })
    }

    // Flat 3326e0. At a rest, encode the sounding neighbour's pitch.
    fn features(&self, left: &Record, right: &Record) -> [f32; 6] {
        let interval = right.pitch - left.pitch;
        let (delta, center) = if right.boundary {
            (0.0, left.pitch)
        } else if left.boundary {
            (0.0, right.pitch)
        } else {
            (interval, interval * 0.5)
        };
        let mut row = [
            (left.duration + 0.001).ln() as f32,
            (right.duration + 0.001).ln() as f32,
            delta,
            center,
            u8::from(left.boundary) as f32,
            u8::from(right.boundary) as f32,
        ];
        for (i, value) in row.iter_mut().enumerate() {
            let fraction =
                (*value - self.minimum[i]) / (self.maximum[i] - self.minimum[i]).max(1.0e-5);
            *value = fraction.clamp(0.0, 1.0) * (self.target[1] - self.target[0]) + self.target[0];
        }
        row
    }

    fn select(&self, query: [f32; 6], left: usize, right: usize) -> Option<&Contour> {
        // 332cd0 ranks by weighted distance before testing local voicing.
        const WEIGHTS: [f32; 6] = [1.0, 1.0, 1.0, 0.25, 5.0, 5.0];
        let mut scores = Vec::with_capacity(self.contours.len());
        for contour in &self.contours {
            let key = contour.features;
            let distance = if (key[2] - query[2]).abs() > 0.001
                && key[2].is_sign_negative() != query[2].is_sign_negative()
            {
                100.0
            } else {
                let mut distance = 0.0;
                for i in 0..6 {
                    distance += (key[i] - query[i]).abs() * WEIGHTS[i];
                }
                distance
            };
            scores.push((distance, contour));
        }
        scores.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best = None;
        let mut cost = f32::INFINITY;
        for (distance, contour) in scores.into_iter().take(50) {
            let pivot = contour.pivot;
            let start = pivot.saturating_sub(left);
            let end = (pivot + right).min(contour.frames.len());
            if start == end {
                continue;
            }
            let voiced = contour.frames[start..end]
                .iter()
                .map(|row| row[1])
                .sum::<f32>();
            let score = distance + (1.0 - voiced / (end - start) as f32).abs();
            if score < cost && score <= 0.5 {
                best = Some(contour);
                cost = score;
            }
        }
        best
    }

    pub(crate) fn predict(
        &self,
        phrase: &Phrase,
        prepared: &[Vec<String>],
        cancel: &AtomicBool,
    ) -> Result<PitchCurve> {
        predict_sections(phrase, prepared, cancel, self.hop, |records| {
            let duration = records.iter().map(|r| r.duration).sum::<f64>();
            let count = (duration / self.hop) as usize;
            if count > 32 * 1024 * 1024 {
                return Err(Error::Format("G1 raster extent"));
            }
            let mut output = vec![0.0; count];
            let mut time = 0.0;
            let rate = self.hop.recip();
            for pair in records.windows(2) {
                if cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                let start = (time * rate) as usize;
                time += pair[0].duration;
                let pivot = ((time * rate) as usize).min(count);
                let end = (((time + pair[1].duration) * rate) as usize).min(count);
                let left = pivot.saturating_sub(start);
                let right = end - pivot;
                let Some(contour) = self.select(self.features(&pair[0], &pair[1]), left, right)
                else {
                    continue;
                };
                let before = left.min((contour.pivot as f64 * 0.65) as usize);
                let after =
                    right.min(((contour.frames.len() - contour.pivot) as f64 * 0.65) as usize);
                for i in 0..before {
                    let sample = contour.frames[contour.pivot - before + i][0];
                    output[pivot - before + i] += sample * i as f32 * (before as f32).recip();
                }
                for i in 0..after {
                    let sample = contour.frames[contour.pivot + i][0];
                    output[pivot + i] += sample * (1.0 - i as f32 * (after as f32).recip());
                }
            }
            for sample in &mut output {
                *sample *= self.output_scale;
            }
            Ok(output)
        })
    }
}
