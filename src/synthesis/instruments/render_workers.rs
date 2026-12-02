use std::sync::{Arc, Mutex, OnceLock, mpsc};

type Task = Box<dyn FnOnce() + Send + 'static>;

pub(super) fn count() -> usize {
    std::thread::available_parallelism().map_or(1, |threads| (threads.get() / 8).clamp(1, 3))
}

/// Render contexts move between work units; the operating-system workers stay alive.
pub(super) fn spawn(task: impl FnOnce() + Send + 'static) {
    static QUEUE: OnceLock<mpsc::Sender<Task>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<Task>();
        let receiver = Arc::new(Mutex::new(receiver));
        for index in 0..count() {
            let receiver = receiver.clone();
            std::thread::Builder::new()
                .name(format!("instrument-render-{index}"))
                .spawn(move || {
                    loop {
                        let task = match receiver
                            .lock()
                            .expect("Instrument worker queue poisoned")
                            .recv()
                        {
                            Ok(task) => task,
                            Err(_) => break,
                        };
                        // A failed job disconnects its own result channel, while the worker remains usable.
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
                    }
                })
                .expect("Cannot create instrument render worker");
        }
        sender
    });
    queue
        .send(Box::new(task))
        .expect("Instrument render workers stopped");
}
