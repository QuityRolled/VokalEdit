use super::{Command, visuals::SessionVisuals};
use crate::synthesis::{
    engine::progressive::{Cursor, PreparedRender},
    plan::{OwnerId, RenderPlan},
    render_cache::{CacheStats, RenderCache, RenderJob},
    runtime::mixer::LiveMixer,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, mpsc::Receiver},
    time::Instant,
};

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
            visuals,
            diagnostics: Default::default(),
        })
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
    pub tick: u64,
    pub seek_generation: u64,
    pub reset_generation: u64,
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
            tick: 0,
            seek_generation: 0,
            reset_generation: 0,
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
}

pub(super) fn equivalent_owners(cache: &RenderCache, owner: OwnerId) -> Vec<OwnerId> {
    cache.equivalent_owners(owner).to_vec()
}
