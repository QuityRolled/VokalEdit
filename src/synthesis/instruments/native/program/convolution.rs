use super::super::{
    Result,
    convolution::{Forward, Key},
    program::{Node, Program},
    tensor::Tensor,
};
use std::sync::Arc;

impl Program {
    pub(super) fn forward_convolution(
        &mut self,
        index: usize,
        module: &Node,
    ) -> Result<Arc<Forward>> {
        if let Some(prepared) = self.forward_convolution.get(&index) {
            return Ok(prepared.clone());
        }
        let key = Key::read(module)?;
        let cached = self
            .archive
            .model_cache
            .forward_convolution
            .lock()
            .map_err(|_| "Instrument convolution cache unavailable")?
            .get(&key)
            .cloned();
        let prepared = if let Some(cached) = cached {
            cached
        } else {
            let weights = self.tensor(key.weights, key.dtype)?;
            let bias = key.bias.map(|id| self.tensor(id, 2)).transpose()?;
            let prepared = Arc::new(Forward::new(
                key.clone(),
                &weights.real_slice(),
                bias.as_ref().map(Tensor::real_slice).as_deref(),
            )?);
            self.archive
                .model_cache
                .forward_convolution
                .lock()
                .map_err(|_| "Instrument convolution cache unavailable")?
                .entry(key)
                .or_insert(prepared)
                .clone()
        };
        self.forward_convolution.insert(index, prepared.clone());
        Ok(prepared)
    }
}
