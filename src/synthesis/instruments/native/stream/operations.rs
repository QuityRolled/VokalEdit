use super::super::{Result, program::Node, tensor::Tensor};
use super::{Graph, Input, buffer::slice, geometry, ports};
use std::{ops::Range, sync::Arc};

impl Graph {
    pub(super) fn compute(
        &mut self,
        index: usize,
        node: &Node,
        range: Range<usize>,
        input: &mut Input<'_>,
    ) -> Result<Tensor> {
        let nodes = self.program.nodes.clone();
        let module = ports(node)
            .find(|p| nodes[*p].kind == 2)
            .map(|p| (p, nodes[p].clone()));
        let arguments: Vec<_> = ports(node).filter(|p| nodes[*p].kind != 2).collect();
        if (0x804..=0x806).contains(&node.opcode) {
            let (module_index, module) = module.ok_or("Instrument streaming conditional module")?;
            let network = self
                .program
                .conditional(module_index, &module, node.opcode)?;
            let mut state = self.conditional.remove(&index).unwrap_or_default();
            let cancel = self.cancel.clone();
            let total = self.shapes[index][1];
            let result = network.advance(
                &mut state,
                range,
                total,
                &cancel,
                &mut |argument, frames| self.request(arguments[argument], frames, input),
            );
            self.conditional.insert(index, state);
            return result;
        }
        if node.opcode == 0xb00 && arguments.len() == 1 {
            let source = arguments[0];
            let total = self.shapes[source][1];
            let hop = node.p(1);
            if range.start % hop != 0 || range.end % hop != 0 {
                return Err("Instrument harmonic output alignment".into());
            }
            let mut state = self.harmonics.remove(&index).unwrap_or_default();
            let first = if range.start == 0 {
                0
            } else {
                range.start / hop + 1
            };
            let last = range.end / hop;
            let frequencies =
                self.request(source, first.min(total - 1)..(last + 1).min(total), input)?;
            let result = state.advance(
                &frequencies,
                first.min(total - 1),
                last,
                total,
                node.p(0),
                hop,
            );
            self.harmonics.insert(index, state);
            return result;
        }
        let mut args = Vec::new();
        let mut first = 0;
        for (argument, port) in arguments.iter().copied().enumerate() {
            if node.opcode == 0x200 && argument == 1 {
                break;
            }
            let timed = self.stream_metadata[port][0] != 0;
            let frames = if timed {
                geometry::bounds(
                    node,
                    module.as_ref().map(|(_, m)| m),
                    range.clone(),
                    self.shapes[port][1],
                    self.reach[index],
                )
            } else {
                0..1
            };
            if argument == 0 {
                first = frames.start;
            }
            args.push(self.request(port, frames, input)?);
        }
        if node.opcode == 0x200 {
            return pad(node, &args[0], first, self.shapes[arguments[0]][1], range);
        }
        if node.opcode == 0x807 {
            return self.program.advance_gru(
                &module.ok_or("Instrument stream GRU module")?.1,
                &args[0],
                &mut self.gru[index],
            );
        }
        if node.opcode == 0xa02 {
            let shape = Tensor::broadcast_shape(&args.iter().collect::<Vec<_>>())?;
            let channels = shape[2];
            let state = &mut self.recurrence[index];
            if state.is_empty() {
                state.resize(channels, 0.);
                if node.p(0) == 2 {
                    for (channel, value) in state.iter_mut().enumerate() {
                        *value = args[0].broadcast(&[0, 0, channel]) as f64;
                    }
                } else if node.p(0) != 0 {
                    return Err("Instrument recurrence initialization".into());
                }
            }
            let mut result = vec![0.; shape.iter().product()];
            for channel in 0..channels {
                for frame in 0..shape[1] {
                    state[channel] = state[channel]
                        * args[1].broadcast(&[0, frame, channel]) as f64
                        + args[0].broadcast(&[0, frame, channel]) as f64;
                    result[frame * channels + channel] = state[channel] as f32;
                }
            }
            return Ok(Tensor::new(shape, result));
        }
        let mut local = node.clone();
        let base = match node.opcode {
            0x100 => (first * (node.p(2) + 1)) as isize,
            0x801 => {
                local.params[..8].fill(0);
                (first * module.as_ref().unwrap().1.p(0)) as isize - node.p(0) as isize
            }
            0x903 => (first * node.p(0)) as isize,
            0xb00 | 0xb02 => (first * node.p(1)) as isize,
            _ => range.start as isize,
        };
        let result = self.program.operation(&local, &args, module)?;
        let start = usize::try_from(range.start as isize - base)
            .map_err(|_| "Instrument stream output origin")?;
        if start == 0 && result.shape[1] == range.len() {
            return Ok(result);
        }
        slice(&result, start..start + range.len())
    }
}

fn pad(
    node: &Node,
    source: &Tensor,
    first: usize,
    source_frames: usize,
    range: Range<usize>,
) -> Result<Tensor> {
    let channels = source.shape[2];
    let mut real = vec![0.; range.len() * channels];
    let mut imaginary = source.imag.as_ref().map(|_| vec![0.; real.len()]);
    for (row, frame) in range.clone().enumerate() {
        let (source_frame, fill) = if frame < node.p(2) {
            ((node.p(0) == 1).then_some(0), node.f(1))
        } else if frame - node.p(2) < source_frames {
            (Some(frame - node.p(2)), 0.)
        } else {
            ((node.p(3) == 1).then_some(source_frames - 1), node.f(4))
        };
        for channel in 0..channels {
            let destination = row * channels + channel;
            if let Some(frame) = source_frame {
                let flat = (frame - first) * channels + channel;
                real[destination] = source.get(flat);
                if let (Some(output), Some(input)) = (&mut imaginary, &source.imag) {
                    output[destination] = input[source.index(flat)];
                }
            } else {
                let fill = if node.dtype == 242 {
                    f32::from_bits(fill as u32)
                } else {
                    fill
                };
                real[destination] = fill;
                if let Some(output) = &mut imaginary {
                    output[destination] = fill;
                }
            }
        }
    }
    let mut result = Tensor::new(vec![1, range.len(), channels], real);
    result.imag = imaginary.map(Arc::new);
    Ok(result)
}
