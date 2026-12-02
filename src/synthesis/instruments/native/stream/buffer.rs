use super::super::{Result, tensor::Tensor};
use std::{ops::Range, sync::Arc};

const MAX_POOL_BYTES: usize = 24 * 1024 * 1024;
const MIN_POOL_ELEMS: usize = 4096;

#[derive(Default)]
pub(crate) struct Pool {
    free: Vec<Vec<f32>>,
    bytes: usize,
}

impl Pool {
    pub fn take(&mut self, min_elems: usize) -> Vec<f32> {
        let mut best: Option<(usize, usize)> = None;
        for (idx, v) in self.free.iter().enumerate() {
            let cap = v.capacity();
            if cap >= min_elems && best.is_none_or(|(_, best_cap)| cap < best_cap) {
                best = Some((idx, cap));
            }
        }
        if let Some((idx, cap)) = best {
            let mut v = self.free.swap_remove(idx);
            self.bytes -= cap * std::mem::size_of::<f32>();
            v.clear();
            return v;
        }
        Vec::with_capacity(min_elems)
    }

    pub fn recycle(&mut self, mut v: Vec<f32>) {
        let cap = v.capacity();
        let vec_bytes = cap * std::mem::size_of::<f32>();
        if cap < MIN_POOL_ELEMS || vec_bytes > MAX_POOL_BYTES {
            return;
        }
        v.clear();
        while self.bytes + vec_bytes > MAX_POOL_BYTES {
            let Some((idx, _)) = self
                .free
                .iter()
                .enumerate()
                .min_by_key(|(_, buf)| buf.capacity())
            else {
                return;
            };
            if self.free[idx].capacity() >= cap {
                return;
            }
            let evicted = self.free.swap_remove(idx);
            self.bytes -= evicted.capacity() * std::mem::size_of::<f32>();
        }
        self.bytes += vec_bytes;
        self.free.push(v);
    }
}

/// Contiguous sliding ring/arena buffer for streaming graph nodes and WaveNet layer states.
/// Pre-allocates lazily from a caller-provided free pool and recycles drained or tiny-tail buffers.
#[derive(Default)]
pub(crate) struct Buffer {
    real: Vec<f32>,
    imag: Option<Vec<f32>>,
    shape: Vec<usize>,
    frame_elems: usize,
    head_frame: usize,
    pub origin: usize,
    pub end: usize,
}

impl Buffer {
    pub fn append_pooled(&mut self, mut value: Tensor, pool: &mut Pool) {
        let frames = value.shape.get(1).copied().unwrap_or(0);
        if frames == 0 {
            return;
        }
        let frame_elems = value.shape.get(2..).map_or(1, |s| s.iter().product::<usize>());
        if self.shape.is_empty() {
            self.shape = value.shape.clone();
            self.frame_elems = frame_elems;
        }
        if self.origin == self.end && value.is_full_contiguous() {
            match Arc::try_unwrap(value.data) {
                Ok(vec) => {
                    let old = std::mem::replace(&mut self.real, vec);
                    pool.recycle(old);
                    if let Some(im_arc) = value.imag {
                        match Arc::try_unwrap(im_arc) {
                            Ok(im_vec) => {
                                if let Some(old_im) = self.imag.replace(im_vec) {
                                    pool.recycle(old_im);
                                }
                            }
                            Err(im_arc) => {
                                let im_dst = self.imag.get_or_insert_with(|| pool.take(im_arc.len()));
                                im_dst.clear();
                                im_dst.extend_from_slice(&im_arc);
                            }
                        }
                    } else if let Some(old_im) = self.imag.take() {
                        pool.recycle(old_im);
                    }
                    self.head_frame = 0;
                    self.end += frames;
                    return;
                }
                Err(arc) => {
                    value.data = arc;
                }
            }
        }
        let real = value.real_slice();
        let imag = value.imag_slice();
        self.append_parts_pooled(&real, imag.as_deref(), &value.shape, pool);
    }

    pub fn append_slice_pooled(
        &mut self,
        real: &[f32],
        frames: usize,
        width: usize,
        pool: &mut Pool,
    ) {
        let shape = [1, frames, width];
        self.append_parts_pooled(real, None, &shape, pool);
    }

    fn append_parts_pooled(
        &mut self,
        real: &[f32],
        imag: Option<&[f32]>,
        shape: &[usize],
        pool: &mut Pool,
    ) {
        let frames = shape.get(1).copied().unwrap_or(0);
        if frames == 0 {
            return;
        }
        let frame_elems = shape.get(2..).map_or(1, |s| s.iter().product::<usize>());
        if self.shape.is_empty() {
            self.shape = shape.to_vec();
            self.frame_elems = frame_elems;
        }
        let live_elems = (self.end - self.origin) * self.frame_elems;
        let head_elems = self.head_frame * self.frame_elems;
        if self.real.capacity() < live_elems + real.len() {
            let mut next = pool.take(live_elems + real.len());
            if live_elems > 0 {
                next.extend_from_slice(&self.real[head_elems..head_elems + live_elems]);
            }
            let old = std::mem::replace(&mut self.real, next);
            pool.recycle(old);
            if let Some(im) = &mut self.imag {
                let mut next_im = pool.take(live_elems + real.len());
                if live_elems > 0 {
                    next_im.extend_from_slice(&im[head_elems..head_elems + live_elems]);
                }
                let old_im = std::mem::replace(im, next_im);
                pool.recycle(old_im);
            }
            self.head_frame = 0;
        } else if self.head_frame > 0 && self.real.len() + real.len() > self.real.capacity() {
            self.real
                .copy_within(head_elems..head_elems + live_elems, 0);
            self.real.truncate(live_elems);
            if let Some(im) = &mut self.imag {
                im.copy_within(head_elems..head_elems + live_elems, 0);
                im.truncate(live_elems);
            }
            self.head_frame = 0;
        }
        if let Some(im_src) = imag {
            let im = self.imag.get_or_insert_with(|| {
                let mut v = Vec::with_capacity(self.real.capacity());
                v.resize(self.real.len(), 0.);
                v
            });
            im.extend_from_slice(im_src);
        } else if let Some(im) = &mut self.imag {
            im.resize(self.real.len() + real.len(), 0.);
        }
        self.real.extend_from_slice(real);
        self.end += frames;
    }

    pub fn has_imag(&self) -> bool {
        self.imag.is_some()
    }

    pub fn read_slice(&self, range: Range<usize>) -> Result<&[f32]> {
        if range.is_empty() || range.end > self.end {
            return Err("Invalid instrument stream buffer range".into());
        }
        if range.start < self.origin {
            return Err("Instrument stream history was released too early".into());
        }
        let start = (self.head_frame + range.start - self.origin) * self.frame_elems;
        let end = (self.head_frame + range.end - self.origin) * self.frame_elems;
        Ok(&self.real[start..end])
    }

    pub fn read_imag_slice(&self, range: Range<usize>) -> Option<&[f32]> {
        if range.is_empty() || range.start < self.origin || range.end > self.end {
            return None;
        }
        self.imag.as_ref().map(|im| {
            let start = (self.head_frame + range.start - self.origin) * self.frame_elems;
            let end = (self.head_frame + range.end - self.origin) * self.frame_elems;
            &im[start..end]
        })
    }

    pub fn read(&self, range: Range<usize>) -> Result<Tensor> {
        let re = self.read_slice(range.clone())?;
        let mut out_shape = self.shape.clone();
        out_shape[1] = range.len();
        let mut tensor = Tensor::new(out_shape, re.to_vec());
        if let Some(im) = &self.imag {
            let start = (self.head_frame + range.start - self.origin) * self.frame_elems;
            let end = (self.head_frame + range.end - self.origin) * self.frame_elems;
            tensor.imag = Some(Arc::new(im[start..end].to_vec()));
        }
        Ok(tensor)
    }

    pub fn discard_before(&mut self, frame: usize) {
        let target = frame.min(self.end);
        if target > self.origin {
            self.head_frame += target - self.origin;
            self.origin = target;
            if self.origin == self.end {
                self.real.clear();
                if let Some(im) = &mut self.imag {
                    im.clear();
                }
                self.head_frame = 0;
            }
        }
    }

    pub fn discard_before_pooled(&mut self, frame: usize, pool: &mut Pool) {
        self.discard_before(frame);
        let live_elems = (self.end - self.origin) * self.frame_elems;
        if self.origin == self.end {
            if self.real.capacity() >= MIN_POOL_ELEMS {
                pool.recycle(std::mem::take(&mut self.real));
            }
            if let Some(im) = self.imag.as_mut()
                && im.capacity() >= MIN_POOL_ELEMS
            {
                pool.recycle(std::mem::take(im));
            }
            return;
        }
        if self.real.capacity() >= 32768 && live_elems.saturating_mul(8) <= self.real.capacity() {
            let head_elems = self.head_frame * self.frame_elems;
            let mut small = Vec::with_capacity(live_elems * 2);
            small.extend_from_slice(&self.real[head_elems..head_elems + live_elems]);
            let old = std::mem::replace(&mut self.real, small);
            pool.recycle(old);
            if let Some(im) = &mut self.imag {
                let mut small_im = Vec::with_capacity(live_elems * 2);
                small_im.extend_from_slice(&im[head_elems..head_elems + live_elems]);
                let old_im = std::mem::replace(im, small_im);
                pool.recycle(old_im);
            }
            self.head_frame = 0;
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
