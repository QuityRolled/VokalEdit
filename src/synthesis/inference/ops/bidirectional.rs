use crate::synthesis::inference::{
    matrix::{MatrixError, check_length},
    recurrent::{Gru, GruState, RecurrentError},
};

pub const BIDIRECTIONAL_GRU_TYPE_ID: [u8; 16] = [
    0xef, 0x24, 0xbd, 0x14, 0x67, 0xa0, 0x69, 0x5f, 0x89, 0x55, 0xfa, 0xdd, 0xb2, 0x90, 0x50, 0xb8,
];

#[derive(Clone)]
pub struct BidirectionalGru {
    forward: Gru,
    backward: Gru,
    output_channels: usize,
}

impl BidirectionalGru {
    pub fn new(forward: Gru, backward: Gru) -> Result<Self, MatrixError> {
        if forward.input_channels() != backward.input_channels() {
            return Err(MatrixError::InvalidShape);
        }
        let output_channels = forward
            .output_channels()
            .checked_add(backward.output_channels())
            .ok_or(MatrixError::InvalidShape)?;
        Ok(Self {
            forward,
            backward,
            output_channels,
        })
    }

    pub fn input_channels(&self) -> usize {
        self.forward.input_channels()
    }

    pub fn output_channels(&self) -> usize {
        self.output_channels
    }

    pub fn new_state(&self) -> [GruState; 2] {
        [self.forward.new_state(), self.backward.new_state()]
    }

    pub fn execute_sequence(
        &self,
        input: &[f32],
        output: &mut [f32],
        frames: usize,
        states: &mut [GruState; 2],
    ) -> Result<(), RecurrentError> {
        let inputs = frames
            .checked_mul(self.input_channels())
            .ok_or(MatrixError::InvalidShape)?;
        let outputs = frames
            .checked_mul(self.output_channels())
            .ok_or(MatrixError::InvalidShape)?;
        check_length("Bidirectional GRU input", inputs, input.len())?;
        check_length("Bidirectional GRU output", outputs, output.len())?;
        for (operator, state) in [&self.forward, &self.backward]
            .into_iter()
            .zip(states.iter())
        {
            check_length(
                "Bidirectional GRU hidden state",
                operator.output_channels(),
                state.hidden().len(),
            )?;
        }
        let channels = self.input_channels();
        let split = self.forward.output_channels();
        let backwards = self.backward.output_channels();
        let cancellation = crate::synthesis::execution::current();
        if frames > 0
            && !cancellation
                .as_ref()
                .is_some_and(|token| token.is_cancelled())
            && let Some(input_len) = frames.checked_mul(channels)
            && let Some(forward_len) = frames.checked_mul(split)
            && let Some(backward_len) = frames.checked_mul(backwards)
        {
            // Both directions fit the GPU engine independently. The backward
            // direction runs on the reversed sequence; the result is flipped back.
            let mut fwd_state = states[0].clone();
            let mut bwd_state = states[1].clone();
            let mut fwd_out = vec![0.0_f32; forward_len];
            let mut rev_in = vec![0.0_f32; input_len];
            for frame in 0..frames {
                let src = &input[frame * channels..(frame + 1) * channels];
                let rev = frames - 1 - frame;
                rev_in[rev * channels..(rev + 1) * channels].copy_from_slice(src);
            }
            let mut bwd_out = vec![0.0_f32; backward_len];
            if self
                .forward
                .try_execute_sequence_gpu(input, &mut fwd_out, frames, &mut fwd_state)?
                && self
                    .backward
                    .try_execute_sequence_gpu(&rev_in, &mut bwd_out, frames, &mut bwd_state)?
            {
                for frame in 0..frames {
                    let dst = &mut output[frame * self.output_channels()..(frame + 1) * self.output_channels()];
                    dst[..split].copy_from_slice(&fwd_out[frame * split..(frame + 1) * split]);
                    let rev = frames - 1 - frame;
                    dst[split..].copy_from_slice(&bwd_out[rev * backwards..(rev + 1) * backwards]);
                }
                states[0] = fwd_state;
                states[1] = bwd_state;
                return Ok(());
            }
        }
        for frame in 0..frames {
            if frame.is_multiple_of(32)
                && cancellation
                    .as_ref()
                    .is_some_and(|token| token.is_cancelled())
            {
                return Err(MatrixError::Cancelled.into());
            }
            self.forward.step(
                &input[frame * channels..(frame + 1) * channels],
                &mut states[0],
            )?;
            let start = frame * self.output_channels;
            output[start..start + split].copy_from_slice(states[0].hidden());

            let reverse = frames - frame - 1;
            self.backward.step(
                &input[reverse * channels..(reverse + 1) * channels],
                &mut states[1],
            )?;
            let start = reverse * self.output_channels;
            output[start + split..start + self.output_channels].copy_from_slice(states[1].hidden());
        }
        Ok(())
    }
}
