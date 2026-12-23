use super::{
    STATUS_CANCEL_WON, STATUS_CLOSED, STATUS_COMPLETE_WON, STATUS_DUPLICATE, STATUS_FAILED,
    STATUS_OK, STATUS_STALE, WakeSink, fail_sink, lock_sink, notify,
};
use std::collections::{HashMap, hash_map::Entry};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle as TokioJoinHandle;

enum Command {
    Start { operation: u64, delay_ms: u64 },
    Cancel(u64),
    Finished(u64),
    Shutdown,
}

struct Driver {
    commands: UnboundedSender<Command>,
    thread: JoinHandle<()>,
}

static DRIVERS: OnceLock<Mutex<HashMap<u64, Driver>>> = OnceLock::new();

fn drivers() -> &'static Mutex<HashMap<u64, Driver>> {
    DRIVERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_drivers() -> std::sync::MutexGuard<'static, HashMap<u64, Driver>> {
    drivers()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn build_driver(sink: &Arc<WakeSink>) -> Result<Driver, ()> {
    let (commands, receiver) = unbounded_channel();
    let weak_sink = Arc::downgrade(sink);
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let worker_commands = commands.clone();
    let thread = thread::Builder::new()
        .name("ashe-tokio-current-thread".into())
        .spawn(move || run_driver(weak_sink, worker_commands, receiver, ready_tx))
        .map_err(|_| ())?;
    ready_rx.recv().map_err(|_| ())??;
    Ok(Driver { commands, thread })
}

fn run_driver(
    sink: Weak<WakeSink>,
    commands: UnboundedSender<Command>,
    receiver: UnboundedReceiver<Command>,
    ready: SyncSender<Result<(), ()>>,
) {
    let runtime = match catch_unwind(AssertUnwindSafe(|| {
        Builder::new_current_thread().enable_time().build()
    })) {
        Ok(Ok(runtime)) => runtime,
        _ => {
            let _ = ready.send(Err(()));
            return;
        }
    };
    if ready.send(Ok(())).is_err() {
        return;
    }
    if catch_unwind(AssertUnwindSafe(|| {
        runtime.block_on(dispatch(sink.clone(), commands, receiver));
    }))
    .is_err()
        && let Some(sink) = sink.upgrade()
    {
        fail_sink(&sink);
    }
}

async fn dispatch(
    sink: Weak<WakeSink>,
    commands: UnboundedSender<Command>,
    mut receiver: UnboundedReceiver<Command>,
) {
    let mut tasks: HashMap<u64, TokioJoinHandle<()>> = HashMap::new();
    while let Some(command) = receiver.recv().await {
        match command {
            Command::Start {
                operation,
                delay_ms,
            } => {
                if tasks.contains_key(&operation) {
                    continue;
                }
                let task_sink = sink.clone();
                let task_commands = commands.clone();
                let task = tokio::spawn(async move {
                    let _completion = TaskCompletion {
                        sink: task_sink.clone(),
                        commands: task_commands,
                        operation,
                    };
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    if let Some(sink) = task_sink.upgrade() {
                        let status = notify(&sink, operation, 1);
                        if !matches!(status, STATUS_OK | STATUS_DUPLICATE | STATUS_CANCEL_WON) {
                            fail_sink(&sink);
                        }
                    }
                });
                tasks.insert(operation, task);
            }
            Command::Cancel(operation) => {
                let panicked = if let Some(task) = tasks.remove(&operation) {
                    task.abort();
                    task.await.is_err_and(|error| error.is_panic())
                } else {
                    false
                };
                if panicked && let Some(sink) = sink.upgrade() {
                    fail_sink(&sink);
                    continue;
                }
                if let Some(sink) = sink.upgrade() {
                    let status = notify(&sink, operation, 3);
                    if !matches!(
                        status,
                        STATUS_OK
                            | STATUS_DUPLICATE
                            | STATUS_CLOSED
                            | STATUS_STALE
                            | STATUS_COMPLETE_WON
                    ) {
                        fail_sink(&sink);
                    }
                }
            }
            Command::Finished(operation) => {
                let panicked = if let Some(task) = tasks.remove(&operation) {
                    task.await.is_err_and(|error| error.is_panic())
                } else {
                    false
                };
                if panicked {
                    if let Some(sink) = sink.upgrade() {
                        fail_sink(&sink);
                    }
                    break;
                }
            }
            Command::Shutdown => break,
        }
    }
    for (_, task) in tasks {
        task.abort();
        let _ = task.await;
    }
}

struct TaskCompletion {
    sink: Weak<WakeSink>,
    commands: UnboundedSender<Command>,
    operation: u64,
}

impl Drop for TaskCompletion {
    fn drop(&mut self) {
        if thread::panicking()
            && let Some(sink) = self.sink.upgrade()
        {
            fail_sink(&sink);
        }
        let _ = self.commands.send(Command::Finished(self.operation));
    }
}

pub(super) fn start(sink: &Arc<WakeSink>, operation: u64, delay_ms: u64) -> i32 {
    {
        let mut state = lock_sink(sink);
        if state.failed {
            return STATUS_FAILED;
        }
        if state.closed {
            return STATUS_CLOSED;
        }
        let Some(entry) = state.operations.get_mut(&operation) else {
            return STATUS_STALE;
        };
        if entry.terminal != super::Terminal::Pending {
            return STATUS_FAILED;
        }
        if entry.tokio_timer_started {
            return 1;
        }
        entry.tokio_timer_started = true;
    }

    let mut active = lock_drivers();
    if let Entry::Vacant(entry) = active.entry(sink.incarnation) {
        match build_driver(sink) {
            Ok(driver) => {
                entry.insert(driver);
            }
            Err(()) => {
                fail_sink(sink);
                return STATUS_FAILED;
            }
        }
    }
    let Some(driver) = active.get(&sink.incarnation) else {
        fail_sink(sink);
        return STATUS_FAILED;
    };
    if driver
        .commands
        .send(Command::Start {
            operation,
            delay_ms,
        })
        .is_err()
    {
        fail_sink(sink);
        return STATUS_FAILED;
    }
    STATUS_OK
}

pub(super) fn cancel(sink: &Arc<WakeSink>, operation: u64) -> i32 {
    let active = lock_drivers();
    let Some(driver) = active.get(&sink.incarnation) else {
        return STATUS_STALE;
    };
    if driver.commands.send(Command::Cancel(operation)).is_ok() {
        STATUS_OK
    } else {
        fail_sink(sink);
        STATUS_FAILED
    }
}

pub(super) fn shutdown(incarnation: u64) -> i32 {
    let Some(driver) = lock_drivers().remove(&incarnation) else {
        return STATUS_OK;
    };
    let _ = driver.commands.send(Command::Shutdown);
    if driver.thread.join().is_ok() {
        STATUS_OK
    } else {
        STATUS_FAILED
    }
}
