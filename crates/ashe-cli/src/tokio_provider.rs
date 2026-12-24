use super::{
    STATUS_CANCEL_WON, STATUS_CLOSED, STATUS_COMPLETE_WON, STATUS_DUPLICATE, STATUS_FAILED,
    STATUS_OK, STATUS_SATURATED, STATUS_STALE, WakeSink, fail_sink, lock_sink, notify,
};
use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::runtime::Builder;
use tokio::sync::mpsc::{self as tokio_mpsc, Receiver, Sender};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::{AbortHandle, Id as TaskId, JoinSet};

const DEFAULT_OPERATION_CAPACITY: usize = 16_384;

fn control_capacity(operation_capacity: usize) -> Result<usize, ()> {
    operation_capacity
        .checked_mul(2)
        .and_then(|capacity| capacity.checked_add(1))
        .ok_or(())
}

enum Work {
    Start {
        operation: u64,
        delay_ms: u64,
        permit: AdmissionPermit,
    },
}

enum Control {
    Cancel(u64),
    Retire(u64),
    Shutdown,
}

struct TaskState {
    tasks: JoinSet<()>,
    task_handles: HashMap<u64, AbortHandle>,
    task_operations: HashMap<TaskId, u64>,
    permits: HashMap<u64, AdmissionPermit>,
    started: HashSet<u64>,
    cancel_requests: HashSet<u64>,
    retire_after_join: HashSet<u64>,
}

impl TaskState {
    fn new() -> Self {
        Self {
            tasks: JoinSet::new(),
            task_handles: HashMap::new(),
            task_operations: HashMap::new(),
            permits: HashMap::new(),
            started: HashSet::new(),
            cancel_requests: HashSet::new(),
            retire_after_join: HashSet::new(),
        }
    }
}

struct Driver {
    work: Sender<Work>,
    control: Sender<Control>,
    admission: Arc<Semaphore>,
    thread: JoinHandle<()>,
}

struct AdmissionPermit {
    _permit: OwnedSemaphorePermit,
}

impl Drop for AdmissionPermit {
    fn drop(&mut self) {
        #[cfg(io2_bench_instrumentation)]
        super::io2_metrics::provider_operation_removed();
    }
}

static DRIVERS: OnceLock<Mutex<HashMap<u64, Driver>>> = OnceLock::new();

fn drivers() -> &'static Mutex<HashMap<u64, Driver>> {
    DRIVERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_drivers() -> std::sync::MutexGuard<'static, HashMap<u64, Driver>> {
    #[cfg(io2_bench_instrumentation)]
    let started = std::time::Instant::now();
    let guard = drivers()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    #[cfg(io2_bench_instrumentation)]
    {
        let elapsed = started.elapsed().as_nanos() as u64;
        super::io2_metrics::mutex_wait(elapsed);
        super::io2_metrics::provider_registry_mutex_wait(elapsed);
    }
    guard
}

fn operation_capacity() -> Result<usize, ()> {
    #[cfg(io2_bench_instrumentation)]
    if let Some(value) = std::env::var_os("ASHE_IO2_OPERATION_CAPACITY") {
        let capacity = value.to_str().ok_or(())?.parse::<usize>().map_err(|_| ())?;
        if matches!(capacity, 64 | 256 | 1_024 | 4_096 | 16_384) {
            return Ok(capacity);
        }
        return Err(());
    }
    Ok(DEFAULT_OPERATION_CAPACITY)
}

fn build_driver(sink: &Arc<WakeSink>) -> Result<Driver, ()> {
    #[cfg(io2_bench_instrumentation)]
    let started = std::time::Instant::now();
    let capacity = operation_capacity()?;
    let control_capacity = control_capacity(capacity)?;
    #[cfg(io2_bench_instrumentation)]
    super::io2_metrics::provider_capacities(capacity, capacity, control_capacity);
    let admission = Arc::new(Semaphore::new(capacity));
    let (work, work_receiver) = tokio_mpsc::channel(capacity);
    let (control, control_receiver) = tokio_mpsc::channel(control_capacity);
    let weak_sink = Arc::downgrade(sink);
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let thread = thread::Builder::new()
        .name("ashe-tokio-current-thread".into())
        .spawn(move || run_driver(weak_sink, work_receiver, control_receiver, ready_tx))
        .map_err(|_| ())?;
    match ready_rx.recv() {
        Ok(Ok(())) => {}
        Ok(Err(())) | Err(_) => {
            let _ = thread.join();
            return Err(());
        }
    }
    #[cfg(io2_bench_instrumentation)]
    super::io2_metrics::driver_startup(started.elapsed().as_nanos() as u64);
    Ok(Driver {
        work,
        control,
        admission,
        thread,
    })
}

fn run_driver(
    sink: Weak<WakeSink>,
    work: Receiver<Work>,
    control: Receiver<Control>,
    ready: SyncSender<Result<(), ()>>,
) {
    #[cfg(io2_bench_instrumentation)]
    super::io2_metrics::thread_started();
    #[cfg(io2_bench_instrumentation)]
    let runtime_started = std::time::Instant::now();
    let runtime = match catch_unwind(AssertUnwindSafe(|| {
        Builder::new_current_thread().enable_time().build()
    })) {
        Ok(Ok(runtime)) => runtime,
        _ => {
            let _ = ready.send(Err(()));
            #[cfg(io2_bench_instrumentation)]
            super::io2_metrics::thread_finished();
            return;
        }
    };
    #[cfg(io2_bench_instrumentation)]
    super::io2_metrics::runtime_created(runtime_started.elapsed().as_nanos() as u64);
    if ready.send(Ok(())).is_err() {
        #[cfg(io2_bench_instrumentation)]
        let started = std::time::Instant::now();
        drop(runtime);
        #[cfg(io2_bench_instrumentation)]
        {
            super::io2_metrics::runtime_dropped(started.elapsed().as_nanos() as u64);
            super::io2_metrics::thread_finished();
        }
        return;
    }
    if catch_unwind(AssertUnwindSafe(|| {
        runtime.block_on(dispatch(sink.clone(), work, control));
    }))
    .is_err()
        && let Some(sink) = sink.upgrade()
    {
        fail_sink(&sink);
    }
    #[cfg(io2_bench_instrumentation)]
    let started = std::time::Instant::now();
    drop(runtime);
    #[cfg(io2_bench_instrumentation)]
    {
        super::io2_metrics::runtime_dropped(started.elapsed().as_nanos() as u64);
        super::io2_metrics::thread_finished();
    }
}

async fn dispatch(sink: Weak<WakeSink>, mut work: Receiver<Work>, mut control: Receiver<Control>) {
    let mut state = TaskState::new();
    let mut shutting_down = false;

    loop {
        if shutting_down && state.permits.is_empty() && state.tasks.is_empty() {
            break;
        }
        tokio::select! {
            // The bounded control queue must drain before more work can be admitted.
            biased;
            Some(command) = control.recv() => {
                #[cfg(io2_bench_instrumentation)]
                super::io2_metrics::control_dequeued(match &command {
                    Control::Cancel(_) => 1,
                    Control::Retire(_) => 2,
                    Control::Shutdown => 3,
                });
                match command {
                    Control::Cancel(operation) => {
                        process_cancel(&sink, operation, &mut state);
                    }
                    Control::Retire(operation) => {
                        if state.task_handles.contains_key(&operation) {
                            state.retire_after_join.insert(operation);
                        } else {
                            drop(state.permits.remove(&operation));
                            state.started.remove(&operation);
                            state.cancel_requests.remove(&operation);
                        }
                    }
                    Control::Shutdown => shutting_down = true,
                }
            }
            Some(command) = work.recv(), if !shutting_down => {
                #[cfg(io2_bench_instrumentation)]
                super::io2_metrics::work_dequeued();
                match command {
                    Work::Start { operation, delay_ms, permit } => {
                        if state.permits.insert(operation, permit).is_some() {
                            if let Some(sink) = sink.upgrade() { fail_sink(&sink); }
                            break;
                        }
                        if state.cancel_requests.remove(&operation) {
                            acknowledge_cancel(&sink, operation);
                            continue;
                        }
                        state.started.insert(operation);
                        let task_sink = sink.clone();
                        let task = state.tasks.spawn(async move {
                            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                            if let Some(sink) = task_sink.upgrade() {
                                let status = notify(&sink, operation, 1);
                                if !matches!(status, STATUS_OK | STATUS_DUPLICATE | STATUS_CANCEL_WON) {
                                    fail_sink(&sink);
                                }
                            }
                        });
                        state.task_operations.insert(task.id(), operation);
                        state.task_handles.insert(operation, task);
                    }
                }
            }
            Some(joined) = state.tasks.join_next_with_id(), if !state.tasks.is_empty() => {
                if !process_join(joined, &sink, &mut state) {
                    if let Some(sink) = sink.upgrade() { fail_sink(&sink); }
                    state.tasks.abort_all();
                    while state.tasks.join_next().await.is_some() {}
                    break;
                }
            }
            else => break,
        }
    }
    while let Ok(Work::Start {
        operation, permit, ..
    }) = work.try_recv()
    {
        #[cfg(io2_bench_instrumentation)]
        super::io2_metrics::work_dequeued();
        drop(permit);
        if state.cancel_requests.remove(&operation) {
            acknowledge_cancel(&sink, operation);
        } else if let Some(sink) = sink.upgrade() {
            fail_sink(&sink);
        }
    }
}

fn process_join(
    joined: Result<(TaskId, ()), tokio::task::JoinError>,
    sink: &Weak<WakeSink>,
    state: &mut TaskState,
) -> bool {
    let (task_id, panicked) = match joined {
        Ok((task_id, ())) => (task_id, false),
        Err(error) => (error.id(), error.is_panic()),
    };
    let Some(operation) = state.task_operations.remove(&task_id) else {
        return false;
    };
    state.task_handles.remove(&operation);
    if panicked {
        return false;
    }
    if state.retire_after_join.remove(&operation) {
        drop(state.permits.remove(&operation));
        state.started.remove(&operation);
    } else if state.cancel_requests.remove(&operation) {
        acknowledge_cancel(sink, operation);
    }
    true
}

fn process_cancel(sink: &Weak<WakeSink>, operation: u64, state: &mut TaskState) {
    if state.started.contains(&operation) {
        if let Some(task) = state.task_handles.get(&operation) {
            state.cancel_requests.insert(operation);
            task.abort();
        } else {
            // The task may have joined after notifying completion but before this command arrived.
            acknowledge_cancel(sink, operation);
        }
    } else {
        state.cancel_requests.insert(operation);
    }
}

fn acknowledge_cancel(sink: &Weak<WakeSink>, operation: u64) {
    if let Some(sink) = sink.upgrade() {
        let status = notify(&sink, operation, 3);
        if !matches!(
            status,
            STATUS_OK | STATUS_DUPLICATE | STATUS_CLOSED | STATUS_STALE | STATUS_COMPLETE_WON
        ) {
            fail_sink(&sink);
        }
    }
}

fn send_control(driver: &Driver, command: Control, kind: usize) -> Result<(), Control> {
    #[cfg(not(io2_bench_instrumentation))]
    let _ = kind;
    let permit = match driver.control.try_reserve() {
        Ok(permit) => permit,
        Err(_) => return Err(command),
    };
    #[cfg(io2_bench_instrumentation)]
    {
        super::io2_metrics::command_sent(kind);
        super::io2_metrics::control_queued();
    }
    permit.send(command);
    Ok(())
}

fn enqueue_start(driver: &Driver, operation: u64, delay_ms: u64) -> i32 {
    let permit = match Arc::clone(&driver.admission).try_acquire_owned() {
        Ok(permit) => {
            #[cfg(io2_bench_instrumentation)]
            super::io2_metrics::provider_operation_added();
            AdmissionPermit { _permit: permit }
        }
        Err(_) => {
            #[cfg(io2_bench_instrumentation)]
            super::io2_metrics::provider_operation_rejected();
            return STATUS_SATURATED;
        }
    };
    let queue_permit = match driver.work.try_reserve() {
        Ok(permit) => permit,
        Err(tokio_mpsc::error::TrySendError::Full(())) => {
            drop(permit);
            #[cfg(io2_bench_instrumentation)]
            super::io2_metrics::provider_operation_rejected();
            return STATUS_SATURATED;
        }
        Err(tokio_mpsc::error::TrySendError::Closed(())) => {
            drop(permit);
            return STATUS_CLOSED;
        }
    };
    #[cfg(io2_bench_instrumentation)]
    {
        super::io2_metrics::command_sent(0);
        super::io2_metrics::work_queued();
        super::io2_metrics::provider_operation_admitted();
    }
    queue_permit.send(Work::Start {
        operation,
        delay_ms,
        permit,
    });
    STATUS_OK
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
            return STATUS_DUPLICATE;
        }
        entry.tokio_timer_started = true;
    }

    let status = {
        let mut active = lock_drivers();
        let mut status = STATUS_OK;
        if let Entry::Vacant(entry) = active.entry(sink.incarnation) {
            match build_driver(sink) {
                Ok(driver) => {
                    entry.insert(driver);
                }
                Err(()) => status = STATUS_FAILED,
            }
        }
        if status == STATUS_OK {
            status = active
                .get(&sink.incarnation)
                .map_or(STATUS_FAILED, |driver| {
                    enqueue_start(driver, operation, delay_ms)
                });
        }
        status
    };
    if status != STATUS_OK {
        reset_start(sink, operation);
        if status == STATUS_FAILED {
            fail_sink(sink);
        }
    }
    status
}

fn reset_start(sink: &WakeSink, operation: u64) {
    let mut state = lock_sink(sink);
    if let Some(entry) = state.operations.get_mut(&operation) {
        entry.tokio_timer_started = false;
    }
}

pub(super) fn cancel(sink: &Arc<WakeSink>, operation: u64) -> i32 {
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
    if entry.terminal == super::Terminal::Complete {
        return STATUS_COMPLETE_WON;
    }
    if entry.terminal == super::Terminal::Cancelled || entry.tokio_cancel_queued {
        return STATUS_DUPLICATE;
    }
    if entry.terminal != super::Terminal::CancelRequested || !entry.tokio_timer_started {
        return STATUS_CLOSED;
    }
    entry.tokio_cancel_queued = true;
    let outcome = {
        let active = lock_drivers();
        match active.get(&sink.incarnation) {
            Some(driver) => match send_control(driver, Control::Cancel(operation), 1) {
                Ok(()) => return STATUS_OK,
                Err(_) => driver.control.is_closed(),
            },
            None => true,
        }
    };
    if let Some(entry) = state.operations.get_mut(&operation) {
        entry.tokio_cancel_queued = false;
    }
    if outcome {
        STATUS_CLOSED
    } else {
        #[cfg(io2_bench_instrumentation)]
        super::io2_metrics::provider_control_rejected();
        state.failed = true;
        sink.changed.notify_all();
        STATUS_FAILED
    }
}

pub(super) fn retire(sink: &WakeSink, operation: u64) -> i32 {
    let active = lock_drivers();
    let Some(driver) = active.get(&sink.incarnation) else {
        return STATUS_OK;
    };
    match send_control(driver, Control::Retire(operation), 2) {
        Ok(()) => STATUS_OK,
        Err(_) if driver.control.is_closed() => STATUS_CLOSED,
        Err(_) => {
            #[cfg(io2_bench_instrumentation)]
            super::io2_metrics::provider_control_rejected();
            STATUS_FAILED
        }
    }
}

pub(super) fn shutdown(incarnation: u64) -> i32 {
    #[cfg(io2_bench_instrumentation)]
    let started = std::time::Instant::now();
    let Some(driver) = lock_drivers().remove(&incarnation) else {
        return STATUS_OK;
    };
    let _ = send_control(&driver, Control::Shutdown, 3);
    // Close senders before joining so the fail-safe path cannot wait on a receiver.
    drop(driver.work);
    drop(driver.control);
    let joined = driver.thread.join().is_ok();
    let result = if joined { STATUS_OK } else { STATUS_FAILED };
    #[cfg(io2_bench_instrumentation)]
    super::io2_metrics::shutdown(started.elapsed().as_nanos() as u64);
    result
}

#[cfg(test)]
#[path = "tokio_provider_tests.rs"]
mod tests;
