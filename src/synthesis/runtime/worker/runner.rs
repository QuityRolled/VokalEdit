use super::{
    Command, Event, preparation,
    state::{MAX_RENDER_ATTEMPTS, Session, WorkState},
    visuals::{self, DiskLookup},
};
use crate::synthesis::{
    engine::{self, RenderStage, progressive},
    execution,
    plan::OwnerId,
    render_cache::{Completion, RenderJob, RetryOutcome},
    rendered::RenderedClip,
    runtime::{VoiceState, control::Control, events::Events},
    score::{self, LyricFrontend},
    voice::{self, PreparedVoice, VoiceError, VoiceInventory},
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

const DEFAULT_STALL_TIMEOUT_SECS: u64 = 600;
const STALL_TIMEOUT_ENV: &str = "VOKALEDIT_RENDER_STALL_TIMEOUT_SECS";

fn parse_stall_timeout(value: &str) -> Option<Duration> {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|seconds| *seconds > 0)
        .map(Duration::from_secs)
}

fn stall_timeout_for(env_value: Option<&str>) -> (Duration, &'static str) {
    match env_value {
        Some(value) => match parse_stall_timeout(value) {
            Some(duration) => (duration, "env VOKALEDIT_RENDER_STALL_TIMEOUT_SECS"),
            None => (
                Duration::from_secs(DEFAULT_STALL_TIMEOUT_SECS),
                "default (invalid VOKALEDIT_RENDER_STALL_TIMEOUT_SECS ignored)",
            ),
        },
        None => (Duration::from_secs(DEFAULT_STALL_TIMEOUT_SECS), "default"),
    }
}

fn stall_timeout_config() -> (Duration, &'static str) {
    match std::env::var(STALL_TIMEOUT_ENV) {
        Ok(value) => stall_timeout_for(Some(&value)),
        Err(_) => stall_timeout_for(None),
    }
}

/// Long projects get some headroom while groups are active (up to 3x), but
/// the timer runs only for the group that actually owns the vocoder batch or
/// preparation slot, so queued groups do not consume this budget.
fn scale_stall_timeout(base: Duration, active_groups: usize) -> Duration {
    let factor = 1 + (active_groups.saturating_sub(1) / 12).min(2) as u32;
    base.saturating_mul(factor)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GroupActivity {
    Processing { started: Instant },
    Preparing,
    QueuedForVocoder,
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StallVerdict {
    NotWorking,
    Healthy,
    Expired,
}

fn stall_verdict(
    now: Instant,
    last_progress: Instant,
    timeout: Duration,
    activity: GroupActivity,
) -> StallVerdict {
    let since = match activity {
        GroupActivity::Processing { started } => started,
        GroupActivity::Preparing => last_progress,
        GroupActivity::QueuedForVocoder | GroupActivity::Idle => return StallVerdict::NotWorking,
    };
    if now.saturating_duration_since(since) >= timeout {
        StallVerdict::Expired
    } else {
        StallVerdict::Healthy
    }
}

/// Keep 2-4 note groups preparing in parallel on the shared compute pool,
/// scaled by the pool size, while leaving workers for live audio.
fn preparation_concurrency(threads: usize) -> usize {
    threads.clamp(1, 4)
}

#[expect(clippy::too_many_arguments, reason = "Worker boundary forwards separate model resources, event channels and cancellation state")]
pub(super) fn run(
    path: PathBuf,
    dictionaries: Option<PathBuf>,
    phone_conversion: Option<PathBuf>,
    duration_key_override: Option<u64>,
    duration_model: Option<crate::synthesis::settings::DurationModel>,
    r2_vocoder_required: bool,
    r2_vocoder_source: Option<crate::synthesis::voice::VocoderSource>,
    commands: Receiver<Command>,
    events: Events,
    alive: Arc<AtomicBool>,
    control: Arc<Control>,
) {
    events.diagnostics.phase("Loading voice models");
    if !alive.load(Ordering::Acquire) {
        return;
    }
    let model_path = path.clone();
    let loading_checkpoint = || {
        if alive.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(VoiceError::new("Voice loading cancelled"))
        }
    };
    let started = Instant::now();
    let _inventory_profile=crate::synthesis::render_profile::stage("model.load.inventory");
    let inventory=match VoiceInventory::load_with_vocoder(&path, r2_vocoder_required, r2_vocoder_source.as_ref(), duration_model) {
        Ok(inventory)=>inventory,
        Err(error)=>{
            let message = format!(
                "{} (voice model: {})",
                error,
                model_path.display()
            );
            let _=events.send(Event::Voice {state:VoiceState::Failed(message),elapsed:started.elapsed()});
            return;
        },
    };
    if inventory.standard.is_some(){
        super::standard::run(inventory,commands,events,alive,control,started);
        return;
    }
    let Some(dictionaries) = dictionaries else {
        let _ = events.send(Event::Voice {
            state: VoiceState::Failed(crate::i18n::t("PHONEME_DATA_REQUIRED").into()),
            elapsed: started.elapsed(),
        });
        return;
    };
    let loaded = Ok::<_,VoiceError>(inventory).and_then(|inventory| {
        loading_checkpoint()?;
        let _prepare_profile=crate::synthesis::render_profile::stage("model.load.voice_prepare");
        events.diagnostics.phase("Preparing voice model");
        let prepared = inventory.prepare()?;
        if let Some(error) = &prepared.summary().stage_preparation_error {
            return Err(VoiceError::new(format!("Stage preparation failed: {error}")));
        }
        prepared.require_vocoder_override(r2_vocoder_required)?;
        loading_checkpoint()?;
        let (name, version) = inventory
            .configuration
            .as_ref()
            .map(|config| (config.name.clone(), config.version.clone()))
            .ok_or_else(|| VoiceError::new("The voice lacks synthesis configuration."))?;
        Ok((inventory, prepared, name, version))
    });
    if !alive.load(Ordering::Acquire) {
        return;
    }
    let (mut inventory, voice, name, version) = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            let _ = events.send(Event::Voice {
                state: VoiceState::Failed(format!(
                    "{} (voice model: {})",
                    error,
                    model_path.display()
                )),
                elapsed: started.elapsed(),
            });
            return;
        }
    };
    let voice = Arc::new(voice);
    let database_id = inventory.database_id.clone();
    let frontend = inventory
        .configuration
        .as_ref()
        .ok_or_else(|| VoiceError::new("The voice lacks language configuration"))
        .and_then(|config| {
            let mut frontend = LyricFrontend::for_voice_with_conversion(
                &dictionaries, config, phone_conversion.as_deref())?;
            frontend.set_dictionary_voice(&database_id, &version);
            Ok(frontend)
        });
    if let Ok(frontend)=&frontend && let Some(identity)=frontend.conversion_identity() {
        inventory.source_identity.push_str(":phone-conversion:");
        inventory.source_identity.push_str(identity);
    }
    inventory.cache_identity = inventory.configuration.as_ref().and_then(|config| {
        let conversion = frontend.as_ref().ok().and_then(|frontend| frontend.conversion_identity());
        crate::synthesis::voice::cache_identity::prepared(&voice, config, &dictionaries, conversion).ok()
    });
    let cache_identity = inventory.cache_identity.clone();
    if events
        .send(Event::Voice {
            state: VoiceState::Loaded(Box::new(inventory)),
            elapsed: started.elapsed(),
        })
        .is_err()
        || !alive.load(Ordering::Acquire)
    {
        return;
    }
    let context = frontend.and_then(|lexicon| {
        loading_checkpoint()?;
        let identity = if voice.family.requires_identity() {
            Some(match duration_key_override {
                Some(identity) => identity,
                None => voice::session_identity::saved_identity(&name, voice.family.model_version())?,
            })
        } else {
            None
        };
        loading_checkpoint()?;
        events.diagnostics.phase("Preparing acoustic networks");
        let network = {
            let _profile=crate::synthesis::render_profile::stage("model.load.acoustic_network");
            progressive::Network::prepare(&voice)?
        };
        events.diagnostics.phase("Preparing vocoder programs");
        let vocoder = {
            let _profile=crate::synthesis::render_profile::stage("model.load.vocoder_program");
            voice
                .shared_model("vocoder")
                .and_then(progressive::VocoderTemplate::prepare)?
        };
        Ok((lexicon, identity, network, Arc::new(vocoder)))
    });
    if !alive.load(Ordering::Acquire) {
        return;
    }
    let (lexicon, identity, network, vocoder) = match context {
        Ok(context) => context,
        Err(error) => {
            let error = format!(
                "Failed to prepare synthesis for voice {} version {} (model {}): {error}",
                name,
                version,
                model_path.display()
            );
            let _ = events.send(Event::Voice {
                state: VoiceState::Failed(error),
                elapsed: started.elapsed(),
            });
            return;
        }
    };
    let voice_tag = cache_identity.map(|source_identity| format!(
        "{}:{}:{}:{}:{:?}:{}:{}",
        name,
        version,
        database_id,
        source_identity,
        identity,
        r2_vocoder_required,
        r2_vocoder_source.as_ref().map_or_else(String::new, |s| format!("{s:?}"))
    ));
    let _ = events.send(Event::Ready);
    events.diagnostics.phase("Idle");
    let lexicon = Arc::new(lexicon);
    let preparation_context = preparation::Context {
        voice: Arc::clone(&voice), lexicon: Arc::clone(&lexicon), identity,
        control: Arc::clone(&control), events: events.clone(),
    };
    let mut pending = preparation::Queue::new();
    let mut state = WorkState::new();
    let (timeout_base, timeout_source) = stall_timeout_config();
    state.stall_timeout_base = timeout_base;
    state.stall_timeout_source = timeout_source;
    state.stall_timeout_effective = timeout_base;
    eprintln!(
        "[VokalEdit][stall] watchdog thread=synthesis-worker module=synthesis/runtime/worker/runner.rs progress_sources=preparation stages, pipeline checkpoints, shared vocoder batch start/finish and published PCM chunks module=synthesis/engine/progressive/pipeline.rs vocoder_thread=rynthvx-vocoder module=synthesis/engine/progressive/pipeline/service.rs timeout_base={}s source={} scaling=1x..3x_by_running_groups queued_groups=paused max_attempts={}",
        timeout_base.as_secs(),
        timeout_source,
        MAX_RENDER_ATTEMPTS
    );
    let voice_context = format!(
        "voice {name} version {version} (model {})",
        model_path.display()
    );
    let mut deferred = std::collections::BTreeSet::new();
    while alive.load(Ordering::Acquire) {
        state.drain(&commands);
        for (job, result) in pending.poll() {
            accept_preparation(
                &mut state,
                &events,
                job,
                result,
                &name,
                &version,
                &model_path,
            );
        }
        state.cache.reuse_queued();
        state.publish(&events);
        let active_groups = state.cache.running_jobs().len();
        state.stall_timeout_effective = scale_stall_timeout(timeout_base, active_groups);
        state.vocoder_watchdog = vocoder.watchdog_snapshot();
        expire_stalled(
            &mut state,
            &mut pending,
            &vocoder,
            &events,
            &name,
            &version,
            &model_path,
        );
        let limit = match pending.limit() {
            Ok(threads) => preparation_concurrency(threads),
            Err(error) => {
                let _ = events.send(Event::Error { revision: Some(state.revision), error: error.to_string() });
                break;
            }
        };
        state.preparing = pending.owners();
        state.preparation_limit = limit;
        // Fill free preparation slots from the queued groups in playback
        // priority order. Preparation that already started stays running; a
        // priority change only picks which queued group starts next.
        if !state.pitch_preview && pending.len() < limit {
            let mut attempted = std::collections::BTreeSet::new();
            while pending.len() < limit {
                let Some(owner) = state.next_preparation_owner(&attempted) else {
                    break;
                };
                attempted.insert(owner);
                if state.sessions.contains_key(&owner) || state.preparing.contains(&owner) {
                    continue;
                }
                start_preparation(
                    &mut state,
                    &mut pending,
                    &preparation_context,
                    &events,
                    &name,
                    &version,
                    &database_id,
                    &model_path,
                    voice_tag.as_deref(),
                    owner,
                );
                state.preparing = pending.owners();
            }
        }
        let multiple = state.sessions.len() > 1;
        if !multiple {
            deferred.clear();
        }
        let selected = if multiple {
            state.next_work_detail_excluding(&deferred).map(|(owner, target, playback)| (owner, target, playback, true))
                .or_else(|| state.next_work_detail().map(|(owner, target, playback)| (owner, target, playback, false)))
        } else {
            state.next_work_detail().map(|(owner, target, playback)| (owner, target, playback, false))
        };
        let Some((owner, target, playback, nonblocking)) = selected else {
            let wait = if pending.is_empty() { 100 } else { 5 };
            match commands.recv_timeout(Duration::from_millis(wait)) {
                Ok(command) => state.apply(command),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            continue;
        };
        if !state.sessions.contains_key(&owner) {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        let empty = advance(
            &mut state,
            &network,
            &vocoder,
            &voice,
            voice_tag.as_deref(),
            &voice_context,
            &commands,
            &events,
            &control,
            owner,
            target,
            playback,
            multiple && nonblocking,
        );
        if multiple {
            record_poll(&mut deferred, owner, empty && state.sessions.contains_key(&owner));
        }
        state.last_advanced.insert(owner, state.tick);
        state.tick = state.tick.wrapping_add(1);
        // Power Save adds a short pause between background render slices;
        // playback-critical work keeps full speed.
        if !state.playing
            && crate::synthesis::tuning::power_mode()
                == crate::synthesis::tuning::PowerMode::PowerSave
        {
            std::thread::sleep(Duration::from_millis(1));
        }
        state.publish(&events);
    }
}

#[allow(clippy::too_many_arguments)]
fn start_preparation(
    state: &mut WorkState<'_, '_>,
    pending: &mut preparation::Queue,
    context: &preparation::Context,
    events: &Events,
    name: &str,
    version: &str,
    database_id: &str,
    model_path: &std::path::Path,
    voice_tag: Option<&str>,
    owner: OwnerId,
) {
    let Some(job) = state.cache.take_owner(owner) else {
        return;
    };
    state.touch_progress(owner, "preparing score");
    events.diagnostics.begin(owner, &job.request.input);
    let disk_lookup = {
        let _active = context.control.register(&job, state.reset_generation);
        visuals::try_load_disk_cache(state, events, &job, voice_tag)
    };
    if matches!(disk_lookup, DiskLookup::FullHit) {
        events.diagnostics.finished(owner, None);
        state.publish(events);
        return;
    }
    let result = score::validate_voice(&job.request.input, name, version, database_id)
        .and_then(|()| pending.start(
            job.clone(),
            context,
            state.reset_generation,
            state.revision,
            super::state::equivalent_owners(&state.cache, owner),
        ));
    if let Err(error) = result {
        finish_error(
            state,
            events,
            &job,
            format!(
                "{error} (voice {name} version {version}, model {})",
                model_path.display()
            ),
        );
    }
}

// Only skip blocked owners for a single no-progress round. As soon as any
// peer advances, recheck current playhead priorities: a previously busy
// vocoder may have completed while that peer was running.
fn record_poll(
    deferred: &mut std::collections::BTreeSet<crate::synthesis::plan::OwnerId>,
    owner: crate::synthesis::plan::OwnerId,
    waiting: bool,
) {
    if waiting {
        deferred.insert(owner);
    } else {
        deferred.clear();
    }
}

#[cfg(test)]
mod polling_tests {
    use super::record_poll;
    use crate::synthesis::plan::OwnerId;
    use std::collections::BTreeSet;

    #[test]
    fn waiting_owners_are_reconsidered_after_any_peer_makes_progress() {
        let a = OwnerId(1, None);
        let b = OwnerId(2, None);
        let mut waiting = BTreeSet::new();
        record_poll(&mut waiting, a, true);
        assert_eq!(waiting, BTreeSet::from([a]));
        record_poll(&mut waiting, b, true);
        assert_eq!(waiting, BTreeSet::from([a, b]));
        record_poll(&mut waiting, b, false);
        assert!(waiting.is_empty());
    }
}

fn accept_preparation(
    state: &mut WorkState<'_, '_>,
    events: &Events,
    job: RenderJob,
    result: voice::Result<progressive::PreparedRender>,
    name: &str,
    version: &str,
    model_path: &std::path::Path,
) {
    let owner = job.request.owner;
    if job.is_cancelled() {
        // A timed-out preparation can report after the owner was requeued as a
        // newer attempt. Only clear state when this job is still the current
        // running one; otherwise the late result is stale and ignored.
        if state.cache.is_running(&job) {
            state.clear_progress(owner);
            events.diagnostics.cancelled(owner);
        }
        return;
    }
    let result = result.and_then(|prepared| Session::new(job.clone(), prepared, state.seek_generation));
    match result {
        Ok(mut session) => {
            events.diagnostics.observe(&mut session, state.demand_seconds, true);
            state.sessions.insert(owner, session);
            state.touch_progress(owner, "rendering audio");
            if let Err(error) = state.publish_prepared(owner, events) {
                state.sessions.remove(&owner);
                state.clear_progress(owner);
                finish_error(
                    state,
                    events,
                    &job,
                    format!(
                        "{error} (voice {name} version {version}, model {})",
                        model_path.display()
                    ),
                );
            }
        }
        Err(error) => {
            state.clear_progress(owner);
            finish_error(
                state,
                events,
                &job,
                format!(
                    "{error} (voice {name} version {version}, model {})",
                    model_path.display()
                ),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn expire_stalled(
    state: &mut WorkState<'_, '_>,
    pending: &mut preparation::Queue,
    vocoder: &Arc<progressive::VocoderTemplate>,
    events: &Events,
    name: &str,
    version: &str,
    model_path: &std::path::Path,
) {
    let now = Instant::now();
    let timeout = state.stall_timeout_effective;
    let base = state.stall_timeout_base;
    if let Some((pipeline, age)) = vocoder.activity()
        && age >= timeout
    {
        let message = format!(
            "Shared vocoder worker stopped responding after {:.1}s while generating note group audio (vocoder pipeline #{pipeline}, limit {:.0}s for voice {name} version {version}, model {}). The worker was marked failed and will be replaced; affected note groups are retried.",
            age.as_secs_f64(),
            timeout.as_secs_f64(),
            model_path.display()
        );
        if vocoder.fail_service(message.clone()) {
            eprintln!(
                "[VokalEdit][stall] thread=synthesis-worker module=synthesis/runtime/worker/runner.rs vocoder_thread=rynthvx-vocoder module=synthesis/engine/progressive/pipeline/service.rs pipeline=#{pipeline} active_seconds={:.1} timeout={:.0}s base={:.0}s source={} reason=shared vocoder worker did not finish a batch",
                age.as_secs_f64(),
                timeout.as_secs_f64(),
                base.as_secs_f64(),
                state.stall_timeout_source
            );
        }
    }
    let preparing: std::collections::BTreeSet<_> = pending.owners().into_iter().collect();
    for job in state.cache.running_jobs() {
        let owner = job.request.owner;
        let (last, stage) = state
            .progress_at
            .get(&owner)
            .map(|(last, stage)| (*last, stage.clone()))
            .unwrap_or((now, "starting".to_owned()));
        let activity = if preparing.contains(&owner) {
            GroupActivity::Preparing
        } else if let Some(session) = state.sessions.get(&owner) {
            match session.vocoder_wait() {
                progressive::WaitState::Processing { started } => {
                    GroupActivity::Processing { started }
                }
                progressive::WaitState::Queued => GroupActivity::QueuedForVocoder,
                progressive::WaitState::Idle => GroupActivity::Idle,
            }
        } else {
            GroupActivity::Idle
        };
        let last_progress = match activity {
            GroupActivity::Preparing => events
                .diagnostics
                .last_progress(owner)
                .map_or(last, |event| event.max(last)),
            GroupActivity::Processing { started } => started,
            GroupActivity::QueuedForVocoder | GroupActivity::Idle => last,
        };
        if stall_verdict(now, last_progress, timeout, activity) != StallVerdict::Expired {
            continue;
        }
        let (activity_label, waiting_for, mode) = match activity {
            GroupActivity::Preparing => {
                ("preparing", "acoustic preparation on the shared compute pool", "preparing")
            }
            GroupActivity::Processing { .. } => {
                ("vocoder_batch", "shared vocoder worker batch", "processing")
            }
            GroupActivity::QueuedForVocoder => {
                ("queued_for_vocoder", "fair vocoder queue", "queued")
            }
            GroupActivity::Idle => ("idle", "next render slice", "idle"),
        };
        let waited = now.saturating_duration_since(last_progress).as_secs_f64();
        let error = format!(
            "Rendering timed out after {:.0}s without real progress for note group {} on voice {} version {} (model {}). Stage: {}. Activity: {activity_label}, waiting for: {waiting_for}, active for {waited:.0}s (timer: wall clock since the active work last made real progress; base {:.0}s, source {}, effective {:.0}s at {} running groups; queued groups are not timed). Max attempts: {MAX_RENDER_ATTEMPTS}. A model file may be incompatible or conflicting, or the vocoder worker may have stopped; the group is requeued while attempts remain.",
            timeout.as_secs_f64(),
            owner.0,
            name,
            version,
            model_path.display(),
            stage,
            base.as_secs_f64(),
            state.stall_timeout_source,
            timeout.as_secs_f64(),
            state.cache.running_jobs().len(),
        );
        eprintln!(
            "[VokalEdit][stall] thread=synthesis-worker module=synthesis/runtime/worker/runner.rs note_group={} stage={} activity={activity_label} waiting_for={waiting_for} mode={mode} waited={waited:.1}s timeout={:.0}s base={:.0}s source={} running_groups={} attempts={} reason=no real progress",
            owner.0,
            stage,
            timeout.as_secs_f64(),
            base.as_secs_f64(),
            state.stall_timeout_source,
            state.cache.running_jobs().len(),
            MAX_RENDER_ATTEMPTS,
        );
        pending.cancel(owner);
        state.sessions.remove(&owner);
        state.clear_progress(owner);
        finish_error(state, events, &job, error);
    }
}

#[allow(clippy::too_many_arguments)]
fn advance<'network, 'tree>(
    state: &mut WorkState<'network, 'tree>,
    network: &'network progressive::Network<'tree>,
    vocoder: &Arc<progressive::VocoderTemplate>,
    voice: &'tree PreparedVoice,
    voice_tag: Option<&str>,
    voice_context: &str,
    commands: &Receiver<Command>,
    events: &Events,
    control: &Control,
    owner: OwnerId,
    target: f64,
    playback: bool,
    nonblocking: bool,
) -> bool {
    let Some(mut session) = state.sessions.remove(&owner) else {
        return true;
    };
    let _active = control.register(&session.job, state.reset_generation);
    let zero = session.job.request.input.experiments.settings.zero_gru_weights;
    let demand_seconds = state.demand_seconds;
    let playing = state.playing;
    let seek_generation = state.seek_generation;
    session.diagnostics.advances += 1;
    let result = execution::render_scope(session.job.cancellation(), zero, || {
        let _advance_profile=crate::synthesis::render_profile::stage("render.advance");
        execution::checkpoint()?;
        // A seek repositions only the playback cursor. The background cursor
        // keeps its position so nothing already rendered is thrown away.
        if session.seek_generation != seek_generation {
            session.seek_generation = seek_generation;
            session.demand = None;
        }
        if !playing {
            session.demand = None;
        }
        if session.demand.as_ref().is_some_and(|cursor| cursor.is_finished()) {
            session.demand = None;
        }
        if session.cursor.as_ref().is_some_and(|cursor| cursor.is_finished()) {
            session.cursor = None;
        }
        // A background cursor that already covers the requested target is
        // simply advanced; playback never interrupts it.
        if session
            .cursor
            .as_ref()
            .is_some_and(|cursor| cursor.covers_demand(&session.prepared, target))
        {
            let cursor = session.cursor.as_mut().expect("background cursor checked above");
            return if nonblocking {
                session.prepared.advance_nonblocking(cursor, 128, |stage| {
                    checkpoint(state, commands, events, owner, stage)
                })
            } else {
                session.prepared.advance(cursor, 512, |stage| {
                    checkpoint(state, commands, events, owner, stage)
                })
            };
        }
        // Playback-critical audio outside the background cursor gets its own
        // cursor beside the paused background cursor.
        if playback && playing && session.prepared.needs_audio(target) {
            let focus = if session.prepared.needs_audio(demand_seconds)
                && target >= demand_seconds
                && target <= demand_seconds + 2.0
            {
                demand_seconds
            } else {
                target
            };
            let covered = session
                .demand
                .as_ref()
                .is_some_and(|cursor| cursor.covers_demand(&session.prepared, focus));
            if !covered {
                let start_at = session.prepared.next_needed(focus).unwrap_or(focus);
                if session.demand.is_some() {
                    session.diagnostics.restarted("demand");
                }
                session.demand = session.prepared.start(network, voice, vocoder, start_at)?;
            }
            let cursor = session.demand.as_mut().expect("playback cursor started above");
            let block = !playback;
            return if nonblocking && !block {
                session.prepared.advance_nonblocking(cursor, 128, |stage| {
                    checkpoint(state, commands, events, owner, stage)
                })
            } else {
                session.prepared.advance(cursor, 512, |stage| {
                    checkpoint(state, commands, events, owner, stage)
                })
            };
        }
        // Background render: start at the first missing range if there is no
        // cursor, otherwise continue the existing cursor where it stopped.
        if session.cursor.is_none() {
            session.diagnostics.cursor_starts += 1;
            session.cursor = session.prepared.start(network, voice, vocoder, target)?;
        }
        match session.cursor.as_mut() {
            Some(cursor) if nonblocking => session.prepared.advance_nonblocking(cursor, 128, |stage| {
                checkpoint(state, commands, events, owner, stage)
            }),
            Some(cursor) => session.prepared.advance(cursor, 512, |stage| {
                checkpoint(state, commands, events, owner, stage)
            }),
            None if session.prepared.is_complete() => Ok(Vec::new()),
            None => Err(VoiceError::new("An unfinished note group has no executable audio range")),
        }
    });

    state.drain(commands);
    if session.job.is_cancelled() {
        events.diagnostics.cancelled(owner);
        return true;
    }
    if !session.f0_cleanup_reported {
        let summary = session
            .cursor
            .as_ref()
            .and_then(progressive::Cursor::f0_cleanup)
            .or_else(|| {
                session
                    .demand
                    .as_ref()
                    .and_then(progressive::Cursor::f0_cleanup)
            })
            .filter(|summary| summary.changed() > 0);
        if let Some(summary) = summary {
            session.f0_cleanup_reported = true;
            let warning = crate::lformat!(
                "F0 pitch data was repaired before the vocoder: {}, note group {}, {} samples replaced, {} samples clamped, first note at {:.3} s, pitch {:.2} st",
                voice_context,
                owner.0,
                summary.replaced_invalid,
                summary.clamped,
                summary.note_start_seconds,
                summary.note_pitch
            );
            eprintln!(
                "[VokalEdit][f0-cleanup] thread=synthesis-worker module=synthesis/engine/progressive/cursor.rs note_group={} replaced_invalid={} clamped={} fallback={} first_note_seconds={:.3} first_note_pitch={:.2} voice={}",
                owner.0,
                summary.replaced_invalid,
                summary.clamped,
                summary.fallback,
                summary.note_start_seconds,
                summary.note_pitch,
                voice_context
            );
            let _ = events.send(Event::Warning {
                revision: Some(state.revision),
                warning,
            });
        }
    }
    match result {
        Ok(chunks) => {
            let empty = chunks.is_empty();
            let first_audio = session.diagnostics.audio(&chunks);
            if first_audio.is_some() {
                eprintln!(
                    "[VokalEdit][render-perf] thread=synthesis-worker module=synthesis/runtime/worker/runner.rs note_group={} members={} event=first_audio first_audio_seconds={:.3}",
                    owner.0,
                    session.prepared.member_count(),
                    session.diagnostics.first_audio_seconds().unwrap_or(0.0),
                );
            }
            events.diagnostics.observe(&mut session, target, false);
            let produced = !chunks.is_empty();
            if let Err(error) = state.publish_chunks(&mut session, chunks, events) {
                state.clear_progress(owner);
                finish_error(
                    state,
                    events,
                    &session.job,
                    format!("{error} ({voice_context}, note group {})", owner.0),
                );
            } else if session.prepared.is_complete() {
                state.clear_progress(owner);
                events.diagnostics.observe(&mut session, target, true);
                let members = session.prepared.member_count();
                let first_audio_seconds = session.diagnostics.first_audio_seconds();
                let result = session.prepared.finish();
                finish(state, events, &session.job, voice_tag, members, first_audio_seconds, result);
            } else {
                if produced {
                    state.touch_progress(owner, "rendering audio");
                }
                state.sessions.insert(owner, session);
            }
            empty
        }
        Err(error) => {
            state.clear_progress(owner);
            events.diagnostics.observe(&mut session, target, true);
            let location = session.prepared.note_location();
            let location_text = location.map_or_else(String::new, |(seconds, pitch)| {
                format!(" (first note at {seconds:.3} s, pitch {pitch:.2} st)")
            });
            let detailed = format!(
                "{error}{location_text} ({voice_context}, note group {})",
                owner.0
            );
            let note_message = crate::lformat!(
                "Note group {} was rendered as silence: {}",
                owner.0,
                detailed
            );
            let members = session.prepared.member_count();
            let first_audio_seconds = session.diagnostics.first_audio_seconds();
            match session.prepared.silence(&note_message) {
                Ok(rendered) => {
                    state.silent_groups.insert(owner);
                    let skipped = state.silent_groups.len();
                    let warning = crate::lformat!(
                        "Note group {} was skipped and rendered as silence ({} groups skipped so far): {}",
                        owner.0,
                        skipped,
                        detailed
                    );
                    eprintln!(
                        "[VokalEdit][render] thread=synthesis-worker module=synthesis/runtime/worker/runner.rs note_group={} rendered_as_silence skipped_groups={} error={}",
                        owner.0, skipped, detailed
                    );
                    let _ = events.send(Event::Warning {
                        revision: Some(state.revision),
                        warning,
                    });
                    let phonemes = rendered.visuals.phonemes.clone();
                    let input = Arc::clone(&session.job.request.input);
                    finish(state, events, &session.job, voice_tag, members, first_audio_seconds, Ok(rendered));
                    let mirrors = super::state::equivalent_owners(&state.cache, owner);
                    super::publication::phonemes(events, state.revision, &mirrors, &input, &phonemes);
                }
                Err(fallback_error) => {
                    finish_error(
                        state,
                        events,
                        &session.job,
                        format!("{detailed}; silence fallback failed: {fallback_error}"),
                    );
                }
            }
            true
        }
    }
}

fn checkpoint(
    state: &mut WorkState<'_, '_>,
    commands: &Receiver<Command>,
    events: &Events,
    owner: OwnerId,
    stage: RenderStage,
) -> voice::Result<()> {
    state.drain(commands);
    execution::checkpoint()?;
    let label = stage.label();
    state.touch_progress(owner, label);
    let _ = events.send(Event::Progress {
        revision: state.revision,
        owner,
        stage: label.into(),
    });
    Ok(())
}

fn finish(
    state: &mut WorkState<'_, '_>,
    events: &Events,
    job: &RenderJob,
    voice_tag: Option<&str>,
    members: usize,
    first_audio_seconds: Option<f64>,
    result: voice::Result<engine::RenderResult>,
) {
    let result = match result {
        Ok(result) => result,
        Err(error) => {
            finish_error(state, events, job, error.to_string());
            return;
        }
    };
    let total_seconds = job.started().elapsed().as_secs_f64();
    let timings = &result.timings;
    eprintln!(
        "[VokalEdit][render-perf] thread=synthesis-worker module=synthesis/runtime/worker/runner.rs note_group={} members={} event=complete first_audio_seconds={:.3} total_seconds={:.3} stage_timings_ms=duration:{:.1},pitch:{:.1},timbre:{:.1},vocoder:{:.1},visuals:{:.1}",
        job.request.owner.0,
        members,
        first_audio_seconds.unwrap_or(-1.0),
        total_seconds,
        timings.duration_ms,
        timings.pitch_ms,
        timings.timbre_ms,
        timings.vocoder_ms,
        timings.visuals_ms,
    );
    let clip = Arc::new(RenderedClip {
        audio: Arc::new(result.audio),
        visuals: Arc::new(result.visuals),
        state: Some(Arc::new(result.state)),
    });
    events.diagnostics.finished(job.request.owner, None);
    let key = crate::synthesis::disk_cache::vocal::cache_key(voice_tag, &job.request.input);
    {
        let _profile=crate::synthesis::render_profile::stage("file_write.disk_cache");
        visuals::persist_disk_cache(key, &job.request.input, &clip);
    }
    if let Completion::Failed(error) = state.cache.finish(job, Ok(clip)) {
        let _ = events.send(Event::Error {
            revision: Some(state.revision),
            error: crate::lformat!("Note group synthesis failed: {error}"),
        });
    }
}

fn finish_error(state: &mut WorkState<'_, '_>, events: &Events, job: &RenderJob, error: String) {
    let owner = job.request.owner;
    state.clear_progress(owner);
    let hint = crate::i18n::t("pitch data for this group had no usable F0");
    let error = if error.contains("Vocoder LF source inputs") && !error.contains(hint) && !error.contains("pitch data for this group had no usable F0") {
        format!("{error}; {hint}")
    } else {
        error
    };
    match state
        .cache
        .fail_or_retry(job, error.clone(), MAX_RENDER_ATTEMPTS)
    {
        RetryOutcome::Requeued { failed_attempt, max_attempts } => {
            let next_attempt = failed_attempt.saturating_add(1);
            events
                .diagnostics
                .retrying(owner, &error, next_attempt, max_attempts);
            eprintln!(
                "[VokalEdit][render] thread=synthesis-worker module=synthesis/runtime/worker/runner.rs note_group={} failed_attempt={}/{} requeued_for_attempt={} error={}",
                owner.0, failed_attempt, max_attempts, next_attempt, error
            );
        }
        RetryOutcome::Failed(error) => {
            events.diagnostics.finished(owner, Some(&error));
            let _ = events.send(Event::Error {
                revision: Some(state.revision),
                error: crate::lformat!("Note group synthesis failed: {error}"),
            });
        }
        RetryOutcome::Discarded => {
            events.diagnostics.finished(owner, Some(&error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparation_concurrency_scales_with_pool_size_up_to_four() {
        assert_eq!(preparation_concurrency(0), 1);
        assert_eq!(preparation_concurrency(1), 1);
        assert_eq!(preparation_concurrency(2), 2);
        assert_eq!(preparation_concurrency(3), 3);
        for threads in [4, 8, 16, 64] {
            assert_eq!(preparation_concurrency(threads), 4);
        }
    }

    #[test]
    fn stall_timeout_defaults_to_ten_minutes_and_accepts_env_override() {
        assert_eq!(
            stall_timeout_for(None),
            (Duration::from_secs(600), "default")
        );
        assert_eq!(
            stall_timeout_for(Some("900")),
            (Duration::from_secs(900), "env VOKALEDIT_RENDER_STALL_TIMEOUT_SECS")
        );
        assert_eq!(stall_timeout_for(Some(" 45 ")).0, Duration::from_secs(45));
    }

    #[test]
    fn invalid_stall_timeout_falls_back_to_new_default() {
        for invalid in ["0", "-5", "abc", ""] {
            let (timeout, source) = stall_timeout_for(Some(invalid));
            assert_eq!(timeout, Duration::from_secs(600));
            assert!(source.contains("invalid"));
        }
    }

    #[test]
    fn stall_timeout_scales_for_large_projects_and_caps_at_three_times() {
        let base = Duration::from_secs(600);
        assert_eq!(scale_stall_timeout(base, 0), base);
        assert_eq!(scale_stall_timeout(base, 1), base);
        assert_eq!(scale_stall_timeout(base, 12), base);
        assert_eq!(scale_stall_timeout(base, 13), Duration::from_secs(1200));
        assert_eq!(scale_stall_timeout(base, 24), Duration::from_secs(1200));
        assert_eq!(scale_stall_timeout(base, 25), Duration::from_secs(1800));
        assert_eq!(scale_stall_timeout(base, 100), Duration::from_secs(1800));
    }

    #[test]
    fn queued_group_never_hits_the_stall_timer() {
        let now = Instant::now();
        let long_ago = now - Duration::from_secs(3600);
        let timeout = Duration::from_secs(600);
        assert_eq!(
            stall_verdict(now, long_ago, timeout, GroupActivity::QueuedForVocoder),
            StallVerdict::NotWorking
        );
        assert_eq!(
            stall_verdict(now, long_ago, timeout, GroupActivity::Idle),
            StallVerdict::NotWorking
        );
    }

    #[test]
    fn active_work_timer_uses_real_progress_and_batch_start() {
        let now = Instant::now();
        let timeout = Duration::from_secs(600);
        let started = now - Duration::from_secs(601);
        assert_eq!(
            stall_verdict(
                now,
                now - Duration::from_secs(3600),
                timeout,
                GroupActivity::Processing { started }
            ),
            StallVerdict::Expired
        );
        assert_eq!(
            stall_verdict(
                now,
                now - Duration::from_secs(10),
                timeout,
                GroupActivity::Processing { started: now - Duration::from_secs(5) }
            ),
            StallVerdict::Healthy
        );
        // Preparation progress is refreshed by real stage checkpoints from the
        // compute-pool task, so an old start does not expire a group that is
        // still reporting stages.
        assert_eq!(
            stall_verdict(
                now,
                now - Duration::from_secs(10),
                timeout,
                GroupActivity::Preparing
            ),
            StallVerdict::Healthy
        );
        assert_eq!(
            stall_verdict(
                now,
                now - Duration::from_secs(601),
                timeout,
                GroupActivity::Preparing
            ),
            StallVerdict::Expired
        );
    }
}
