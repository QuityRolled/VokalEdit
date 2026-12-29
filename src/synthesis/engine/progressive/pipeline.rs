use crate::synthesis::{
    execution::{self, Cancellation},
    inference::Sequence,
    stages::vocoder::{VocoderOutput, VocoderStage, VocoderStream},
    voice::{PreparedTree, Result, VoiceError},
};
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    },
    time::{Duration, Instant},
};

const MAX_OUTSTANDING: usize = 4;
const WAIT: Duration = Duration::from_millis(10);
mod diagnostics;
mod service;

use service::{Reply, Request, VocoderService};

/// How a note group is currently using the shared vocoder. The stall timer
/// only runs for `Processing`; a group waiting in the fair queue is excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitState {
    Idle,
    Queued,
    Processing { started: Instant },
}

impl WaitState {
    pub fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Processing { started: a }, Self::Processing { started: b }) => {
                Self::Processing { started: a.min(b) }
            }
            (Self::Processing { started }, _) | (_, Self::Processing { started }) => {
                Self::Processing { started }
            }
            (Self::Queued, _) | (_, Self::Queued) => Self::Queued,
            _ => Self::Idle,
        }
    }
}

/// One prepared vocoder model per loaded voice worker. The template owns one
/// shared vocoder worker thread and a fair round-robin queue for every note
/// group rendered by this voice. Opening a cursor submits a stream; it does not
/// start another vocoder thread.
pub struct VocoderTemplate {
    tree: Arc<PreparedTree>,
    stage: VocoderStage<'static>,
    service: Mutex<Option<Arc<VocoderService>>>,
}

impl VocoderTemplate {
    pub fn prepare(tree: Arc<PreparedTree>) -> Result<Self> {
        let stage = VocoderStage::prepare(&tree)?;
        // SAFETY: `stage` only borrows the `PreparedTree` owned by `self.tree`,
        // which lives next to it for the whole lifetime of this value. The
        // `Arc` keeps the tree at a stable heap address when the template moves.
        let stage: VocoderStage<'static> = unsafe { std::mem::transmute(stage) };
        Ok(Self { tree, stage, service: Mutex::new(None) })
    }

    fn stage(&self) -> VocoderStage<'_> {
        self.stage.clone()
    }

    pub(super) fn service(self: &Arc<Self>) -> Result<Arc<VocoderService>> {
        let mut guard = self.service.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(service) = guard.as_ref().filter(|service| !service.is_dead()) {
            return Ok(Arc::clone(service));
        }
        let service = VocoderService::spawn(Arc::downgrade(self))?;
        *guard = Some(Arc::clone(&service));
        Ok(service)
    }

    /// Opens a vocoder stream for one note group. The returned entry keeps its
    /// own `Arc<PreparedTree>` alive, so the stream stays valid even if the
    /// template is dropped while a batch is still finishing.
    fn open_stream(
        &self,
        effects: Option<crate::synthesis::stages::vocoder::effects::EffectTimeline>,
        compatible_dispatch: bool,
        native_dds: bool,
        seeds: Option<Arc<[u64]>>,
    ) -> Result<StreamEntry> {
        let tree = Arc::clone(&self.tree);
        let started = Instant::now();
        let mut stage = self.stage();
        stage.effects = effects.map(|timeline| timeline.configured(&self.tree.r3));
        if compatible_dispatch {
            stage.set_compatible_dispatch();
        }
        if native_dds {
            stage.set_native_dds();
        }
        if let Some(seeds) = seeds {
            stage.set_editor_seed_source(seeds);
        }
        // SAFETY: `tree` (owned by the returned StreamEntry) keeps the
        // PreparedTree at a stable heap address for the whole stream lifetime.
        let stage: VocoderStage<'static> = unsafe { std::mem::transmute(stage) };
        let stream = stage.into_stream()?;
        let setup_ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok(StreamEntry { _tree: tree, stream, setup_ms })
    }

    /// Current shared-vocoder activity for the stall watchdog and diagnostics.
    pub fn activity(&self) -> Option<(usize, Duration)> {
        let guard = self.service.lock().unwrap_or_else(|error| error.into_inner());
        guard.as_ref().and_then(|service| service.activity())
    }

    /// Fails the current shared vocoder worker with a clear error. Pipelines
    /// see the error immediately; the next retry opens a fresh worker.
    pub fn fail_service(&self, message: String) -> bool {
        let guard = self.service.lock().unwrap_or_else(|error| error.into_inner());
        guard.as_ref().is_some_and(|service| service.fail(message))
    }

    pub fn watchdog_snapshot(&self) -> serde_json::Value {
        let guard = self.service.lock().unwrap_or_else(|error| error.into_inner());
        match guard.as_ref() {
            Some(service) => service.watchdog_snapshot(),
            None => serde_json::json!({
                "state": "not started", "thread": "rynthvx-vocoder",
                "module": "synthesis/engine/progressive/pipeline.rs",
            }),
        }
    }
}

pub(super) struct StreamEntry {
    _tree: Arc<PreparedTree>,
    pub(super) stream: VocoderStream<'static>,
    pub(super) setup_ms: f64,
}

pub(super) struct Input {
    pub(super) sequence: usize,
    pub(super) physical: Sequence,
    pub(super) controls: Option<Sequence>,
    pub(super) natural_final: bool,
}

pub(super) struct Output {
    pub(super) sequence: usize,
    pub pcm: VocoderOutput,
    pub natural_final: bool,
    pub elapsed_ms: f64,
}

pub(super) struct Pipeline {
    service: Arc<VocoderService>,
    id: usize,
    output: Option<Receiver<Reply>>,
    reply: Option<Sender<Reply>>,
    cancellation: Cancellation,
    submitted: usize,
    received: usize,
    final_submitted: bool,
    progress: diagnostics::Progress,
    closed: bool,
}

impl Pipeline {
    pub(super) fn diagnostics(&self) -> serde_json::Value {
        serde_json::json!({
            "submitted_batches": self.submitted, "received_batches": self.received,
            "outstanding_batches": self.submitted - self.received,
            "final_submitted": self.final_submitted,
            "vocoder_pipeline_id": self.id,
            "worker_exited": self.service.is_dead(),
            "worker": self.progress.snapshot(),
        })
    }

    #[expect(clippy::too_many_arguments, reason = "Pipeline opening forwards voice output options and shared progress")]
    pub fn new(
        template: Arc<VocoderTemplate>,
        effects: Option<crate::synthesis::stages::vocoder::effects::EffectTimeline>,
        compatible_dispatch: bool,
        native_dds: bool,
        seeds: Option<Arc<[u64]>>,
    ) -> Result<Self> {
        let cancellation = Cancellation::child(execution::current());
        let progress = diagnostics::Progress::default();
        let service = template.service()?;
        let id = service.next_pipeline();
        let (reply, output) = mpsc::channel();
        let open = Request::Open(service::OpenRequest {
            id,
            effects,
            compatible_dispatch,
            native_dds,
            seeds,
            zero_gru_weights: execution::zero_gru_weights(),
            cancellation: cancellation.clone(),
            progress: progress.clone(),
            reply: reply.clone(),
        });
        service.send(open)?;
        Ok(Self {
            service,
            id,
            output: Some(output),
            reply: Some(reply),
            cancellation,
            submitted: 0,
            received: 0,
            final_submitted: false,
            progress,
            closed: false,
        })
    }

    /// The shared service this pipeline talks to, even after it has failed.
    pub(super) fn service_failure(&self) -> Option<String> {
        self.service.failure()
    }

    pub fn can_submit(&self) -> bool {
        !self.final_submitted && self.submitted - self.received < MAX_OUTSTANDING
    }

    pub fn wait_state(&self) -> WaitState {
        if self.submitted == self.received {
            return WaitState::Idle;
        }
        match self.progress.generating_since() {
            Some(started) => WaitState::Processing { started },
            None => WaitState::Queued,
        }
    }

    pub fn submit(
        &mut self,
        physical: Sequence,
        controls: Option<Sequence>,
        natural_final: bool,
    ) -> Result<()> {
        if !self.can_submit()
            || physical.frames > 128
            || physical.channels != 72
            || controls.as_ref().is_some_and(|controls| {
                controls.channels != 2 || physical.frames != controls.frames
            })
        {
            return Err(VoiceError::new("Invalid progressive vocoder submission"));
        }
        execution::checkpoint()?;
        if let Some(error) = self.service_failure() {
            return Err(VoiceError::new(error));
        }
        let reply = self.reply.clone().ok_or_else(worker_stopped)?;
        let input = Input {
            sequence: self.submitted,
            physical,
            controls,
            natural_final,
        };
        let request = Request::Submit(service::SubmitRequest {
            id: self.id,
            input,
            zero_gru_weights: execution::zero_gru_weights(),
            cancellation: self.cancellation.clone(),
            progress: self.progress.clone(),
            reply,
        });
        if let Err(error) = self.service.send(request) {
            while self.poll()?.is_some() {}
            return Err(error);
        }
        self.submitted += 1;
        self.final_submitted = natural_final;
        Ok(())
    }

    pub fn poll(&mut self) -> Result<Option<Output>> {
        if let Some(error) = self.service_failure() {
            return Err(VoiceError::new(error));
        }
        loop {
            let reply = match self.output.as_ref().expect("open pipeline").try_recv() {
                Ok(reply) => reply,
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => return Err(self.stopped_error()),
            };
            if let Some(output) = self.accept_reply(reply)? {
                return Ok(Some(output));
            }
        }
    }

    pub fn wait(&mut self) -> Result<Option<Output>> {
        if let Some(error) = self.service_failure() {
            return Err(VoiceError::new(error));
        }
        loop {
            let reply = match self
                .output
                .as_ref()
                .expect("open pipeline")
                .recv_timeout(WAIT)
            {
                Ok(reply) => reply,
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(error) = self.service_failure() {
                        return Err(VoiceError::new(error));
                    }
                    return Ok(None);
                }
                Err(RecvTimeoutError::Disconnected) => return Err(self.stopped_error()),
            };
            if let Some(output) = self.accept_reply(reply)? {
                return Ok(Some(output));
            }
        }
    }

    fn accept_reply(&mut self, reply: Reply) -> Result<Option<Output>> {
        match reply {
            Reply::Opened(Ok(())) => Ok(None),
            Reply::Opened(Err(error)) => Err(error),
            Reply::Output(result) => self.accept(result).map(Some),
        }
    }

    fn stopped_error(&self) -> VoiceError {
        self.service_failure()
            .map(VoiceError::new)
            .unwrap_or_else(worker_stopped)
    }

    fn accept(&mut self, result: Result<Output>) -> Result<Output> {
        let output = result?;
        if output.sequence != self.received || self.received >= self.submitted {
            return Err(VoiceError::new(
                "Progressive vocoder output is out of order",
            ));
        }
        self.received += 1;
        Ok(output)
    }

    pub fn stop(&mut self) {
        if self.closed {
            return;
        }
        self.cancellation.cancel();
        self.input.take();
        self.output.take();
        if let Some(worker) = self.worker.take() {
            join_worker(worker);
        }
        self.closed = true;
        self.cancellation.cancel();
        self.service.close(self.id);
        self.reply.take();
        self.output.take();
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        self.stop();
    }
}

fn join_worker(worker: JoinHandle<()>) {
    if rayon::current_thread_index().is_some() {
        // The worker may be waiting on inference scheduled on this same pool.
        // Yield to that work rather than detach a worker or block a pool thread.
        while !worker.is_finished() {
            if matches!(rayon::yield_now(), Some(rayon::Yield::Idle)) {
                thread::yield_now();
            }
        }
    }
    let _ = worker.join();
}

fn worker_stopped() -> VoiceError {
    VoiceError::new("Progressive vocoder worker exited before completing its output")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_state_merging_prefers_active_work_over_queue() {
        let started = Instant::now();
        let processing = WaitState::Processing { started };
        assert_eq!(processing.merge(WaitState::Queued), processing);
        assert_eq!(WaitState::Queued.merge(processing), processing);
        assert_eq!(WaitState::Queued.merge(WaitState::Idle), WaitState::Queued);
        assert_eq!(WaitState::Idle.merge(WaitState::Idle), WaitState::Idle);
        let later = WaitState::Processing { started: started + Duration::from_secs(1) };
        assert_eq!(processing.merge(later), processing);
    }
}
