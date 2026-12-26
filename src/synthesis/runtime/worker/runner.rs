use super::{
    Command, Event, preparation,
    state::{Session, WorkState},
    visuals::{self, DiskLookup},
};
use crate::synthesis::{
    engine::{self, RenderStage, progressive},
    execution,
    plan::OwnerId,
    render_cache::{Completion, RenderJob},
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

const DEFAULT_STALL_TIMEOUT_SECS: u64 = 180;

fn stall_timeout() -> Duration {
    std::env::var("VOKALEDIT_RENDER_STALL_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .map(Duration::from_secs)
        .unwrap_or(Duration::from_secs(DEFAULT_STALL_TIMEOUT_SECS))
}

/// Leaves compute-pool capacity for the vocoder and live audio. Starting one
/// preparation job per render thread for every voice starved vocoder batches
/// behind long acoustic preparations, so the first audio never appeared.
fn preparation_concurrency(threads: usize) -> usize {
    (threads / 3).clamp(1, 4)
}

#[expect(clippy::too_many_arguments, reason = "Worker boundary forwards separate model resources, event channels and cancellation state")]
pub(super) fn run(
    path: PathBuf,
    dictionaries: PathBuf,
    phone_conversion: Option<PathBuf>,
    duration_key_override: Option<u64>,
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
    let inventory=match VoiceInventory::load_with_vocoder(&path, r2_vocoder_required, r2_vocoder_source.as_ref()) {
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
    let loaded = Ok::<_,VoiceError>(inventory).and_then(|inventory| {
        loading_checkpoint()?;
        let prepared = inventory.prepare()?;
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
            Some(duration_key_override.unwrap_or(0))
        } else {
            None
        };
        loading_checkpoint()?;
        events.diagnostics.phase("Preparing acoustic networks");
        let network = progressive::Network::prepare(&voice)?;
        let vocoder = voice
            .shared_model("vocoder")
            .and_then(progressive::VocoderTemplate::prepare)?;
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
            let _ = events.send(Event::Error { revision: None, error });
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
    let timeout = stall_timeout();
    let voice_context = format!(
        "voice {name} version {version} (model {})",
        model_path.display()
    );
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
        expire_stalled(
            &mut state,
            &mut pending,
            &events,
            &name,
            &version,
            &model_path,
            timeout,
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
        // Start every queued note group that fits the preparation limit so
        // independent regions prepare side by side instead of waiting in a
        // single queue behind the first one.
        if !state.pitch_preview && state.preparing.len() < limit {
            for owner in state.cache.queued_owners() {
                if state.preparing.len() >= limit {
                    break;
                }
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
            }
            state.preparing = pending.owners();
        }
        let Some((owner, target, playback)) = state.next_work_detail() else {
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
        advance(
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
        );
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
        state.clear_progress(owner);
        events.diagnostics.cancelled(owner);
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

fn expire_stalled(
    state: &mut WorkState<'_, '_>,
    pending: &mut preparation::Queue,
    events: &Events,
    name: &str,
    version: &str,
    model_path: &std::path::Path,
    timeout: Duration,
) {
    let now = Instant::now();
    for job in state.cache.running_jobs() {
        let owner = job.request.owner;
        let Some((last, stage)) = state.progress_at.get(&owner) else {
            state.touch_progress(owner, "starting");
            continue;
        };
        if now.duration_since(*last) < timeout {
            continue;
        }
        let stage = stage.clone();
        let error = format!(
            "Rendering timed out after {:.0}s without progress for note group {} on voice {} version {} (model {}). Last stage: {}. A model file may be incompatible or conflicting, or the vocoder thread may have stopped.",
            timeout.as_secs_f64(),
            owner.0,
            name,
            version,
            model_path.display(),
            stage
        );
        finish_error(state, events, &job, error);
        pending.cancel(owner);
        state.sessions.remove(&owner);
        state.clear_progress(owner);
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
) {
    let Some(mut session) = state.sessions.remove(&owner) else {
        return;
    };
    let _active = control.register(&session.job, state.reset_generation);
    let zero = session.job.request.input.experiments.settings.zero_gru_weights;
    let demand_seconds = state.demand_seconds;
    let playing = state.playing;
    let seek_generation = state.seek_generation;
    session.diagnostics.advances += 1;
    let result = execution::render_scope(session.job.cancellation(), zero, || {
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
            return session.prepared.advance(cursor, 512, |stage| {
                checkpoint(state, commands, events, owner, stage)
            });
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
            return session.prepared.advance(cursor, 512, |stage| {
                checkpoint(state, commands, events, owner, stage)
            });
        }
        // Background render: start at the first missing range if there is no
        // cursor, otherwise continue the existing cursor where it stopped.
        if session.cursor.is_none() {
            session.diagnostics.cursor_starts += 1;
            session.cursor = session.prepared.start(network, voice, vocoder, target)?;
        }
        match session.cursor.as_mut() {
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
        return;
    }
    match result {
        Ok(chunks) => {
            session.diagnostics.audio(&chunks);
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
                finish(state, events, &session.job, voice_tag, session.prepared.finish());
            } else {
                if produced {
                    state.touch_progress(owner, "rendering audio");
                }
                state.sessions.insert(owner, session);
            }
        }
        Err(error) => {
            state.clear_progress(owner);
            events.diagnostics.observe(&mut session, target, true);
            finish_error(
                state,
                events,
                &session.job,
                format!("{error} ({voice_context}, note group {})", owner.0),
            );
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
    let _ = events.send(Event::Progress {
        revision: state.revision,
        owner,
        stage: stage.label().into(),
    });
    Ok(())
}

fn finish(
    state: &mut WorkState<'_, '_>,
    events: &Events,
    job: &RenderJob,
    voice_tag: Option<&str>,
    result: voice::Result<engine::RenderResult>,
) {
    let rendered = result
        .map(|result| {
            Arc::new(RenderedClip {
                audio: Arc::new(result.audio),
                visuals: Arc::new(result.visuals),
                state: Some(Arc::new(result.state)),
            })
        })
        .map_err(|error| error.to_string());
    events.diagnostics.finished(job.request.owner, rendered.as_ref().err().map(String::as_str));
    if let Ok(clip) = &rendered {
        let key = crate::synthesis::disk_cache::vocal::cache_key(voice_tag, &job.request.input);
        visuals::persist_disk_cache(key, &job.request.input, clip);
    }
    if let Completion::Failed(error) = state.cache.finish(job, rendered) {
        let _ = events.send(Event::Error {
            revision: Some(state.revision),
            error: format!("Note group synthesis failed: {error}"),
        });
    }
}

fn finish_error(state: &mut WorkState<'_, '_>, events: &Events, job: &RenderJob, error: String) {
    events.diagnostics.finished(job.request.owner, Some(&error));
    if let Completion::Failed(error) = state.cache.finish(job, Err(error)) {
        let _ = events.send(Event::Error {
            revision: Some(state.revision),
            error: format!("Note group synthesis failed: {error}"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparation_keeps_compute_headroom_for_vocoder_batches() {
        assert_eq!(preparation_concurrency(1), 1);
        assert_eq!(preparation_concurrency(2), 1);
        assert_eq!(preparation_concurrency(8), 2);
        assert_eq!(preparation_concurrency(16), 4);
        assert!(preparation_concurrency(64) < 64);
    }
}
