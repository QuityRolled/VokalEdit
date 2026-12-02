pub(super) mod buffer;
mod geometry;
mod harmonics;
mod operations;

use super::{
    Result, conditional,
    program::{Node, Program, stream_profiles},
    tensor::Tensor,
};
use buffer::{Buffer, owned};
use std::{
    collections::HashMap,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) type Input<'a> = dyn FnMut(u32, Range<usize>) -> Result<Tensor> + 'a;

pub(super) struct Graph {
    program: Program,
    shapes: Vec<Vec<usize>>,
    reachable: Vec<bool>,
    buffers: Vec<Buffer>,
    constants: Vec<Option<Tensor>>,
    recurrence: Vec<Vec<f64>>,
    gru: Vec<Vec<f32>>,
    harmonics: HashMap<usize, harmonics::Harmonics>,
    conditional: HashMap<usize, conditional::stream::State>,
    reach: Vec<(usize, usize)>,
    quantum: Vec<usize>,
    stream_metadata: Arc<[[u32; 4]]>,
    outputs: HashMap<u32, usize>,
    external_keep: HashMap<usize, usize>,
    output_floor: Vec<usize>,
    consumers: Vec<Vec<usize>>,
    cancel: Arc<AtomicBool>,
}

impl Graph {
    pub fn new(
        mut program: Program,
        inputs: &HashMap<u32, Vec<usize>>,
        tags: &[u32],
        block_frames: usize,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self> {
        let nodes = program.nodes.clone();
        let count = nodes.len();
        let mut outputs = HashMap::new();
        for tag in tags {
            let index = nodes
                .iter()
                .position(|n| n.tag == *tag)
                .ok_or("Instrument stream output absent")?;
            outputs.insert(*tag, index);
        }
        let mut reachable = vec![false; count];
        let mut pending: Vec<_> = outputs.values().copied().collect();
        while let Some(index) = pending.pop() {
            if reachable[index] {
                continue;
            }
            reachable[index] = true;
            for port in ports(&nodes[index]) {
                if port >= index {
                    return Err("Instrument stream dependency order".into());
                }
                pending.push(port);
            }
        }
        let profile = stream_profiles::select(&program.stream_profiles, block_frames, false)
            .ok_or("Instrument streaming profiles absent")?;
        let stream_metadata = profile.nodes.clone();
        let mut shapes = vec![Vec::new(); count];
        let mut reach = vec![(0, 0); count];
        let mut quantum = vec![1; count];
        for index in 0..count {
            let node = &nodes[index];
            if !reachable[index] || node.kind == 2 {
                continue;
            }
            let metadata = stream_metadata[index];
            quantum[index] = (metadata[0] as usize).max(1);
            shapes[index] = if let Some(shape) = inputs.get(&node.tag) {
                shape.clone()
            } else if node.kind == 1 && node.opcode == 0 {
                node.shape.clone()
            } else {
                let module = ports(node).find(|p| nodes[*p].kind == 2);
                if (0x804..=0x806).contains(&node.opcode) {
                    let module = module.ok_or("Instrument stream conditional module")?;
                    reach[index] = program
                        .conditional(module, &nodes[module], node.opcode)?
                        .reach();
                }
                let args: Vec<_> = ports(node)
                    .filter(|p| nodes[*p].kind != 2)
                    .map(|p| shapes[p].clone())
                    .collect();
                geometry::shape(node, &args, module.map(|p| &nodes[p]))?
            };
            if node.opcode == 0x903 {
                let first = ports(node).find(|p| nodes[*p].kind != 2).unwrap();
                reach[index].0 = 2 * (shapes[first][2] - 1);
            }
        }
        let mut consumers = vec![Vec::new(); count];
        for (index, node) in nodes.iter().enumerate().filter(|(i, _)| reachable[*i]) {
            for port in ports(node).filter(|p| nodes[*p].kind != 2) {
                consumers[port].push(index);
            }
        }
        let mut output_floor = vec![usize::MAX; count];
        for index in outputs.values() {
            output_floor[*index] = 0;
        }
        Ok(Self {
            program,
            shapes,
            reachable,
            buffers: (0..count).map(|_| Buffer::default()).collect(),
            constants: vec![None; count],
            recurrence: vec![Vec::new(); count],
            gru: vec![Vec::new(); count],
            harmonics: HashMap::new(),
            conditional: HashMap::new(),
            reach,
            quantum,
            stream_metadata,
            outputs,
            external_keep: HashMap::new(),
            output_floor,
            consumers,
            cancel,
        })
    }

    pub fn shape(&self, tag: u32) -> Result<&[usize]> {
        self.outputs
            .get(&tag)
            .map(|i| self.shapes[*i].as_slice())
            .ok_or("Instrument stream output shape absent".into())
    }

    pub fn set_cancel(&mut self, cancel: Arc<AtomicBool>) {
        self.program.set_cancel(cancel.clone());
        self.cancel = cancel;
    }

    pub fn read(&mut self, tag: u32, range: Range<usize>, input: &mut Input<'_>) -> Result<Tensor> {
        let index = *self
            .outputs
            .get(&tag)
            .ok_or("Instrument stream output absent")?;
        self.external_keep
            .entry(index)
            .and_modify(|first| *first = (*first).min(range.start))
            .or_insert(range.start);
        self.request(index, range, input)
    }

    fn request(
        &mut self,
        index: usize,
        range: Range<usize>,
        input: &mut Input<'_>,
    ) -> Result<Tensor> {
        let node = self.program.nodes[index].clone();
        if self.stream_metadata[index][0] == 0 {
            if let Some(value) = &self.constants[index] {
                return Ok(value.clone());
            }
            let value = if node.kind == 1 && node.opcode == 0 {
                self.program
                    .tensor(
                        *node
                            .resources
                            .get(&0)
                            .ok_or("Instrument stream constant resource")?,
                        node.dtype,
                    )?
                    .view(node.shape.clone(), node.strides.clone(), node.offset)?
            } else {
                let mut args = Vec::new();
                for port in ports(&node)
                    .filter(|p| self.program.nodes[*p].kind != 2)
                    .collect::<Vec<_>>()
                {
                    args.push(self.request(port, 0..1, input)?);
                }
                self.program.operation(&node, &args, None)?
            };
            self.constants[index] = Some(value.clone());
            return Ok(value);
        }
        if range.is_empty() || range.end > self.shapes[index][1] {
            return Err(format!(
                "Invalid instrument stream interval for node {index}: {range:?}, shape {:?}",
                self.shapes[index]
            ));
        }
        let start = self.buffers[index].end;
        if range.end > start {
            if self.cancel.load(Ordering::Relaxed) {
                return Err("Instrument render cancelled".into());
            }
            let end = range.end.div_ceil(self.quantum[index]) * self.quantum[index];
            let end = end.min(self.shapes[index][1]);
            let value = if node.opcode == 0 && matches!(node.kind, 0 | 3) {
                input(node.tag, start..end)?
            } else {
                self.compute(index, &node, start..end, input)?
            };
            if value.shape[1] != end - start || value.shape[0] != 1 {
                return Err(format!(
                    "Instrument stream node {index} returned {:?} for {start}..{end}",
                    value.shape
                ));
            }
            if node.dtype != 242 && !value.finite() {
                return Err(format!("Nonfinite instrument stream node {index}"));
            }
            let value = if node.opcode == 2 {
                owned(value)
            } else {
                value
            };
            self.buffers[index].append(value);
            for parent in ports(&node)
                .filter(|p| self.program.nodes[*p].kind != 2)
                .collect::<Vec<_>>()
            {
                self.release_node(parent);
            }
        }
        self.buffers[index].read(range)
    }

    pub fn release_consumed(&mut self) {
        for (index, first) in &self.external_keep {
            self.output_floor[*index] = *first;
        }
        for index in 0..self.buffers.len() {
            if self.reachable[index] {
                self.release_node(index);
            }
        }
        self.external_keep.clear();
    }

    fn release_node(&mut self, index: usize) {
        if self.program.nodes[index].kind == 2
            || self.stream_metadata[index][0] == 0
        {
            return;
        }
        let mut keep = self.buffers[index].end.min(self.output_floor[index]);
        for consumer in &self.consumers[index] {
            let next = self.buffers[*consumer].end;
            if next == self.shapes[*consumer][1] {
                continue;
            }
            let node = &self.program.nodes[*consumer];
            let module = ports(node)
                .find(|p| self.program.nodes[*p].kind == 2)
                .map(|p| &self.program.nodes[p]);
            keep = keep.min(
                geometry::bounds(
                    node,
                    module,
                    next..next + 1,
                    self.shapes[index][1],
                    self.reach[*consumer],
                )
                .start,
            );
        }
        self.buffers[index].discard_before(keep);
    }
}

fn ports(node: &Node) -> impl Iterator<Item = usize> + '_ {
    node.ports
        .iter()
        .copied()
        .filter(|p| *p != 65535)
        .map(usize::from)
}
