use super::super::rendered::VisualSnapshot;
use super::{
    CacheStats, Completion, OwnerId, PublishedOwner, RenderCache, RenderJob, RenderedClip,
    RetryOutcome, State,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

impl RenderCache {

    pub fn finish(
        &mut self,
        job: &RenderJob,
        result: Result<Arc<RenderedClip>, String>,
    ) -> Completion {
        let current = self.owners.get_mut(&job.request.owner).filter(|owner| {
            !job.is_cancelled()
                && job.generation == self.generation
                && owner.request.epoch == job.request.epoch
                && owner.request.coverage == job.request.coverage
                && *owner.request.input == *job.request.input
                && match (&owner.committed, &job.base) {
                    (Some(current), Some(base)) => Arc::ptr_eq(current, base),
                    (None, None) => true,
                    _ => false,
                }
                && matches!(&owner.state, State::Running(active) if active.serial == job.serial)
        });
        let Some(owner) = current else {
            self.discarded = self.discarded.saturating_add(1);
            return Completion::Discarded;
        };
        match result {
            Ok(rendered) => {
                owner.complete(rendered);
                self.advance_publication();
                Completion::Published
            }
            Err(error) => {
                owner.state = State::Failed(error.clone());
                self.advance_publication();
                Completion::Failed(error)
            }
        }
    }

    /// True when this exact job is still the active running job for its
    /// owner. Late results from a timed-out/cancelled preparation use this to
    /// avoid touching a newer retry of the same note group.
    pub fn is_running(&self, job: &RenderJob) -> bool {
        self.owners.get(&job.request.owner).is_some_and(|owner| {
            job.generation == self.generation
                && matches!(&owner.state, State::Running(active) if active.serial == job.serial)
        })
    }

    /// Fails a running job. A first failure goes back to the queue so note
    /// groups do not disappear silently; after `max_attempts` the failure is
    /// final and is published through the render cache.
    pub fn fail_or_retry(
        &mut self,
        job: &RenderJob,
        error: String,
        max_attempts: u32,
    ) -> RetryOutcome {
        let max_attempts = max_attempts.max(1);
        let current = self.owners.get_mut(&job.request.owner).filter(|owner| {
            !job.is_cancelled()
                && job.generation == self.generation
                && owner.request.epoch == job.request.epoch
                && owner.request.coverage == job.request.coverage
                && *owner.request.input == *job.request.input
                && match (&owner.committed, &job.base) {
                    (Some(current), Some(base)) => Arc::ptr_eq(current, base),
                    (None, None) => true,
                    _ => false,
                }
                && matches!(&owner.state, State::Running(active) if active.serial == job.serial)
        });
        let Some(owner) = current else {
            self.discarded = self.discarded.saturating_add(1);
            return RetryOutcome::Discarded;
        };
        job.cancel();
        if should_retry(owner.attempts, max_attempts) {
            let failed_attempt = owner.attempts;
            owner.state = State::Queued;
            self.reused_revision = None;
            self.advance_publication();
            RetryOutcome::Requeued { failed_attempt, max_attempts }
        } else {
            owner.state = State::Failed(error.clone());
            self.advance_publication();
            RetryOutcome::Failed(error)
        }
    }

    pub fn retry_failed(&mut self, id: OwnerId) -> bool {
        if let Some(owner) = self.owners.get_mut(&id)
            && matches!(owner.state, State::Failed(_))
        {
            owner.state = State::Queued;
            owner.attempts = 0;
            self.reused_revision = None;
            true
        } else {
            false
        }
    }

    pub fn failure(&self, id: OwnerId) -> Option<&str> {
        match &self.owners.get(&id)?.state {
            State::Failed(error) => Some(error),
            _ => None,
        }
    }

    pub fn snapshot(&self) -> Vec<PublishedOwner> {
        self.owners
            .iter()
            .filter_map(|(&id, owner)| {
                let completed = owner.ready()?;
                (!owner.controls.reference_muted).then(|| PublishedOwner {
                    owner: id,
                    coverage: owner.request.coverage,
                    controls: owner.controls.clone(),
                    audio: Arc::clone(&completed.clip.audio),
                    visuals: Arc::clone(&completed.clip.visuals),
                })
            })
            .collect()
    }

    pub fn visual_snapshot(&self) -> BTreeMap<OwnerId, VisualSnapshot> {
        self.owners
            .iter()
            .filter_map(|(&id, owner)| {
                let completed = owner.ready()?;
                Some((
                    id,
                    VisualSnapshot {
                        data: Arc::clone(&completed.clip.visuals),
                        input: Arc::clone(&completed.input),
                    },
                ))
            })
            .collect()
    }

    pub fn publication_revision(&self) -> u64 {
        self.publication_revision
    }

    pub fn stats(&self) -> CacheStats {
        let mut stats = CacheStats {
            discarded_completions: self.discarded,
            ..CacheStats::default()
        };
        let mut seen = BTreeSet::new();
        for owner in self.owners.values() {
            match &owner.state {
                State::Queued => stats.queued += 1,
                State::Running(_) => stats.running += 1,
                State::Failed(_) => stats.failed += 1,
                State::Ready => stats.ready += 1,
            }
            if let Some(completed) = &owner.committed
                && seen.insert(Arc::as_ptr(&completed.clip))
            {
                stats.current_render_bytes += completed.clip.memory_bytes();
            }
        }
        stats
    }
}

fn should_retry(attempts_used: u32, max_attempts: u32) -> bool {
    attempts_used > 0 && attempts_used < max_attempts
}

#[cfg(test)]
mod tests {
    use super::should_retry;

    #[test]
    fn retry_budget_requeues_once_then_fails() {
        // First take increments attempts to 1; one requeue is allowed with a
        // budget of two. The second failure is final.
        assert!(should_retry(1, 2));
        assert!(!should_retry(2, 2));
        assert!(!should_retry(1, 1));
        assert!(!should_retry(0, 0));
    }
}
