use super::super::{
    Result,
    stream::buffer::{Buffer, slice},
    tensor::{Tensor, accumulate, rows_mut},
};
use super::Conditional;
use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
struct LayerState {
    residual: Buffer,
    skip: Buffer,
}

#[derive(Default)]
pub(crate) struct State {
    layers: Vec<LayerState>,
}

impl Conditional {
    pub(crate) fn reach(&self) -> (usize, usize) {
        self.layers.iter().fold((0, 0), |(left, right), layer| {
            let pad = if layer.causal {
                (layer.k - 1) * layer.d
            } else {
                layer.k / 2 * layer.d
            };
            (left + pad, right + (layer.k - 1) * layer.d - pad)
        })
    }

    pub(crate) fn advance(
        &self,
        state: &mut State,
        range: Range<usize>,
        total: usize,
        cancel: &AtomicBool,
        input: &mut dyn FnMut(usize, Range<usize>) -> Result<Tensor>,
    ) -> Result<Tensor> {
        if state.layers.is_empty() {
            state
                .layers
                .resize_with(self.layers.len(), LayerState::default);
        }
        self.ensure_layer(
            state,
            self.layers.len() - 1,
            range.end,
            total,
            cancel,
            input,
        )?;
        let rows = range.len();
        let condition = if self.c == 0 {
            Vec::new()
        } else {
            input(1, range.clone())?.dense()
        };
        let mut output = self
            .direct
            .as_ref()
            .map_or_else(|| vec![0.; rows * self.h], |p| p.run(&condition, rows));
        for layer in &mut state.layers {
            accumulate(&mut output, &layer.skip.read(range.clone())?.real_slice());
            layer.skip.discard_before(range.end);
        }
        for index in 0..state.layers.len() {
            let keep = if let Some(next) = self.layers.get(index + 1) {
                let pad = if next.causal {
                    (next.k - 1) * next.d
                } else {
                    next.k / 2 * next.d
                };
                state.layers[index + 1].residual.end.saturating_sub(pad)
            } else {
                range.end
            };
            state.layers[index].residual.discard_before(keep);
        }
        Ok(Tensor::new(vec![1, rows, self.h], output))
    }

    fn ensure_layer(
        &self,
        state: &mut State,
        index: usize,
        until: usize,
        total: usize,
        cancel: &AtomicBool,
        input: &mut dyn FnMut(usize, Range<usize>) -> Result<Tensor>,
    ) -> Result<()> {
        let start = state.layers[index].residual.end;
        let end = until.div_ceil(64).saturating_mul(64).min(total);
        if end <= start {
            return Ok(());
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("Instrument render cancelled".into());
        }
        let layer = &self.layers[index];
        let pad = if layer.causal {
            (layer.k - 1) * layer.d
        } else {
            layer.k / 2 * layer.d
        };
        let source_range =
            start.saturating_sub(pad)..(end + (layer.k - 1) * layer.d - pad).min(total);
        let original = if index == 0 {
            input(0, source_range.clone())?
        } else {
            self.ensure_layer(state, index - 1, source_range.end, total, cancel, input)?;
            state.layers[index - 1]
                .residual
                .read(source_range.clone())?
        };
        let rows = end - start;
        let unnormalized = slice(
            &original,
            start - source_range.start..end - source_range.start,
        )?
        .dense();
        let mut normalized = original.dense();
        if let Some(weights) = &layer.norm {
            rows_mut(&mut normalized, layer.input, |_, row| {
                super::normalization::normalize(row, weights, layer.epsilon);
            });
        }
        let mut gate = layer
            .convolution
            .run(&normalized, 1, source_range, start..end, total)?;
        let condition = if self.c == 0 {
            Vec::new()
        } else {
            input(1, start..end)?.dense()
        };
        if let Some(projection) = &layer.condition {
            accumulate(&mut gate, &projection.run(&condition, rows));
        }
        let (skip, residual) = self.finish_layer(layer, unnormalized, &condition, rows, gate);
        state.layers[index]
            .skip
            .append(Tensor::new(vec![1, rows, self.h], skip));
        state.layers[index]
            .residual
            .append(Tensor::new(vec![1, rows, self.o], residual));
        Ok(())
    }
}
