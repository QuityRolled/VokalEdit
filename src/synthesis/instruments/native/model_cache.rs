use super::{conditional::Conditional, convolution, kernels::Gru, tensor::Tensor};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// Immutable model data shared by every stream and ensemble member using an archive.
#[derive(Default)]
pub(super) struct ModelCache {
    pub tensors: Mutex<HashMap<([u8; 16], u8), Tensor>>,
    pub conditional: Mutex<HashMap<([u8; 16], u8, u16, bool), Arc<Conditional>>>,
    pub gru: Mutex<HashMap<([u8; 16], bool), Arc<Gru>>>,
    pub forward_convolution: Mutex<HashMap<convolution::Key, Arc<convolution::Forward>>>,
    pub transpose_convolution: Mutex<HashMap<convolution::Key, Arc<convolution::Transpose>>>,
}
