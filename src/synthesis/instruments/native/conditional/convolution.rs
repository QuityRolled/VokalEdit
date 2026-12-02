use super::super::{Result, linear::Linear};
use std::ops::Range;

pub(super) struct Parameters {
    pub taps: usize,
    pub input: usize,
    pub output: usize,
    pub dilation: usize,
    pub padding: usize,
    pub edge: bool,
}

pub(super) struct Convolution {
    parameters: Parameters,
    projection: Linear,
}

impl Convolution {
    pub fn new(parameters: Parameters, weights: &[f32], bias: &[f32]) -> Self {
        let inner = parameters.taps * parameters.input;
        let mut ordered = vec![0.; parameters.output * inner];
        for output in 0..parameters.output {
            for tap in 0..parameters.taps {
                for input in 0..parameters.input {
                    ordered[output * inner + tap * parameters.input + input] =
                        weights[(tap * parameters.output + output) * parameters.input + input];
                }
            }
        }
        let projection = Linear::new(inner, parameters.output, &ordered, bias);
        Self {
            parameters,
            projection,
        }
    }

    pub fn run(
        &self,
        input: &[f32],
        batch: usize,
        source: Range<usize>,
        target: Range<usize>,
        total: usize,
    ) -> Result<Vec<f32>> {
        let parameters = &self.parameters;
        if total == 0 || input.len() != batch * source.len() * parameters.input {
            return Err("Invalid conditional convolution source".into());
        }
        let mut positions = Vec::with_capacity(batch * target.len() * parameters.taps);
        for batch_index in 0..batch {
            for row in target.clone() {
                for tap in 0..parameters.taps {
                    let frame =
                        (row + tap * parameters.dilation) as isize - parameters.padding as isize;
                    if !parameters.edge && (frame < 0 || frame >= total as isize) {
                        positions.push(usize::MAX);
                        continue;
                    }
                    let frame = frame.clamp(0, total as isize - 1) as usize;
                    if !source.contains(&frame) {
                        return Err("Conditional convolution history is unavailable".into());
                    }
                    positions.push(
                        (batch_index * source.len() + frame - source.start) * parameters.input,
                    );
                }
            }
        }
        Ok(self
            .projection
            .run_patches(input, parameters.input, &positions))
    }
}
