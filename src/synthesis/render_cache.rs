mod results;
mod scheduling;
mod types;
mod equivalence;

pub use types::*;

use super::{
    plan::{OwnerId, OwnerInput, OwnerOutputControls, OwnerRequest, RenderPlan},
    rendered::RenderedClip,
};
use std::{collections::BTreeMap, sync::Arc};

enum State {
    Queued,
    Running(RenderJob),
    Ready,
    Failed(String),
}

struct Owner {
    request: Arc<OwnerRequest>,
    controls: OwnerOutputControls,
    state: State,
    committed: Option<Arc<CompletedOwner>>,
    /// Attempts taken for the current job chain. Reset on manual retry and
    /// when a new request replaces the owner.
    attempts: u32,
}

impl Owner {
    fn cancel(&self) {
        if let State::Running(job) = &self.state {
            job.cancel();
        }
    }

    fn audible(&self) -> bool {
        !self.controls.reference_muted && matches!(self.state, State::Ready)
    }

    fn complete(&mut self, clip: Arc<RenderedClip>) {
        self.committed = Some(Arc::new(CompletedOwner {
            input: Arc::clone(&self.request.input),
            clip,
        }));
        self.state = State::Ready;
    }

    fn ready(&self) -> Option<&CompletedOwner> {
        if matches!(self.state, State::Ready) {
            self.committed.as_deref()
        } else {
            None
        }
    }
}

#[derive(Default)]
pub struct RenderCache {
    owners: BTreeMap<OwnerId, Owner>,
    equivalent: equivalence::EquivalentOwners,
    reused_revision: Option<u64>,
    generation: u64,
    next_serial: u64,
    publication_revision: u64,
    discarded: u64,
}

impl RenderCache {

    pub fn reconcile(&mut self, plan: &RenderPlan) -> CacheUpdate {
        self.equivalent = equivalence::EquivalentOwners::new(plan);
        self.reused_revision = None;
        let mut update = CacheUpdate::default();
        let mut previous = std::mem::take(&mut self.owners);
        for (&id, request) in &plan.requests {
            let Some(controls) = plan.output_controls.get(&id) else {

                continue;
            };
            let old = previous.remove(&id);
            let owner = match old {
                Some(mut old)
                    if !matches!(&old.state, State::Running(job) if job.is_cancelled())
                        && old.request.epoch == request.epoch
                        && old.request.coverage == request.coverage
                        && *old.request.input == *request.input =>
                {
                    if old.controls != *controls {
                        if old.audible() && controls.reference_muted {
                            update.withdrawn.insert(id, old.request.coverage);
                        }
                        update.publication_changed |= matches!(old.state, State::Ready);
                        old.controls = controls.clone();
                    }
                    old.request = Arc::clone(request);
                    old
                }
                old => {
                    let reused = old
                        .as_ref()
                        .and_then(|old| committed_matching(old, &request.input));
                    let committed = old.as_ref().and_then(|old| old.committed.clone());
                    if let Some(old) = old {
                        old.cancel();
                        update.withdrawn.insert(id, old.request.coverage);
                        update.publication_changed |= matches!(old.state, State::Ready);
                    }
                    let mut owner = Owner {
                        request: Arc::clone(request),
                        controls: controls.clone(),
                        state: State::Queued,

                        committed,
                        attempts: 0,
                    };
                    if let Some(rendered) = reused {
                        update.publication_changed = true;
                        owner.complete(rendered);
                    }
                    owner
                }
            };
            self.owners.insert(id, owner);
        }
        for (id, old) in previous {
            old.cancel();
            update.withdrawn.insert(id, old.request.coverage);
            update.publication_changed |= matches!(old.state, State::Ready);
        }
        if update.publication_changed {
            self.advance_publication();
        }
        update
    }

    pub fn running_jobs(&self) -> Vec<RenderJob> {
        self.owners
            .values()
            .filter_map(|owner| match &owner.state {
                State::Running(job) => Some(job.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn reset(&mut self) {
        for owner in self.owners.values() {
            owner.cancel();
        }
        self.owners.clear();
        self.equivalent = Default::default();
        self.reused_revision = None;
        self.generation = self
            .generation
            .checked_add(1)
            .expect("render generation exhausted");
        self.advance_publication();
    }

    fn advance_publication(&mut self) {
        self.publication_revision = self
            .publication_revision
            .checked_add(1)
            .expect("render publication revision exhausted");
    }
}

impl Drop for RenderCache {
    fn drop(&mut self) {
        for owner in self.owners.values() {
            owner.cancel();
        }
    }
}

fn committed_matching(owner: &Owner, input: &OwnerInput) -> Option<Arc<RenderedClip>> {
    let committed = owner.committed.as_ref()?;
    (*committed.input == *input).then(|| Arc::clone(&committed.clip))
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthesis::{
        audio::{ChannelLayout, RenderedAudio},
        plan::{
            Coverage, DependencyPolicy, GlobalBlick, LocalBlick, NoteInput, OwnerInput, OwnerOutputControls, OwnerRequest,
            ProjectRevision, RunEpoch, SampleFrame, TempoMapping, TempoPoint, VoiceInput,
        },
        rendered::{PhonemeTrack, PitchTrack, RenderVisuals, RenderedClip, Waveform},
    };
    use std::{collections::BTreeMap, sync::Arc};

    fn input(group: &str, onset: i64, lyrics: &str) -> OwnerInput {
        OwnerInput {
            experiments: Default::default(),
            group_id: group.into(),
            content_offset: GlobalBlick(0),
            visible_begin: GlobalBlick(0),
            visible_end: None,
            section_bounds: None,
            pitch_offset: 0,
            notes: vec![NoteInput {
                id: 1,
                onset: LocalBlick(onset),
                duration: 480,
                pitch: 60,
                lyrics: lyrics.into(),
                phonemes: String::new(),
                musical_type: "singing".into(),
                attributes: Default::default(),
                extensions: Default::default(),
            }],
            automation: BTreeMap::new(),
            pitch_controls: Vec::new(),
            system_pitch_delta: None,
            group_options: Default::default(),
            voice: VoiceInput {
                auto_pronunciation_adjustments: false,
                track_default_is_self: true,
                model_source_identity: Some("test-model".into()),
                database: serde_json::json!({}),
                instance_options: Default::default(),
                track_default_database: serde_json::json!({}),
                track_default_options: Default::default(),
                track_options: Default::default(),
                dictionary: None,
            },
            tempo: TempoMapping {
                origin_seconds: 0.0,
                points: vec![TempoPoint { position: GlobalBlick(0), bpm: 120.0 }],
                extensions: Default::default(),
                event_extensions: Vec::new(),
            },
            sample_rate: 44_100,
            output_options: Default::default(),
            project_options: Default::default(),
        }
    }

    fn coverage() -> Coverage {
        Coverage {
            start: GlobalBlick(0),
            end: GlobalBlick(480),
            sample_start: SampleFrame(0),
            sample_end: SampleFrame(44_100),
            sample_rate: 44_100,
        }
    }

    fn request(owner: OwnerId, input: OwnerInput, epoch: u64) -> Arc<OwnerRequest> {
        Arc::new(OwnerRequest {
            owner,
            source_revision: ProjectRevision(1),
            epoch: RunEpoch(epoch),
            input: Arc::new(input),
            coverage: coverage(),
            dependency_policy: DependencyPolicy::ConservativeWholeOwner,
        })
    }

    fn controls(track: u64) -> OwnerOutputControls {
        OwnerOutputControls {
            track_id: track,
            reference_muted: false,
            mixer: Default::default(),
            rocoflex: false,
        }
    }

    fn clip() -> Arc<RenderedClip> {
        let audio = RenderedAudio::new(48_000, 0.0, ChannelLayout::Mono, vec![0.05; 480]).unwrap();
        let visuals = RenderVisuals {
            pitch: PitchTrack {
                start_seconds: 0.0,
                frame_seconds: 0.005,
                values: Arc::from([]),
                segments: Vec::new(),
                rap_controls: Arc::from([]),
                unison_range: None,
            },
            waveform: Waveform::new(&audio),
            phonemes: PhonemeTrack::from_phones(Arc::from([])),
        };
        Arc::new(RenderedClip {
            audio: Arc::new(audio),
            visuals: Arc::new(visuals),
            state: None,
        })
    }

    fn plan(items: Vec<(OwnerId, Arc<OwnerRequest>, OwnerOutputControls)>) -> RenderPlan {
        let mut result = RenderPlan::default();
        for (id, request, output) in items {
            result.requests.insert(id, request);
            result.output_controls.insert(id, output);
        }
        result
    }

    #[test]
    fn only_changed_note_group_is_queued_and_unchanged_group_reuses_previous_clip() {
        let a = OwnerId(1, None);
        let b = OwnerId(2, None);
        let mut cache = RenderCache::default();
        let first = plan(vec![
            (a, request(a, input("a", 0, "la"), 1), controls(1)),
            (b, request(b, input("b", 0, "li"), 1), controls(2)),
        ]);
        cache.reconcile(&first);
        let job_a = cache.take_next().unwrap();
        let job_b = cache.take_next().unwrap();
        assert_eq!(job_a.request.owner, a);
        assert_eq!(job_b.request.owner, b);
        assert!(matches!(cache.finish(&job_a, Ok(clip())), Completion::Published));
        let old_b_clip = clip();
        assert!(matches!(cache.finish(&job_b, Ok(Arc::clone(&old_b_clip))), Completion::Published));
        assert_eq!(cache.stats().ready, 2);

        // Only group A changed. Group B keeps its exact request and must stay ready.
        let second = plan(vec![
            (a, request(a, input("a", 0, "lu"), 2), controls(1)),
            (b, Arc::clone(&first.requests[&b]), controls(2)),
        ]);
        cache.reconcile(&second);
        let stats = cache.stats();
        assert_eq!(stats.queued, 1, "only the changed group is queued");
        assert_eq!(stats.ready, 1, "the unchanged group keeps its rendered clip");
        let snapshot = cache.snapshot();
        let kept_b = snapshot.iter().find(|owner| owner.owner == b).unwrap();
        assert!(Arc::ptr_eq(&kept_b.audio, &old_b_clip.audio));
        let next = cache.take_next().unwrap();
        assert_eq!(next.request.owner, a);
    }

    #[test]
    fn two_render_requests_are_served_from_one_queue_without_corrupting_each_other() {
        let a = OwnerId(10, None);
        let b = OwnerId(11, None);
        let mut cache = RenderCache::default();
        cache.reconcile(&plan(vec![
            (a, request(a, input("a", 0, "la"), 1), controls(1)),
            (b, request(b, input("b", 480, "li"), 1), controls(2)),
        ]));
        // First request starts; second remains queued behind it.
        let first = cache.take_next().unwrap();
        assert_eq!(first.request.owner, a);
        assert_eq!(cache.stats().running, 1);
        assert_eq!(cache.stats().queued, 1);
        assert!(cache.take_owner(a).is_none(), "a running request cannot be taken twice");
        let first_clip = clip();
        assert!(matches!(cache.finish(&first, Ok(Arc::clone(&first_clip))), Completion::Published));
        assert_eq!(cache.stats().running, 0);
        assert_eq!(cache.stats().queued, 1);

        // Second request is dequeued only after the first slot is free.
        let second = cache.take_next().unwrap();
        assert_eq!(second.request.owner, b);
        let second_clip = clip();
        assert!(matches!(cache.finish(&second, Ok(Arc::clone(&second_clip))), Completion::Published));
        let snapshot = cache.snapshot();
        assert_eq!(snapshot.len(), 2);
        assert!(snapshot.iter().any(|owner| owner.owner == a && Arc::ptr_eq(&owner.audio, &first_clip.audio)));
        assert!(snapshot.iter().any(|owner| owner.owner == b && Arc::ptr_eq(&owner.audio, &second_clip.audio)));
    }
}
