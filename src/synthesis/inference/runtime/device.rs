//! Device-resident execution for sequences of stateless layers.
//!
//! `ModelRuntime::sequential_chained` flattens a `Sequential` node and runs
//! each contiguous run of GPU-capable layers as one upload, one submit and one
//! readback, so tensors stay in VRAM between layers. Stateful or composite
//! layers (GRU, convolution, composites, attention) split the run and keep the
//! existing hybrid path, which stays correct for every graph shape.

use super::{ModelRuntime, Sequence};
use crate::synthesis::{
    gpu::{self, ChainOp},
    inference::UnaryOperator,
    voice::{PreparedModule, PreparedTree, Result, VoiceError},
};

fn unary_mode(operator: UnaryOperator) -> u32 {
    match operator {
        UnaryOperator::Identity => 0,
        UnaryOperator::Relu => 1,
        UnaryOperator::Sigmoid => 2,
        UnaryOperator::Silu => 3,
        UnaryOperator::Tanh => 4,
    }
}

fn chain_op<'t>(tree: &'t PreparedTree, index: usize) -> Result<Option<ChainOp<'t>>> {
    if tree.legacy_numeric() {
        return Ok(None);
    }
    let node = tree.node(index)?;
    Ok(match &node.module {
        PreparedModule::Unary(operator) => Some(ChainOp::Unary {
            mode: unary_mode(*operator),
            slope: 0.0,
        }),
        PreparedModule::LeakyRelu(operator) => Some(ChainOp::Unary {
            mode: 5,
            slope: operator.negative_slope(),
        }),
        PreparedModule::Affine(layer) => Some(ChainOp::Affine {
            matrix: layer.operator().matrix(),
            bias: layer.operator().bias_shared(),
        }),
        PreparedModule::Embedding(operator) => Some(ChainOp::Embedding {
            features: operator.features(),
            entries: operator.entries(),
            weights: operator.weights(),
        }),
        PreparedModule::LayerNorm(operator) => Some(ChainOp::LayerNorm {
            channels: operator.channels(),
            epsilon: operator.epsilon(),
            gain: operator.gain(),
            bias: operator.bias(),
        }),
        PreparedModule::RmsNorm(operator) => Some(ChainOp::RmsNorm {
            channels: operator.channels(),
            epsilon: operator.epsilon(),
            gain: operator.gain(),
        }),
        PreparedModule::ChannelAffine(operator) => Some(ChainOp::ChannelAffine {
            gain: operator.gain(),
            bias: operator.bias(),
        }),
        _ => None,
    })
}

fn flatten(tree: &PreparedTree, children: &[usize], out: &mut Vec<usize>) -> Result<()> {
    for &child in children {
        let node = tree.node(child)?;
        if matches!(node.module, PreparedModule::Sequential) {
            flatten(tree, &node.children, out)?;
        } else {
            out.push(child);
        }
    }
    Ok(())
}

impl ModelRuntime<'_> {
    /// Executes a `Sequential` node in order. Contiguous stateless GPU layers
    /// run as a device-resident chain; other layers use the normal execution.
    pub(super) fn sequential_chained(
        &mut self,
        children: &[usize],
        input: &Sequence,
        flush: bool,
    ) -> Result<Sequence> {
        let tree = self.tree;
        let mut leaves = Vec::new();
        flatten(tree, children, &mut leaves)?;
        let mut current = input.clone();
        let mut position = 0usize;
        while position < leaves.len() {
            let start = position;
            let mut ops = Vec::new();
            while position < leaves.len() {
                if let Some(op) = chain_op(tree, leaves[position])? {
                    ops.push(op);
                    position += 1;
                } else {
                    break;
                }
            }
            if ops.is_empty() {
                current = self.execute(leaves[position], &current, flush)?;
                position += 1;
                continue;
            }
            let Some(out_channels) = gpu::chain_shape(&ops, current.channels) else {
                for &leaf in &leaves[start..position] {
                    current = self.execute(leaf, &current, flush)?;
                }
                continue;
            };
            let Some(out_len) = current.frames.checked_mul(out_channels) else {
                return Err(VoiceError::new("Model chain output size overflows"));
            };
            let mut output = Sequence::new(
                current.frames,
                out_channels,
                vec![0.0; out_len],
            )?;
            if gpu::try_chain(
                &ops,
                &current.values,
                current.frames,
                current.channels,
                &mut output.values,
            ) {
                current = output;
            } else {
                for &leaf in &leaves[start..position] {
                    current = self.execute(leaf, &current, flush)?;
                }
            }
        }
        Ok(current)
    }
}
