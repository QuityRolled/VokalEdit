use super::super::{Result, stream::buffer::slice, tensor::Tensor};
use super::{Note, Record, clock_seeds, expand_range, segments};
use std::{collections::HashMap, ops::Range};

/// Note-level data is retained; frame features are materialized only as the stream asks for them.
pub(crate) struct Features {
    notes: Vec<Note>,
    records: Vec<Record>,
    encoded: Tensor,
    timing: Tensor,
    seeds: Tensor,
    frames: usize,
    players: usize,
    explicit_vibrato: bool,
}

impl Features {
    pub fn new(
        notes: Vec<Note>,
        records: Vec<Record>,
        encoded: Tensor,
        timing: Tensor,
        frames: usize,
        players: usize,
        explicit_vibrato: bool,
    ) -> Self {
        let seeds = clock_seeds(&notes, frames, 7, 4);
        Self {
            notes,
            records,
            encoded,
            timing,
            seeds,
            frames,
            players,
            explicit_vibrato,
        }
    }

    pub fn shapes(&self) -> HashMap<u32, Vec<usize>> {
        HashMap::from([
            (400, vec![1, self.frames, 518]),
            (
                410,
                vec![
                    1,
                    self.frames / 4,
                    if self.explicit_vibrato { 3 } else { 2 },
                ],
            ),
            (411, self.seeds.shape.clone()),
        ])
    }

    pub fn read(&self, tag: u32, range: Range<usize>, pitch: &Tensor) -> Result<Tensor> {
        match tag {
            411 => slice(&self.seeds, range),
            410 => {
                let width = if self.explicit_vibrato { 3 } else { 2 };
                let mut data = vec![0.; range.len() * width];
                for row in data.chunks_mut(width) {
                    row[0] = 0.5;
                }
                for note in self
                    .notes
                    .iter()
                    .filter(|n| n.linked_before && n.linked_after)
                {
                    let begin = (note.start / 4).max(range.start);
                    let end = ((note.start + note.length) / 4).min(range.end);
                    for frame in begin..end {
                        data[(frame - range.start) * width] =
                            super::super::naturalness::timbre(self.players);
                    }
                }
                Ok(Tensor::new(vec![1, range.len(), width], data))
            }
            400 => {
                let encoded = expand_range(&self.encoded, &self.records, range.clone());
                let mut data = vec![0.; range.len() * 518];
                for (row, frame) in range.clone().enumerate() {
                    data[row * 518..row * 518 + 512]
                        .copy_from_slice(&encoded.data[row * 512..(row + 1) * 512]);
                    data[row * 518 + 512] = 0.5;
                    data[row * 518 + 515] = pitch.get(frame);
                }
                for (begin, end, index, context) in segments(&self.notes, self.frames) {
                    let row = self
                        .records
                        .iter()
                        .position(|r| r.note == Some(index))
                        .unwrap();
                    let end = end.min(self.frames);
                    for frame in begin.max(range.start)..end.min(range.end) {
                        let at = (frame - range.start) * 518;
                        data[at + 512] = self.notes[index].dynamic;
                        data[at + 513] = self.timing.get(row * self.timing.shape[2] + 1);
                        if context == 0 {
                            data[at + 514] = 1.;
                            data[at + 516] = (frame - begin) as f32;
                            data[at + 517] = (end - frame - 1) as f32;
                        }
                    }
                }
                Ok(Tensor::new(vec![1, range.len(), 518], data))
            }
            _ => Err("Unknown instrument latent input".into()),
        }
    }
}
