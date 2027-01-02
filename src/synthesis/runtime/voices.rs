use super::{Runtime, VoiceState, worker};
use crate::synthesis::{
    audio::{LiveAudio, RenderedAudio},
    plan::RenderPlan,
    render_cache::{CacheStats, PublishedOwner},
    settings::VoiceSelection,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, mpsc::TryRecvError},
    time::{Duration, Instant},
};

const EVENT_BUDGET: Duration = Duration::from_millis(3);
const EVENT_LIMIT: usize = 96;
const PER_VOICE_LIMIT: usize = 24;

#[derive(Default)]
struct Updates {
    status: bool,
    owners: bool,
    playback: bool,
    morph: bool,
}

pub(super) struct VoiceSlot {
    pub state: VoiceState,
    pub elapsed: Option<Duration>,
    pub worker: Option<worker::Worker>,
    pub ready: bool,
    pub context_required: bool,
    pub error: Option<String>,
    pub progress: Option<String>,
    /// Per-job stage text keyed by owner. Several note groups can render at
    /// the same time, so the displayed line is rebuilt from this map instead
    /// of following whichever stage event arrived last.
    pub(super) progress_owners: BTreeMap<crate::synthesis::plan::OwnerId, String>,
    /// Total work in seconds per active note group, used to pick which group's
    /// current stage is shown in the progress line.
    pub(super) progress_work: BTreeMap<crate::synthesis::plan::OwnerId, f64>,
    pub revision: u64,
    pub plan: RenderPlan,
    pub solo: BTreeSet<u64>,
    pub waiting: bool,
    pub pitch_preview: bool,
    pub stats: CacheStats,
    pub failures: Vec<(crate::synthesis::plan::OwnerId, String)>,
    pub warnings: Vec<String>,
    pub live: Option<BTreeMap<u64, Arc<LiveAudio>>>,
    pub audio: Option<Arc<RenderedAudio>>,
    pub audio_audible: bool,
    pub owners: Vec<PublishedOwner>,
    pub last_worker_diagnostics: Option<serde_json::Value>,
}
impl VoiceSlot {
    pub fn new(worker: Result<worker::Worker, String>) -> Self {
        let (state, worker) = match worker {
            Ok(worker) => (VoiceState::Loading, Some(worker)),
            Err(error) => (VoiceState::Failed(error), None),
        };
        Self {
            state,
            worker,
            elapsed: None,
            ready: false,
            context_required: false,
            error: None,
            progress: None,
            progress_owners: BTreeMap::new(),
            progress_work: BTreeMap::new(),
            revision: 0,
            plan: RenderPlan::default(),
            solo: BTreeSet::new(),
            waiting: false,
            pitch_preview: false,
            stats: CacheStats::default(),
            failures: Vec::new(),
            warnings: Vec::new(),
            live: None,
            audio: None,
            audio_audible: false,
            owners: Vec::new(),
            last_worker_diagnostics: None,
        }
    }
}
pub(super) fn audio_is_audible(audio: &RenderedAudio) -> bool {
    audio
        .samples()
        .iter()
        .any(|sample| sample.is_finite() && sample.abs() > 1e-5)
}

fn progress_line(
    owners: &BTreeMap<crate::synthesis::plan::OwnerId, String>,
    work: &BTreeMap<crate::synthesis::plan::OwnerId, f64>,
) -> String {
    // Show the current stage of the active group with the most work. Ties go
    // to the lower owner id so the line stays stable.
    let Some((main, display)) = owners.iter().max_by(|(a, _), (b, _)| {
        let wa = work.get(a).copied().unwrap_or(0.0);
        let wb = work.get(b).copied().unwrap_or(0.0);
        wa.total_cmp(&wb).then_with(|| b.cmp(a))
    }) else {
        return String::new();
    };
    let rest = owners.len().saturating_sub(1);
    if rest == 0 {
        format!("Note group {} · {display}", main.0)
    } else {
        format!("Note group {} + {rest} more · {display}", main.0)
    }
}

impl Runtime {
    pub fn loaded_voice_keys(&self) -> impl Iterator<Item = &crate::synthesis::settings::VoiceSelection> {
        self.voices.iter().filter(|(_, voice)| matches!(voice.state, super::VoiceState::Loaded(_))).map(|(key, _)| key)
    }

    pub(super) fn poll_voices(&mut self) {
        let mut keys: Vec<_> = self.voices.keys().cloned().collect();
        if let Some(previous) = &self.last_voice_polled {
            let start = keys.partition_point(|key| key <= previous);
            keys.rotate_left(start);
        }
        let deadline = Instant::now() + EVENT_BUDGET;
        let mut events = 0;
        let mut updates = Updates::default();
        let mut more = false;
        'voices: for key in keys {
            self.last_voice_polled = Some(key.clone());
            for index in 0..PER_VOICE_LIMIT {
                let event = self
                    .voices
                    .get(&key)
                    .and_then(|v| v.worker.as_ref())
                    .map(|w| w.rx.try_recv());
                match event {
                    Some(Ok(event)) => {
                        self.receive_voice(&key, event, &mut updates);
                        events += 1;
                        if events >= EVENT_LIMIT || Instant::now() >= deadline {
                            more = true;
                            break 'voices;
                        }
                        more |= index + 1 == PER_VOICE_LIMIT;
                    }
                    Some(Err(TryRecvError::Disconnected)) => {
                        let v = self.voices.get_mut(&key).unwrap();
                        v.last_worker_diagnostics = v.worker.as_ref().map(|worker| worker.diagnostics.snapshot());
                        v.worker = None;
                        v.waiting = false;
                        if matches!(v.state, VoiceState::Loading) {
                            v.state = VoiceState::Failed("The voice loading thread stopped unexpectedly.".into());
                        } else if v.error.is_none() && !matches!(v.state, VoiceState::Failed(_)) {
                            v.error = Some("The synthesis thread stopped unexpectedly.".into());
                        }
                        v.stats.queued = 0;
                        v.stats.running = 0;
                        v.progress = None;
                        v.progress_owners.clear();
                        v.progress_work.clear();
                        v.ready = false;
                        v.live = None;
                        v.audio = None;
                        v.owners.clear();
                        updates.status = true;
                        updates.owners = true;
                        updates.playback = true;
                        updates.morph = true;
                        break;
                    }
                    _ => break,
                }
            }
        }
        if updates.status { self.aggregate_voice_status(); }
        if updates.owners { self.aggregate_voice_owners(); }
        if updates.morph || updates.owners { self.morphs.dirty = true; }
        if updates.playback { self.refresh_playback(); }
        if more { self.render_wake.request(); }
    }
    fn receive_voice(&mut self, key: &VoiceSelection, event: worker::Event, updates: &mut Updates) {
        let Some(v) = self.voices.get_mut(key) else {
            return;
        };
        match event {
            worker::Event::Voice { state, elapsed } => {
                if matches!(state, super::VoiceState::Loaded(_)) {
                    v.ready = false;
                }
                v.state = state;
                v.elapsed = Some(elapsed);
                self.last_revision = None;
                updates.status = true;
                updates.morph = true;
                updates.playback = true;
            }
            worker::Event::Ready => {
                v.ready = true;
                v.context_required = false;
                updates.status = true;
                // The plan may have been prepared while the voice was still
                // loading. Force the next frame to dispatch it so background
                // rendering starts without waiting for playback or an edit.
                self.last_revision = None;
                self.render_wake.request();
            }
            worker::Event::Error { revision, error }
                if revision.is_none_or(|r| r == v.revision) =>
            {
                v.error = Some(error);
                updates.playback = true;
                updates.status = true;
                updates.morph = true;
            }
            worker::Event::Warning { revision, warning }
                if revision.is_none_or(|r| r == v.revision) =>
            {
                if !v.warnings.iter().any(|old| old == &warning) {
                    v.warnings.push(warning);
                }
                updates.status = true;
            }
            worker::Event::Progress {
                revision,
                owner,
                stage,
            } if revision == v.revision => {
                v.progress_owners.insert(owner, stage);
                v.progress = Some(progress_line(&v.progress_owners, &v.progress_work));
                updates.status = true;
            }
            worker::Event::Publication {
                revision,
                audio,
                owners,
                visuals,
            } if revision == v.revision => {
                v.audio_audible = audio.as_deref().is_some_and(audio_is_audible);
                v.audio = audio;
                v.owners = owners;
                updates.owners = true;
                self.complete_visuals(visuals);
            }
            worker::Event::MorphInput { revision, owners, pcm, start, complete } if revision == v.revision => {
                for id in owners {
                    if let Some(request) = v.plan.requests.get(&id) {
                        if v.plan.output_controls.get(&id).is_some_and(|out|out.rocoflex) {
                            self.morphs.source(id, request.epoch, request.coverage, pcm.as_ref(), start);
                        }
                        self.effects.source(id,request.epoch,pcm.as_ref(),start,complete);
                    }
                }
            }
            worker::Event::VisualPatches { revision, patches } if revision == v.revision => {
                self.patch_visuals(patches)
            }
            worker::Event::Phonemes {revision,owner,snapshot} if revision==v.revision => {
                self.prepared_phonemes(owner,snapshot);
            }
            worker::Event::Source { revision, source } if revision == v.revision => {
                let unchanged = match (&v.live, &source) {
                    (Some(a), Some(b)) => a.len() == b.len() && a.iter().all(|(id, source)| {
                        b.get(id).is_some_and(|other| Arc::ptr_eq(source, other))
                    }),
                    (None, None) => true,
                    _ => false,
                };
                v.live = source;
                updates.playback |= !unchanged;
            }
            worker::Event::Status {
                revision,
                stats,
                failures,
                active,
            } if revision == v.revision => {
                v.stats = stats;
                v.waiting = false;
                updates.morph |= v.failures != failures;
                updates.playback |= v.failures != failures;
                v.failures = failures;
                v.progress_owners.clear();
                v.progress_work.clear();
                for (owner, stage, seconds) in active {
                    v.progress_owners.insert(owner, stage);
                    v.progress_work.insert(owner, seconds);
                }
                v.progress = if v.progress_owners.is_empty() {
                    None
                } else {
                    Some(progress_line(&v.progress_owners, &v.progress_work))
                };
                updates.status = true;
            }
            _ => {}
        }
    }
    pub(super) fn aggregate_voices(&mut self) {
        self.aggregate_voice_status();
        self.aggregate_voice_owners();
        self.morphs.dirty = true;
    }

    fn aggregate_voice_owners(&mut self) {
        self.export_owners.clear();
        for voice in self.voices.values() { self.export_owners.extend_from_slice(&voice.owners); }
    }

    fn aggregate_voice_status(&mut self) {
        self.stats = CacheStats::default();
        self.failures = self
            .binding_errors
            .iter()
            .map(|(&id, e)| (id, e.clone()))
            .collect();
        self.warnings.clear();
        self.error = self
            .project_error
            .clone()
            .or_else(|| self.binding_errors.values().next().cloned());
        self.progress = None;
        for (key, voice) in &self.voices {
            self.stats.queued += voice.stats.queued;
            self.stats.running += voice.stats.running;
            self.stats.ready += voice.stats.ready;
            self.stats.failed += voice.stats.failed;
            self.stats.current_render_bytes += voice.stats.current_render_bytes;
            self.stats.discarded_completions += voice.stats.discarded_completions;
            self.failures.extend(voice.failures.clone());
            self.warnings.extend(voice.warnings.clone());
            let name = self
                .library
                .entry(key)
                .map_or(key.database_id.as_str(), |e| e.display_name.as_str());
            let error = match &voice.state {
                VoiceState::Failed(e) => Some(e.as_str()),
                _ => voice.error.as_deref(),
            };
            if let Some(error) = error {
                self.error.get_or_insert_with(|| format!("{name}：{error}"));
                if !voice.ready {
                    for owner in voice.plan.requests.keys() {
                        self.failures.push((*owner, format!("{name}：{error}")));
                        self.stats.failed += 1;
                    }
                }
            }
            if self.progress.is_none()
                && let Some(progress) = &voice.progress
            {
                self.progress = Some(format!("{name} · {progress}"));
            }
        }
        self.stats.failed += self.binding_errors.len();
    }
    /// Stops all active note group renders and withdraws unpublished partial audio.
    pub fn cancel_render(&mut self) {
        for voice in self.voices.values_mut() {
            if let Some(worker) = &voice.worker {
                worker.cancel_render();
            }
            voice.live = None;
            voice.audio = None;
            voice.owners.clear();
            voice.progress = None;
            voice.progress_owners.clear();
            voice.progress_work.clear();
            voice.waiting = false;
            voice.stats.queued = 0;
            voice.stats.running = 0;
        }
        self.stats = CacheStats::default();
        self.progress = None;
        self.aggregate_voices();
        self.playback.clear();
        self.refresh_playback();
    }

    pub(super) fn clear_voices(&mut self) {

        if !self
            .context_import
            .dialog
            .as_ref()
            .is_some_and(|dialog| dialog.phase == super::ContextImportPhase::Importing)
        {
            self.context_import = super::ContextImport::default();
        }
        self.voices.clear();
        self.last_voice_polled = None;
        self.export_owners.clear();
        self.stats = CacheStats::default();
        self.error = None;
        self.failures.clear();
        self.warnings.clear();
        self.progress = None;
        self.last_revision = None;
        self.demand_block = None;
        self.request_serial = self.request_serial.wrapping_add(1);
        self.playback.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::progress_line;
    use crate::synthesis::plan::OwnerId;
    use std::collections::BTreeMap;

    #[test]
    fn progress_line_uses_stage_of_largest_active_group() {
        let mut owners = BTreeMap::new();
        owners.insert(OwnerId(1, None), "Pitch".to_owned());
        owners.insert(OwnerId(2, None), "Phoneme Duration".to_owned());
        let mut work = BTreeMap::new();
        work.insert(OwnerId(1, None), 10.0);
        work.insert(OwnerId(2, None), 40.0);
        assert_eq!(
            progress_line(&owners, &work),
            "Note group 2 + 1 more · Phoneme Duration"
        );
    }

    #[test]
    fn progress_line_is_empty_without_active_groups() {
        assert_eq!(progress_line(&BTreeMap::new(), &BTreeMap::new()), "");
    }
}
