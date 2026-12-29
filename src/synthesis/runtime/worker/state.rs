use super::{Command, visuals::SessionVisuals};
use crate::synthesis::{
    engine::progressive::{Cursor, PreparedRender, WaitState},
    plan::{OwnerId, RenderPlan},
    render_cache::{CacheStats, RenderCache, RenderJob},
    runtime::mixer::LiveMixer,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, mpsc::Receiver},
    time::{Duration, Instant},
};

pub(super) const MAX_RENDER_ATTEMPTS: u32 = 2;

pub(super) struct Session<'network, 'tree> {
    pub job: RenderJob,
    pub prepared: PreparedRender,
    /// Background cursor: renders the note group from where it stopped to the
    /// end. Playback never restarts or discards it.
    pub cursor: Option<Cursor<'network, 'tree>>,
    /// Playback cursor: renders only the audio near the playhead beside the
    /// background cursor. It is dropped on seek/pause and recreated on demand.
    pub demand: Option<Cursor<'network, 'tree>>,
    pub seek_generation: u64,
    pub f0_cleanup_reported: bool,
    pub visuals: SessionVisuals,
    pub diagnostics: super::diagnostics::SessionDiagnostics,
}

impl<'network, 'tree> Session<'network, 'tree> {
    pub fn new(
        job: RenderJob,
        prepared: PreparedRender,
        seek_generation: u64,
    ) -> crate::synthesis::voice::Result<Self> {
        let visuals = SessionVisuals::new(&prepared, Arc::clone(&job.request.input))?;
        Ok(Self {
            job,
            prepared,
            cursor: None,
            demand: None,
            seek_generation,
            f0_cleanup_reported: false,
            visuals,
            diagnostics: Default::default(),
        })
    }

    /// Combined vocoder wait state of the background and playback cursors.
    /// Queued work is excluded from the stall timer; active batches are timed
    /// from the moment the shared vocoder worker began the batch.
    pub fn vocoder_wait(&self) -> WaitState {
        let mut state = WaitState::Idle;
        if let Some(cursor) = &self.cursor {
            state = state.merge(cursor.wait_state());
        }
        if let Some(cursor) = &self.demand {
            state = state.merge(cursor.wait_state());
        }
        state
    }
}

pub(super) struct WorkState<'network, 'tree> {
    pub cache: RenderCache,
    pub plan: RenderPlan,
    pub revision: u64,
    pub sessions: BTreeMap<OwnerId, Session<'network, 'tree>>,
    pub preparing: Vec<OwnerId>,
    pub preparation_limit: usize,
    pub live: Option<LiveMixer>,
    pub demand_seconds: f64,
    pub playing: bool,
    pub pitch_preview: bool,
    /// Round-robin order for background rendering: each advanced owner gets
    /// the next tick so independent note groups share the workers.
    pub last_advanced: BTreeMap<OwnerId, u64>,
    /// Last visible progress time and stage for each running note group.
    pub progress_at: BTreeMap<OwnerId, (Instant, String)>,
    /// Stall watchdog configuration and shared-vocoder activity for the
    /// pipeline diagnostics log (thread, module, waiting stage, timer basis).
    pub stall_timeout_base: Duration,
    pub stall_timeout_source: &'static str,
    pub stall_timeout_effective: Duration,
    pub vocoder_watchdog: Value,
    pub tick: u64,
    pub seek_generation: u64,
    pub reset_generation: u64,
    pub silent_groups: BTreeSet<OwnerId>,
    pub(super) solo_tracks: BTreeSet<u64>,
    pub(super) published_revision: u64,
    pub(super) rebuild_source: bool,
    pub(super) force_publication: bool,
    pub(super) last_stats: Option<CacheStats>,
    pub(super) last_status_revision: Option<u64>,
}

impl<'network, 'tree> WorkState<'network, 'tree> {
    pub fn new() -> Self {
        Self {
            cache: RenderCache::default(),
            plan: RenderPlan::default(),
            revision: 0,
            sessions: BTreeMap::new(),
            preparing: Vec::new(),
            preparation_limit: 0,
            live: None,
            demand_seconds: 0.0,
            playing: false,
            pitch_preview: false,
            last_advanced: BTreeMap::new(),
            progress_at: BTreeMap::new(),
            stall_timeout_base: Duration::from_secs(600),
            stall_timeout_source: "default",
            stall_timeout_effective: Duration::from_secs(600),
            vocoder_watchdog: Value::Null,
            tick: 0,
            seek_generation: 0,
            reset_generation: 0,
            silent_groups: BTreeSet::new(),
            solo_tracks: BTreeSet::new(),
            published_revision: 0,
            rebuild_source: false,
            force_publication: false,
            last_stats: None,
            last_status_revision: None,
        }
    }

    pub fn apply(&mut self, command: Command) {
        match command {
            Command::Plan {
                plan,
                revision,
                solo_tracks,
                pitch_preview,
            } => {
                self.revision = revision;
                self.pitch_preview = pitch_preview;
                self.solo_tracks = solo_tracks;
                self.cache.reconcile(&plan);
                self.sessions
                    .retain(|_, session| !session.job.is_cancelled());
                self.plan = plan;
                self.rebuild_source = true;
                self.force_publication = true;
            }
            Command::Demand {
                seconds,
                playing,
                seek,
            } => {
                if seconds.is_finite() {
                    self.demand_seconds = seconds.max(0.0);
                }
                self.playing = playing;
                if seek {
                    self.seek_generation = self.seek_generation.wrapping_add(1);
                }
            }
            Command::Reset => {
                self.pitch_preview = false;
                self.reset_generation = self.reset_generation.wrapping_add(1);
                self.cache.reset();
                self.sessions.clear();
                self.last_advanced.clear();
                self.progress_at.clear();
                self.silent_groups.clear();
                self.plan = RenderPlan::default();
                self.solo_tracks.clear();
                self.rebuild_source = true;
                self.force_publication = true;
            }
            Command::Retry => {
                self.rebuild_source = true;
                self.force_publication = true;
                self.last_status_revision = None;
                for owner in self.plan.requests.keys() {
                    self.cache.retry_failed(*owner);
                }
            }
        }
    }

    pub fn drain(&mut self, commands: &Receiver<Command>) {
        while let Ok(command) = commands.try_recv() {
            self.apply(command);
        }
    }

    pub fn touch_progress(&mut self, owner: OwnerId, stage: &str) {
        self.progress_at.insert(owner, (Instant::now(), stage.to_owned()));
    }

    pub fn clear_progress(&mut self, owner: OwnerId) {
        self.progress_at.remove(&owner);
    }

    /// Snapshot written to the pipeline diagnostics log. It records where the
    /// stall timer runs, which module/thread owns it, what each running group
    /// is waiting for, and whether the timer is paused for queue waiters.
    pub fn stall_snapshot(&self) -> Value {
        let preparing: BTreeSet<_> = self.preparing.iter().copied().collect();
        let now = Instant::now();
        let groups: Vec<_> = self
            .cache
            .running_jobs()
            .into_iter()
            .map(|job| {
                let owner = job.request.owner;
                let (activity, waiting_for, active_seconds) = if preparing.contains(&owner) {
                    (
                        "preparing",
                        "acoustic preparation on the shared compute pool",
                        None,
                    )
                } else if let Some(session) = self.sessions.get(&owner) {
                    match session.vocoder_wait() {
                        WaitState::Processing { started } => (
                            "vocoder_batch",
                            "shared vocoder worker batch",
                            Some(started.elapsed().as_secs_f64()),
                        ),
                        WaitState::Queued => (
                            "queued_for_vocoder",
                            "fair vocoder queue (stall timer paused)",
                            None,
                        ),
                        WaitState::Idle => (
                            "idle_between_slices",
                            "next round-robin render slice (stall timer paused)",
                            None,
                        ),
                    }
                } else {
                    (
                        "starting",
                        "session start or cursor creation (stall timer paused)",
                        None,
                    )
                };
                let (last_progress_seconds, last_stage) = self
                    .progress_at
                    .get(&owner)
                    .map_or((None, None), |(at, stage)| {
                        (
                            Some(now.saturating_duration_since(*at).as_secs_f64()),
                            Some(stage.clone()),
                        )
                    });
                json!({
                    "owner": owner,
                    "activity": activity,
                    "waiting_for": waiting_for,
                    "active_seconds": active_seconds,
                    "last_stage": last_stage,
                    "seconds_since_last_checkpoint": last_progress_seconds,
                })
            })
            .collect();
        json!({
            "thread": "synthesis-worker",
            "module": "synthesis/runtime/worker/runner.rs",
            "timer_basis": "wall clock since the active work last made real progress",
            "progress_sources": [
                "preparation stage checkpoints via Event::Progress",
                "timbre/vocoder pipeline checkpoints in engine/progressive/cursor.rs",
                "shared vocoder batch start/finish and published PCM chunks in engine/progressive/pipeline.rs"
            ],
            "queued_groups_excluded": true,
            "timeout_base_seconds": self.stall_timeout_base.as_secs_f64(),
            "timeout_source": self.stall_timeout_source,
            "timeout_effective_seconds": self.stall_timeout_effective.as_secs_f64(),
            "timeout_scaling": "base x1..x3 by active running groups (1x per 12 groups)",
            "max_attempts": MAX_RENDER_ATTEMPTS,
            "vocoder": self.vocoder_watchdog,
            "groups": groups,
        })
    }
}

pub(super) fn equivalent_owners(cache: &RenderCache, owner: OwnerId) -> Vec<OwnerId> {
    cache.equivalent_owners(owner).to_vec()
}
