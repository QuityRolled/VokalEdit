use std::time::Instant;

use super::{Convolution, ConvolutionError, MatrixError};

pub const TRANSPOSED_CONVOLUTION_TYPE_ID: [u8; 16] = [
    0xbd, 0x96, 0x2b, 0x2e, 0x4a, 0x96, 0x75, 0x93, 0xb0, 0xfd, 0xdc, 0x63, 0x89, 0x97, 0x19, 0x1c,
];

#[derive(Clone)]
pub struct TransposedConvolution {
    inner: Convolution,
}

impl TransposedConvolution {
    pub fn from_convolution(inner: Convolution) -> Self {
        Self { inner }
    }

    pub fn input_channels(&self) -> usize {
        self.inner.input_channels()
    }

    pub fn output_channels(&self) -> usize {
        self.inner.output_channels()
    }

    pub fn output_frames(&self, frames: usize) -> Result<usize, ConvolutionError> {
        Ok(self
            .uncropped_frames(frames)?
            .saturating_sub(self.inner.config.padding * 2))
    }

    fn uncropped_frames(&self, frames: usize) -> Result<usize, ConvolutionError> {
        if frames == 0 {
            return Ok(0);
        }
        (frames - 1)
            .checked_mul(self.inner.config.stride)
            .and_then(|frames| frames.checked_add(self.inner.config.receptive_frames().ok()?))
            .ok_or(MatrixError::InvalidShape.into())
    }

    pub fn stream(&self) -> TransposedConvolutionStream {
        TransposedConvolutionStream {
            operator: self.clone(),
            pending: Vec::new(),
            origin: 0,
            input_frames: 0,
            finished: false,
            gpu: None,
            gpu_rejected: false,
        }
    }

    pub fn execute(&self, input: &[f32]) -> Result<Vec<f32>, ConvolutionError> {
        self.stream().process(input, true)
    }
}

#[derive(Clone)]
struct GpuTransposedState {
    history: Vec<f32>,
    frames: usize,
}

#[derive(Clone)]
pub struct TransposedConvolutionStream {
    operator: TransposedConvolution,
    pending: Vec<f32>,
    origin: usize,
    input_frames: usize,
    finished: bool,
    gpu: Option<GpuTransposedState>,
    gpu_rejected: bool,
}

impl TransposedConvolutionStream {
    pub fn reset(&mut self) {
        self.pending.clear();
        self.origin = 0;
        self.input_frames = 0;
        self.finished = false;
        self.gpu = None;
        self.gpu_rejected = false;
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn pending_frames(&self) -> usize {
        self.pending.len() / self.operator.output_channels()
    }

    fn update_origin(&mut self, stable: usize, end: usize) {
        let op = &self.operator.inner;
        let consumed = end.max(op.config.padding.min(stable)).max(self.origin);
        self.origin = consumed;
    }

    pub fn process(
        &mut self,
        input: &[f32],
        final_chunk: bool,
    ) -> Result<Vec<f32>, ConvolutionError> {
        #[cfg(feature = "synth-profile")]
        let _profile = crate::synthesis::profiling::span("op.transposed_convolution");
        if self.finished {
            return Err(ConvolutionError::Finished);
        }
        if !self.gpu_rejected {
            let try_gpu = if self.gpu.is_some() {
                true
            } else {
                let op = &self.operator.inner;
                let frames = op.input_frames(input)?;
                let count = frames;
                let extent = self.operator.uncropped_frames(count)?;
                let stable = if final_chunk {
                    extent
                } else {
                    count
                        .checked_mul(op.config.stride)
                        .ok_or(MatrixError::InvalidShape)?
                };
                let end = stable.saturating_sub(op.config.padding);
                let start = self.origin.max(op.config.padding);
                let out_frames = end.saturating_sub(start);
                crate::synthesis::gpu::should_offload_transposed(
                    out_frames,
                    op.output_channels(),
                    op.input_channels(),
                    op.config.kernel,
                )
            };
            if try_gpu {
                match self.process_gpu(input, final_chunk)? {
                    Some(output) => return Ok(output),
                    None => {
                        if let Some(state) = self.gpu.take() {
                            self.rebuild_cpu_from(&state.history)?;
                        }
                        self.gpu_rejected = true;
                    }
                }
            } else {
                self.gpu_rejected = true;
            }
        }
        self.process_cpu(input, final_chunk)
    }

    fn rebuild_cpu_from(&mut self, history: &[f32]) -> Result<(), ConvolutionError> {
        self.pending.clear();
        self.origin = 0;
        self.input_frames = 0;
        self.finished = false;
        if !history.is_empty() {
            let _ = self.process_cpu_inner(history, false)?;
        }
        Ok(())
    }

    fn process_gpu(
        &mut self,
        input: &[f32],
        final_chunk: bool,
    ) -> Result<Option<Vec<f32>>, ConvolutionError> {
        let op = &self.operator.inner;
        let frames = op.input_frames(input)?;
        let history_frames = self.gpu.as_ref().map_or(0, |state| state.frames);
        let count = history_frames
            .checked_add(frames)
            .ok_or(MatrixError::InvalidShape)?;
        let extent = self.operator.uncropped_frames(count)?;
        let output_channels = op.output_channels();
        let stable = if final_chunk {
            extent
        } else {
            count
                .checked_mul(op.config.stride)
                .ok_or(MatrixError::InvalidShape)?
        };
        let end = stable.saturating_sub(op.config.padding);
        let start = self.origin.max(op.config.padding);
        let out_frames = end.saturating_sub(start);
        if out_frames == 0 {
            match &mut self.gpu {
                Some(state) => {
                    state.history.extend_from_slice(input);
                    state.frames = count;
                }
                None => {
                    self.gpu = Some(GpuTransposedState {
                        history: input.to_vec(),
                        frames: count,
                    });
                }
            }
            self.input_frames = count;
            if final_chunk {
                self.finished = true;
                self.gpu = None;
            } else {
                self.update_origin(stable, end);
            }
            return Ok(Some(Vec::new()));
        }
        let mut history = self
            .gpu
            .as_ref()
            .map(|state| state.history.clone())
            .unwrap_or_default();
        history.extend_from_slice(input);
        let mut output = vec![0.0f32; out_frames * output_channels];
        let weights = op.weights.packed_values();
        let block_length = op.weights.block_length();
        let used = crate::synthesis::gpu::try_transposed_convolution(
            weights,
            block_length,
            op.input_channels(),
            output_channels,
            op.config.kernel,
            op.config.stride,
            op.config.dilation,
            op.bias.as_deref(),
            &history,
            count,
            start,
            out_frames,
            &mut output,
        )?;
        if !used {
            return Ok(None);
        }
        self.gpu = Some(GpuTransposedState {
            history,
            frames: count,
        });
        self.input_frames = count;
        if final_chunk {
            self.pending.clear();
            self.finished = true;
            self.gpu = None;
        } else {
            self.update_origin(stable, end);
        }
        Ok(Some(output))
    }

    fn process_cpu(
        &mut self,
        input: &[f32],
        final_chunk: bool,
    ) -> Result<Vec<f32>, ConvolutionError> {
        let started = crate::synthesis::gpu::stats_enabled().then(Instant::now);
        let result = self.process_cpu_inner(input, final_chunk);
        if let Some(started) = started {
            crate::synthesis::gpu::record_cpu("tconv", started.elapsed());
        }
        result
    }

    fn process_cpu_inner(
        &mut self,
        input: &[f32],
        final_chunk: bool,
    ) -> Result<Vec<f32>, ConvolutionError> {
        #[cfg(feature = "synth-profile")]
        let _profile = crate::synthesis::profiling::span("kernel.transposed_convolution");
        if self.finished {
            return Err(ConvolutionError::Finished);
        }
        let op = &self.operator.inner;
        let frames = op.input_frames(input)?;
        let count = self
            .input_frames
            .checked_add(frames)
            .ok_or(MatrixError::InvalidShape)?;
        let extent = self.operator.uncropped_frames(count)?;
        let output_channels = op.output_channels();
        let length = extent
            .checked_sub(self.origin)
            .and_then(|frames| frames.checked_mul(output_channels))
            .ok_or(MatrixError::InvalidShape)?;
        let stable = if final_chunk {
            extent
        } else {
            count
                .checked_mul(op.config.stride)
                .ok_or(MatrixError::InvalidShape)?
        };
        let previous_length = self.pending.len();
        self.pending.resize(length, 0.0);

        if let Some(bias) = &op.bias {
            for row in self.pending[previous_length..].chunks_exact_mut(output_channels) {
                row.copy_from_slice(bias);
            }
        }
        for (frame, source) in input.chunks_exact(op.input_channels()).enumerate() {
            for tap in 0..op.config.kernel {
                let target_frame =
                    (self.input_frames + frame) * op.config.stride + tap * op.config.dilation;
                let offset = (target_frame - self.origin) * output_channels;
                let target = &mut self.pending[offset..offset + output_channels];
                op.weights.accumulate(tap, source, target);
            }
        }
        self.input_frames = count;
        let end = stable.saturating_sub(op.config.padding);
        let start = self.origin.max(op.config.padding);
        let output = if end > start {
            self.pending
                [(start - self.origin) * output_channels..(end - self.origin) * output_channels]
                .to_vec()
        } else {
            Vec::new()
        };
        if final_chunk {
            self.pending.clear();
            self.finished = true;
        } else {
            let consumed = end.max(op.config.padding.min(stable)).max(self.origin);
            self.pending
                .drain(..(consumed - self.origin) * output_channels);
            self.origin = consumed;
        }
        Ok(output)
    }
}
