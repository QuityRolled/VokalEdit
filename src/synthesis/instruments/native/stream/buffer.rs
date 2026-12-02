use super::super::{Result, tensor::Tensor};
use std::{collections::VecDeque, ops::Range, sync::Arc};

#[derive(Default)]
pub(crate) struct Buffer {
    blocks: VecDeque<(usize, Tensor)>,
    pub end: usize,
}

impl Buffer {
    pub fn append(&mut self, value: Tensor) {
        let frames = value.shape[1];
        self.blocks.push_back((self.end, value));
        self.end += frames;
    }

    pub fn read(&self, range: Range<usize>) -> Result<Tensor> {
        if range.is_empty() || range.end > self.end {
            return Err("Invalid instrument stream buffer range".into());
        }
        let mut pieces = Vec::new();
        let mut position = range.start;
        for (first, value) in &self.blocks {
            let end = first + value.shape[1];
            if position >= end || *first >= range.end {
                continue;
            }
            if position < *first {
                return Err("Instrument stream history was released too early".into());
            }
            let until = end.min(range.end);
            pieces.push(slice(value, position - first..until - first)?);
            position = until;
        }
        if position != range.end {
            return Err("Instrument stream history is unavailable".into());
        }
        if pieces.len() == 1 {
            return Ok(pieces.pop().unwrap());
        }
        Tensor::concat(&pieces.iter().collect::<Vec<_>>(), 1)
    }

    pub fn discard_before(&mut self, frame: usize) {
        while self
            .blocks
            .front()
            .is_some_and(|(first, value)| first + value.shape[1] <= frame)
        {
            self.blocks.pop_front();
        }
        if let Some((first, value)) = self.blocks.front_mut() {
            let consumed = frame.saturating_sub(*first).min(value.shape[1]);
            if consumed > 0 && consumed >= value.shape[1] - consumed {
                *value = owned(
                    slice(value, consumed..value.shape[1]).expect("Valid instrument buffer tail"),
                );
                *first += consumed;
            }
        }
    }
}

pub(crate) fn slice(value: &Tensor, range: Range<usize>) -> Result<Tensor> {
    if value.shape.len() < 2 || range.is_empty() || range.end > value.shape[1] {
        return Err("Invalid instrument stream tensor range".into());
    }
    let mut shape = value.shape.clone();
    shape[1] = range.len();
    let offset = value.strides[1]
        .checked_mul(range.start as isize)
        .and_then(|v| usize::try_from(v).ok())
        .ok_or("Instrument stream tensor stride")?;
    value.view(shape, value.strides.clone(), offset)
}

pub(crate) fn owned(value: Tensor) -> Tensor {
    let mut result = Tensor::new(value.shape.clone(), value.dense());
    result.imag = value.imag_slice().map(|v| Arc::new(v.into_owned()));
    result
}
