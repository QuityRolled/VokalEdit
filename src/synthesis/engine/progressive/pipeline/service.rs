use super::{
    Input, Output, StreamEntry, VocoderTemplate, WAIT,
    diagnostics,
};
use crate::synthesis::{
    execution::{self, Cancellation},
    voice::{Result, VoiceError},
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(super) enum Request {
    Open(OpenRequest),
    Submit(SubmitRequest),
    Close { id: usize },
}

pub(super) struct OpenRequest {
    pub id: usize,
    pub effects: Option<crate::synthesis::stages::vocoder::effects::EffectTimeline>,
    pub compatible_dispatch: bool,
    pub native_dds: bool,
    pub seeds: Option<Arc<[u64]>>,
    #[allow(dead_code)]
    pub zero_gru_weights: bool,
    pub cancellation: Cancellation,
    pub progress: diagnostics::Progress,
    pub reply: Sender<Reply>,
}

pub(super) struct SubmitRequest {
    pub id: usize,
    pub input: Input,
    pub zero_gru_weights: bool,
    pub cancellation: Cancellation,
    pub progress: diagnostics::Progress,
    pub reply: Sender<Reply>,
}

pub(super) enum Reply {
    Opened(Result<()>),
    Output(Result<Output>),
}

struct Job {
    pipeline: usize,
    input: Input,
    zero_gru_weights: bool,
    cancellation: Cancellation,
    progress: diagnostics::Progress,
    reply: Sender<Reply>,
}

struct ActiveJob {
    pipeline: usize,
    started: Instant,
    cancellation: Cancellation,
}

struct ServiceState {
    failure: Mutex<Option<String>>,
    stopping: AtomicBool,
    exited: AtomicBool,
    active: Mutex<Option<ActiveJob>>,
    next_pipeline: AtomicUsize,
}

impl ServiceState {
    fn new() -> Self {
        Self {
            failure: Mutex::new(None),
            stopping: AtomicBool::new(false),
            exited: AtomicBool::new(false),
            active: Mutex::new(None),
            next_pipeline: AtomicUsize::new(1),
        }
    }

    fn failure(&self) -> Option<String> {
        self.failure
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn is_dead(&self) -> bool {
        self.exited.load(Ordering::Acquire) || self.failure().is_some()
    }

    fn fail(&self, message: String) -> String {
        let mut guard = self.failure.lock().unwrap_or_else(|error| error.into_inner());
        let message = match guard.as_ref() {
            Some(existing) => existing.clone(),
            None => {
                *guard = Some(message.clone());
                message
            }
        };
        drop(guard);
        let cancellation = self
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .map(|active| active.cancellation.clone());
        if let Some(cancellation) = cancellation {
            cancellation.cancel();
        }
        message
    }

    fn begin_job(&self, pipeline: usize, cancellation: Cancellation) {
        *self.active.lock().unwrap_or_else(|error| error.into_inner()) = Some(ActiveJob {
            pipeline,
            started: Instant::now(),
            cancellation,
        });
    }

    fn end_job(&self) {
        *self.active.lock().unwrap_or_else(|error| error.into_inner()) = None;
    }

    fn activity(&self) -> Option<(usize, Duration)> {
        self.active
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .map(|active| (active.pipeline, active.started.elapsed()))
    }
}

/// Shared vocoder worker for one loaded voice. One thread owns every stream
/// and processes one batch at a time; jobs from all note groups wait in a
/// round-robin queue so a group with many batches cannot starve the rest.
pub(crate) struct VocoderService {
    sender: Sender<Request>,
    state: Arc<ServiceState>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl VocoderService {
    pub fn spawn(template: Weak<VocoderTemplate>) -> Result<Arc<Self>> {
        let state = Arc::new(ServiceState::new());
        let (sender, requests) = mpsc::channel();
        let worker_state = Arc::clone(&state);
        let worker = thread::Builder::new()
            .name("rynthvx-vocoder".into())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    worker_loop(template, &requests, &worker_state);
                }));
                if let Err(panic) = outcome {
                    let detail = panic
                        .downcast_ref::<String>()
                        .map(String::as_str)
                        .or_else(|| panic.downcast_ref::<&str>().copied())
                        .unwrap_or("unknown panic");
                    worker_state.fail(format!("Progressive vocoder worker panicked: {detail}"));
                }
                worker_state.exited.store(true, Ordering::Release);
                if !worker_state.stopping.load(Ordering::Acquire)
                    && worker_state.failure().is_none()
                {
                    worker_state.fail(
                        "Progressive vocoder worker exited before completing its output".into(),
                    );
                }
            })
            .map_err(|error| {
                VoiceError::new(format!(
                    "Could not start the progressive vocoder worker thread: {error}"
                ))
            })?;
        Ok(Arc::new(Self {
            sender,
            state,
            worker: Mutex::new(Some(worker)),
        }))
    }

    pub fn next_pipeline(&self) -> usize {
        self.state.next_pipeline.fetch_add(1, Ordering::Relaxed)
    }

    pub(super) fn send(&self, request: Request) -> Result<()> {
        if let Some(error) = self.failure() {
            return Err(VoiceError::new(error));
        }
        self.sender.send(request).map_err(|_| {
            VoiceError::new(self.failure().unwrap_or_else(|| {
                "Progressive vocoder worker stopped accepting input".into()
            }))
        })
    }

    pub fn close(&self, id: usize) {
        let _ = self.sender.send(Request::Close { id });
    }

    pub fn failure(&self) -> Option<String> {
        self.state.failure()
    }

    pub fn is_dead(&self) -> bool {
        self.state.is_dead()
    }

    pub fn activity(&self) -> Option<(usize, Duration)> {
        self.state.activity()
    }

    pub fn fail(&self, message: String) -> bool {
        if self.state.is_dead() {
            return false;
        }
        let _ = self.state.fail(message);
        true
    }

    pub fn watchdog_snapshot(&self) -> serde_json::Value {
        let activity = self.state.activity();
        serde_json::json!({
            "thread": "rynthvx-vocoder",
            "module": "synthesis/engine/progressive/pipeline/service.rs",
            "state": if self.state.failure().is_some() {
                "failed"
            } else if self.state.exited.load(Ordering::Acquire) {
                "exited"
            } else {
                "running"
            },
            "failure": self.state.failure(),
            "active": activity.map(|(pipeline, age)| serde_json::json!({
                "vocoder_pipeline_id": pipeline,
                "active_seconds": age.as_secs_f64(),
            })),
            "queue": "fair round-robin per note group (one batch per turn)",
            "max_outstanding_batches_per_group": super::MAX_OUTSTANDING,
        })
    }
}

impl Drop for VocoderService {
    fn drop(&mut self) {
        self.state.stopping.store(true, Ordering::Release);
        // Never join here: a stopped/stuck vocoder computation must not freeze
        // the synthesis worker or voice unload. The thread observes the closed
        // request channel (and its cancellation flag) and exits on its own.
        self.worker
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
    }
}

struct FairQueue<T> {
    queues: HashMap<usize, VecDeque<T>>,
    order: VecDeque<usize>,
}

impl<T> Default for FairQueue<T> {
    fn default() -> Self {
        Self { queues: HashMap::new(), order: VecDeque::new() }
    }
}

impl<T> FairQueue<T> {
    fn push(&mut self, id: usize, item: T) {
        let queue = self.queues.entry(id).or_default();
        let was_empty = queue.is_empty();
        queue.push_back(item);
        if was_empty {
            self.order.push_back(id);
        }
    }

    fn pop(&mut self) -> Option<(usize, T)> {
        let id = self.order.pop_front()?;
        let queue = self.queues.get_mut(&id)?;
        let item = queue.pop_front()?;
        if queue.is_empty() {
            self.queues.remove(&id);
        } else {
            self.order.push_back(id);
        }
        Some((id, item))
    }

    fn remove(&mut self, id: usize) {
        self.queues.remove(&id);
        self.order.retain(|queued| *queued != id);
    }

    fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

fn worker_loop(
    template: Weak<VocoderTemplate>,
    requests: &Receiver<Request>,
    state: &ServiceState,
) {
    let mut streams: HashMap<usize, StreamEntry> = HashMap::new();
    let mut dead_streams: HashMap<usize, String> = HashMap::new();
    let mut queue = FairQueue::default();

    loop {
        if state.stopping.load(Ordering::Acquire) || state.failure().is_some() {
            break;
        }
        let first = if queue.is_empty() {
            match requests.recv_timeout(WAIT) {
                Ok(request) => Some(request),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match requests.try_recv() {
                Ok(request) => Some(request),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => break,
            }
        };
        if let Some(request) = first {
            handle_request(request, &template, state, &mut streams, &mut dead_streams, &mut queue);
        }
        loop {
            match requests.try_recv() {
                Ok(request) => handle_request(
                    request,
                    &template,
                    state,
                    &mut streams,
                    &mut dead_streams,
                    &mut queue,
                ),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        if state.failure().is_some() {
            break;
        }
        let Some((_, job)) = queue.pop() else {
            continue;
        };
        if !process_job(job, state, &mut streams) {
            break;
        }
    }
}

fn handle_request(
    request: Request,
    template: &Weak<VocoderTemplate>,
    state: &ServiceState,
    streams: &mut HashMap<usize, StreamEntry>,
    dead_streams: &mut HashMap<usize, String>,
    queue: &mut FairQueue<Job>,
) {
    match request {
        Request::Open(open) => {
            if let Some(error) = state.failure() {
                let _ = open.reply.send(Reply::Opened(Err(VoiceError::new(error))));
                return;
            }
            let Some(template) = template.upgrade() else {
                let error = VoiceError::new("Vocoder model was unloaded before opening the note group");
                open.progress.failed(&error.to_string());
                let _ = open.reply.send(Reply::Opened(Err(error)));
                dead_streams.insert(open.id, "Vocoder model was unloaded".into());
                return;
            };
            state.begin_job(open.id, open.cancellation.clone());
            open.progress.phase("Preparing vocoder");
            let result = template.open_stream(
                open.effects,
                open.compatible_dispatch,
                open.native_dds,
                open.seeds,
            );
            state.end_job();
            match result {
                Ok(entry) => {
                    streams.insert(open.id, entry);
                    open.progress.phase("Waiting for acoustic frames");
                    let _ = open.reply.send(Reply::Opened(Ok(())));
                }
                Err(error) => {
                    let message = error.to_string();
                    open.progress.failed(&message);
                    dead_streams.insert(open.id, message);
                    let _ = open.reply.send(Reply::Opened(Err(error)));
                }
            }
        }
        Request::Submit(submit) => {
            if let Some(error) = dead_streams.get(&submit.id).cloned() {
                let _ = submit.reply.send(Reply::Output(Err(VoiceError::new(error))));
                return;
            }
            if let Some(error) = state.failure() {
                let _ = submit.reply.send(Reply::Output(Err(VoiceError::new(error))));
                return;
            }
            if !streams.contains_key(&submit.id) {
                let _ = submit.reply.send(Reply::Output(Err(VoiceError::new(
                    "Progressive vocoder stream is not open for this note group",
                ))));
                return;
            }
            let active_same = state
                .active
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .as_ref()
                .is_some_and(|active| active.pipeline == submit.id);
            if !active_same {
                submit.progress.phase("Queued for vocoder");
            }
            queue.push(
                submit.id,
                Job {
                    pipeline: submit.id,
                    input: submit.input,
                    zero_gru_weights: submit.zero_gru_weights,
                    cancellation: submit.cancellation,
                    progress: submit.progress,
                    reply: submit.reply,
                },
            );
        }
        Request::Close { id } => {
            queue.remove(id);
            streams.remove(&id);
            dead_streams.remove(&id);
        }
    }
}

fn process_job(
    job: Job,
    state: &ServiceState,
    streams: &mut HashMap<usize, StreamEntry>,
) -> bool {
    let Some(entry) = streams.get_mut(&job.pipeline) else {
        let _ = job.reply.send(Reply::Output(Err(VoiceError::new(
            "Progressive vocoder stream closed before processing",
        ))));
        return true;
    };
    let started = Instant::now();
    let _vocoder_profile = crate::synthesis::render_profile::stage("vocoder.batch");
    state.begin_job(job.pipeline, job.cancellation.clone());
    job.progress.phase("Generating vocoder PCM");
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        execution::render_scope(
            job.cancellation.clone(),
            job.zero_gru_weights,
            || {
                execution::checkpoint()?;
                entry.stream.process(
                    &job.input.physical,
                    job.input.controls.as_ref(),
                    job.input.natural_final,
                )
            },
        )
    }));
    state.end_job();
    let result = match outcome {
        Ok(result) => result,
        Err(panic) => {
            let detail = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("unknown panic");
            let message = state.fail(format!(
                "Progressive vocoder worker panicked while generating note group audio: {detail}"
            ));
            job.progress.failed(&message);
            let _ = job.reply.send(Reply::Output(Err(VoiceError::new(message))));
            streams.remove(&job.pipeline);
            return false;
        }
    };
    match result {
        Ok(pcm) => {
            let frames = job.input.physical.frames;
            let samples = pcm.primary.values.len();
            let elapsed_ms =
                started.elapsed().as_secs_f64() * 1000.0 + std::mem::take(&mut entry.setup_ms);
            job.progress.completed(frames, samples, job.input.natural_final);
            let _ = job.reply.send(Reply::Output(Ok(Output {
                sequence: job.input.sequence,
                pcm,
                natural_final: job.input.natural_final,
                elapsed_ms,
            })));
            true
        }
        Err(error) => {
            job.progress.failed(&error.to_string());
            let _ = job.reply.send(Reply::Output(Err(error)));
            streams.remove(&job.pipeline);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids<T>(items: impl IntoIterator<Item = T>) -> Vec<T> {
        items.into_iter().collect()
    }

    #[test]
    fn fair_queue_round_robins_one_batch_per_group() {
        let mut queue = FairQueue::default();
        queue.push(1, "a1");
        queue.push(1, "a2");
        queue.push(2, "b1");
        queue.push(2, "b2");
        queue.push(3, "c1");
        let order: Vec<_> = std::iter::from_fn(|| queue.pop()).map(|(_, item)| item).collect();
        assert_eq!(ids(order), ["a1", "b1", "c1", "a2", "b2"]);
        assert!(queue.is_empty());
    }

    #[test]
    fn fair_queue_new_group_waits_at_most_one_turn_of_an_existing_group() {
        let mut queue = FairQueue::default();
        queue.push(1, "a1");
        queue.push(1, "a2");
        queue.push(1, "a3");
        assert_eq!(queue.pop().map(|(_, item)| item), Some("a1"));
        queue.push(2, "b1");
        let order: Vec<_> = std::iter::from_fn(|| queue.pop()).map(|(_, item)| item).collect();
        // B gets its first batch after A's already-queued next turn, not after
        // A's whole pending batch chain.
        assert_eq!(ids(order), ["a2", "b1", "a3"]);
    }

    #[test]
    fn fair_queue_closed_group_drops_its_pending_batches() {
        let mut queue = FairQueue::default();
        queue.push(1, "a1");
        queue.push(2, "b1");
        queue.push(1, "a2");
        queue.remove(1);
        let order: Vec<_> = std::iter::from_fn(|| queue.pop()).map(|(_, item)| item).collect();
        assert_eq!(ids(order), ["b1"]);
    }
}
