use super::Runtime;
use crate::synthesis::audio::live::{LIVE_BLOCK_FRAMES, LIVE_SAMPLE_RATE};
use std::ops::Range;

impl Runtime {
    pub fn rendering_ranges(&self, track: u64, reference: u64, visible: Range<f64>) -> Vec<Range<f64>> {
        let mut ranges = Vec::new();
        let mut include = |start: f64, end: f64| {
            if start < visible.end && visible.start < end {
                ranges.push(start..end);
            }
        };
        if let Some(output) = self.instruments.mixer.tracks.get(&track) {
            if let Some(pending) = &output.pending {
                include(pending.start as f64 / 48000.0, pending.end as f64 / 48000.0);
            }
        } else if let Some(pending) = self.instruments.pending.get(&reference) {
            if self.instruments.is_scanning() {
                include(0.0, f64::INFINITY);
            } else {
                include(pending.start as f64 / 48000.0, pending.end as f64 / 48000.0);
            }
        } else {
            for (owner, request) in &self.planner.plan().requests {
                if owner.0 != reference || self.binding_errors.contains_key(&owner.reference()) {
                    continue;
                }
                let rate = f64::from(request.coverage.sample_rate);
                let start = (request.coverage.sample_start.0 as f64 / rate).max(visible.start);
                let end = (request.coverage.sample_end.0 as f64 / rate).min(visible.end);
                if start >= end {
                    continue;
                }
                let voice = self.routes.get(&owner.reference()).and_then(|key| self.voices.get(key));
                if voice.is_some_and(|voice| voice.error.is_some()
                    || voice.failures.iter().any(|(failed, _)| failed == owner)) {
                    continue;
                }
                if let Some(live) = voice.and_then(|voice| voice.live.as_ref()).and_then(|tracks| tracks.get(&track)) {
                    let first = (start.max(0.0) * f64::from(LIVE_SAMPLE_RATE)) as usize / LIVE_BLOCK_FRAMES;
                    let last = ((end.max(0.0) * f64::from(LIVE_SAMPLE_RATE)).ceil() as usize)
                        .div_ceil(LIVE_BLOCK_FRAMES).min(live.block_count());
                    for block in first..last {
                        if live.block_seq(block) == Some(0) {
                            include((request.coverage.sample_start.0 as f64 / rate)
                                    .max((block * LIVE_BLOCK_FRAMES) as f64 / f64::from(LIVE_SAMPLE_RATE)),
                                (request.coverage.sample_end.0 as f64 / rate)
                                    .min(((block + 1) * LIVE_BLOCK_FRAMES) as f64 / f64::from(LIVE_SAMPLE_RATE)));
                        }
                    }
                } else if !voice.is_some_and(|voice| voice.owners.iter().any(|published| published.owner == *owner)) {
                    include(request.coverage.sample_start.0 as f64 / rate,
                        request.coverage.sample_end.0 as f64 / rate);
                }
            }
        }
        ranges.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut merged: Vec<Range<f64>> = Vec::new();
        for range in ranges {
            if let Some(previous) = merged.last_mut()
                && range.start <= previous.end
            {
                previous.end = previous.end.max(range.end);
            } else {
                merged.push(range);
            }
        }
        merged
    }
}
