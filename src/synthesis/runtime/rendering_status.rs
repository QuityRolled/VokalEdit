use super::Runtime;
use crate::synthesis::{
    audio::live::{LIVE_BLOCK_FRAMES, LIVE_SAMPLE_RATE},
    plan::GlobalBlick,
};
use std::ops::Range;

impl Runtime {
    pub fn rendering_ranges(&self, track: u64, reference: u64, visible: Range<f64>) -> Vec<Range<f64>> {
        let mut ranges = Vec::new();
        let mut include = |start: f64, end: f64| {
            let clamped_start = start.max(visible.start);
            let clamped_end = end.min(visible.end);
            if clamped_end - clamped_start > 1.0 / 48_000.0 {
                ranges.push(clamped_start..clamped_end);
            }
        };
        if let Some(output) = self.instruments.mixer.tracks.get(&track) {
            if let Some(pending) = &output.pending {
                include(pending.start as f64 / 48000.0, pending.end as f64 / 48000.0);
            } else if !self.instruments.is_scanning()
                && let Some(pending) = self.instruments.pending.get(&reference)
            {
                include(pending.start as f64 / 48000.0, pending.end as f64 / 48000.0);
            }
        } else if let Some(pending) = self.instruments.pending.get(&reference) {
            if self.instruments.is_scanning() {
                include(0.0, f64::INFINITY);
            } else {
                include(pending.start as f64 / 48000.0, pending.end as f64 / 48000.0);
            }
        } else {
            let fx_pending = self.effects.pending_range(track);
            let morph_pending = self.morph_pending_range(track);
            let morph_enabled = self.morph_enabled(track) && self.morph_error(track).is_none();
            for (owner, request) in &self.planner.plan().requests {
                if owner.0 != reference || self.binding_errors.contains_key(&owner.reference()) {
                    continue;
                }
                let rate = f64::from(request.coverage.sample_rate);
                let owner_start = request.coverage.sample_start.0 as f64 / rate;
                let owner_end = request.coverage.sample_end.0 as f64 / rate;
                let start = owner_start.max(visible.start);
                let end = owner_end.min(visible.end);
                if start >= end {
                    continue;
                }
                let voice = self.routes.get(&owner.reference()).and_then(|key| self.voices.get(key));
                if voice.is_some_and(|voice| voice.error.is_some()
                    || voice.failures.iter().any(|(failed, _)| failed == owner))
                {
                    continue;
                }
                let owner_complete = voice
                    .is_some_and(|voice| voice.owners.iter().any(|published| published.owner == *owner));

                if let Some(visuals) = self.visuals.get(owner) {
                    if !owner_complete || !visuals.is_complete() {
                        let start_blick = request.input.tempo.position_at(start).0;
                        let end_blick = request.input.tempo.position_at(end).0;
                        for missing in visuals.pending_ranges(start_blick..end_blick) {
                            let s = request.input.tempo.seconds_at(GlobalBlick(missing.start));
                            let e = request.input.tempo.seconds_at(GlobalBlick(missing.end));
                            include(s.max(owner_start), e.min(owner_end));
                        }
                    }
                } else if let Some(live) = voice.and_then(|voice| voice.live.as_ref()).and_then(|tracks| tracks.get(&track)) {
                    let first = (start.max(0.0) * f64::from(LIVE_SAMPLE_RATE)) as usize / LIVE_BLOCK_FRAMES;
                    let last = ((end.max(0.0) * f64::from(LIVE_SAMPLE_RATE)).ceil() as usize)
                        .div_ceil(LIVE_BLOCK_FRAMES).min(live.block_count());
                    for block in first..last {
                        if live.block_seq(block) == Some(0) {
                            include(
                                owner_start.max((block * LIVE_BLOCK_FRAMES) as f64 / f64::from(LIVE_SAMPLE_RATE)),
                                owner_end.min(((block + 1) * LIVE_BLOCK_FRAMES) as f64 / f64::from(LIVE_SAMPLE_RATE)),
                            );
                        }
                    }
                } else if !owner_complete {
                    include(owner_start, owner_end);
                }

                if let Some(pending) = &fx_pending {
                    include(
                        (pending.start as f64 / f64::from(LIVE_SAMPLE_RATE)).max(owner_start),
                        (pending.end as f64 / f64::from(LIVE_SAMPLE_RATE)).min(owner_end),
                    );
                }
                if morph_enabled && let Some(pending) = &morph_pending {
                    include(
                        (pending.start as f64 / f64::from(LIVE_SAMPLE_RATE)).max(owner_start),
                        (pending.end as f64 / f64::from(LIVE_SAMPLE_RATE)).min(owner_end),
                    );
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
