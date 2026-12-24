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
mod tests {
    use super::*;

    fn driver(
        work_capacity: usize,
        admission_capacity: usize,
    ) -> (Driver, Receiver<Work>, Receiver<Control>) {
        let (work, receiver) = tokio_mpsc::channel(work_capacity);
        let (control, control_receiver) =
            tokio_mpsc::channel(control_capacity(admission_capacity).unwrap());
        let driver = Driver {
            work,
            control,
            admission: Arc::new(Semaphore::new(admission_capacity)),
            thread: thread::spawn(|| {}),
        };
        (driver, receiver, control_receiver)
    }

    #[test]
    fn control_capacity_reserves_cancel_retire_and_shutdown_for_every_admission() {
        let operations = 64;
        let capacity = control_capacity(operations).unwrap();
        let (sender, _receiver) = tokio_mpsc::channel(capacity);
        for operation in 0..operations as u64 {
            assert!(sender.try_send(Control::Cancel(operation)).is_ok());
        }
        for operation in 0..operations as u64 {
            assert!(sender.try_send(Control::Retire(operation)).is_ok());
        }
        assert!(sender.try_send(Control::Shutdown).is_ok());
        assert!(matches!(
            sender.try_send(Control::Shutdown),
            Err(tokio_mpsc::error::TrySendError::Full(Control::Shutdown))
        ));
        assert_eq!(capacity, operations * 2 + 1);
        assert!(control_capacity(usize::MAX).is_err());
    }

    #[test]
    fn operation_state_coalesces_cancel_and_orders_retirement_before_shutdown() {
        let owner = super::super::sink_create().expect("create owner");
        let sink = super::super::owner_handle(owner).expect("owner sink");
        let group = super::super::group_create(&sink).expect("create group");
        let operation =
            super::super::operation_register(&sink, group, 0, 1).expect("register operation");
        assert_eq!(
            super::super::operation_poll_or_register(&sink, operation),
            super::super::STATUS_POLL_PENDING
        );
        lock_sink(&sink)
            .operations
            .get_mut(&operation)
            .expect("operation remains registered")
            .tokio_timer_started = true;

        let (driver, _work_receiver, mut control_receiver) = driver(1, 1);
        assert!(
            drivers()
                .lock()
                .unwrap()
                .insert(sink.incarnation, driver)
                .is_none()
        );
        assert_eq!(
            super::super::operation_cancel(&sink, operation),
            STATUS_CANCEL_WON
        );
        assert_eq!(cancel(&sink, operation), STATUS_OK);
        assert_eq!(cancel(&sink, operation), STATUS_DUPLICATE);
        assert!(matches!(control_receiver.try_recv(), Ok(Control::Cancel(id)) if id == operation));

        assert_eq!(notify(&sink, operation, 3), STATUS_OK);
        assert_eq!(super::super::next_event(&sink), operation);
        assert_eq!(
            super::super::take_event(&sink, operation),
            super::super::EVENT_CANCELLED
        );
        assert_eq!(super::super::operation_retire(&sink, operation), STATUS_OK);
        assert_eq!(retire(&sink, operation), STATUS_OK);
        assert!(matches!(control_receiver.try_recv(), Ok(Control::Retire(id)) if id == operation));
        assert_eq!(super::super::group_destroy(&sink, group), STATUS_OK);
        assert_eq!(shutdown(sink.incarnation), STATUS_OK);
        assert!(matches!(control_receiver.try_recv(), Ok(Control::Shutdown)));
        assert_eq!(super::super::sink_close(owner, &sink), STATUS_OK);
    }

    #[test]
    fn owner_close_waits_for_cancel_ack_and_operation_retirement() {
        let owner = super::super::sink_create().expect("create owner");
        let sink = super::super::owner_handle(owner).expect("owner sink");
        let group = super::super::group_create(&sink).expect("create group");
        let operation =
            super::super::operation_register(&sink, group, 0, 1).expect("register operation");
        assert_eq!(
            super::super::operation_poll_or_register(&sink, operation),
            super::super::STATUS_POLL_PENDING
        );
        assert_eq!(start(&sink, operation, 5_000), STATUS_OK);
        assert_eq!(super::super::sink_close(owner, &sink), STATUS_FAILED);
        assert!(drivers().lock().unwrap().contains_key(&sink.incarnation));

        assert_eq!(
            super::super::operation_cancel(&sink, operation),
            STATUS_CANCEL_WON
        );
        assert_eq!(cancel(&sink, operation), STATUS_OK);
        assert_eq!(super::super::next_event(&sink), operation);
        assert_eq!(
            super::super::take_event(&sink, operation),
            super::super::EVENT_CANCELLED
        );
        assert_eq!(super::super::operation_retire(&sink, operation), STATUS_OK);
        assert_eq!(retire(&sink, operation), STATUS_OK);
        assert_eq!(super::super::group_destroy(&sink, group), STATUS_OK);
        assert_eq!(super::super::sink_close(owner, &sink), STATUS_OK);
        assert!(!drivers().lock().unwrap().contains_key(&sink.incarnation));
    }

    #[test]
    fn rejected_start_releases_admission_and_never_enters_the_work_queue() {
        let (driver, mut receiver, _) = driver(1, 2);
        let first_permit = driver
            .admission
            .clone()
            .try_acquire_owned()
            .expect("first operation admission");
        assert!(
            driver
                .work
                .try_send(Work::Start {
                    operation: 1,
                    delay_ms: 0,
                    permit: AdmissionPermit {
                        _permit: first_permit,
                    },
                })
                .is_ok()
        );

        assert_eq!(enqueue_start(&driver, 2, 1), STATUS_SATURATED);
        assert_eq!(driver.admission.available_permits(), 1);
        assert_eq!(receiver.len(), 1);
        drop(receiver.try_recv().expect("remove the first queued start"));
        assert_eq!(enqueue_start(&driver, 2, 1), STATUS_OK);
        assert_eq!(receiver.len(), 1);
    }

    #[test]
    fn start_queue_saturation_rolls_back_provisional_operation_state() {
        let owner = super::super::sink_create().expect("create owner");
        let sink = super::super::owner_handle(owner).expect("owner sink");
        let group = super::super::group_create(&sink).expect("create group");
        let operation =
            super::super::operation_register(&sink, group, 0, 1).expect("register operation");
        assert_eq!(
            super::super::operation_poll_or_register(&sink, operation),
            super::super::STATUS_POLL_PENDING
        );

        let (driver, mut work_receiver, control_receiver) = driver(1, 1);
        let unrelated_admission = Arc::new(Semaphore::new(1));
        driver
            .work
            .try_send(Work::Start {
                operation: u64::MAX,
                delay_ms: 0,
                permit: AdmissionPermit {
                    _permit: unrelated_admission
                        .clone()
                        .try_acquire_owned()
                        .expect("hold work queue slot"),
                },
            })
            .expect("fill work queue");
        assert!(
            drivers()
                .lock()
                .unwrap()
                .insert(sink.incarnation, driver)
                .is_none()
        );

        assert_eq!(start(&sink, operation, 1), STATUS_SATURATED);
        assert!(
            !lock_sink(&sink)
                .operations
                .get(&operation)
                .expect("rejected operation remains owner-managed")
                .tokio_timer_started
        );
        let driver = drivers()
            .lock()
            .unwrap()
            .remove(&sink.incarnation)
            .expect("remove fake driver");
        assert_eq!(driver.admission.available_permits(), 1);
        assert_eq!(work_receiver.len(), 1);
        let Driver {
            work,
            control,
            thread,
            ..
        } = driver;
        drop(work);
        drop(control);
        drop(work_receiver.try_recv().expect("discard unrelated start"));
        drop(control_receiver);
        assert!(thread.join().is_ok());
        assert_eq!(unrelated_admission.available_permits(), 1);

        assert_eq!(
            super::super::operation_cancel(&sink, operation),
            STATUS_CANCEL_WON
        );
        assert_eq!(notify(&sink, operation, 3), STATUS_OK);
        assert_eq!(super::super::next_event(&sink), operation);
        assert_eq!(
            super::super::take_event(&sink, operation),
            super::super::EVENT_CANCELLED
        );
        assert_eq!(super::super::operation_retire(&sink, operation), STATUS_OK);
        assert_eq!(super::super::group_destroy(&sink, group), STATUS_OK);
        assert_eq!(super::super::sink_close(owner, &sink), STATUS_OK);
    }

    #[test]
    fn admission_saturation_never_registers_or_queues_a_start() {
        let (driver, receiver, _) = driver(2, 1);
        let permit = driver
            .admission
            .clone()
            .try_acquire_owned()
            .expect("occupy sole admission");
        assert_eq!(enqueue_start(&driver, 2, 1), STATUS_SATURATED);
        assert!(receiver.is_empty());
        drop(permit);
        assert_eq!(driver.admission.available_permits(), 1);
        assert_eq!(enqueue_start(&driver, 2, 1), STATUS_OK);
        assert_eq!(receiver.len(), 1);
    }

    #[test]
    fn cancellation_after_task_join_is_acknowledged_instead_of_waiting_for_a_start() {
        let owner = super::super::sink_create().expect("create owner");
        let sink = super::super::owner_handle(owner).expect("owner sink");
        let group = super::super::group_create(&sink).expect("create group");
        let operation =
            super::super::operation_register(&sink, group, 0, 1).expect("register operation");
        assert_eq!(
            super::super::operation_poll_or_register(&sink, operation),
            super::super::STATUS_POLL_PENDING
        );
        assert_eq!(
            super::super::operation_cancel(&sink, operation),
            STATUS_CANCEL_WON
        );

        // A joined task has no AbortHandle, but remains a started operation until Retire.
        let mut state = TaskState::new();
        state.started.insert(operation);
        process_cancel(&Arc::downgrade(&sink), operation, &mut state);

        assert!(state.cancel_requests.is_empty());
        assert_eq!(super::super::next_event(&sink), operation);
        assert_eq!(
            super::super::take_event(&sink, operation),
            super::super::EVENT_CANCELLED
        );
        assert_eq!(super::super::operation_retire(&sink, operation), STATUS_OK);
        assert_eq!(super::super::group_destroy(&sink, group), STATUS_OK);
        assert_eq!(super::super::sink_close(owner, &sink), STATUS_OK);
    }

    #[test]
    fn panicking_task_reports_failure_and_drops_its_admission_on_dispatch_cleanup() {
        let runtime = Builder::new_current_thread().enable_time().build().unwrap();
        let mut state = TaskState::new();
        let handle = runtime.block_on(async {
            state
                .tasks
                .spawn(async { panic!("injected Tokio provider task panic") })
        });
        let task_id = handle.id();
        let operation = 41;
        state.task_handles.insert(operation, handle);
        state.task_operations.insert(task_id, operation);
        let admission = Arc::new(Semaphore::new(1));
        let permit = admission.clone().try_acquire_owned().unwrap();
        state
            .permits
            .insert(operation, AdmissionPermit { _permit: permit });
        state.started.insert(operation);
        let joined = runtime.block_on(state.tasks.join_next_with_id()).unwrap();
        assert!(!process_join(joined, &Weak::new(), &mut state));
        assert!(state.task_handles.is_empty());
        drop(state);
        assert_eq!(admission.available_permits(), 1);
    }

    #[test]
    fn control_lane_rejects_over_capacity_without_blocking_or_losing_existing_controls() {
        let capacity = control_capacity(2).unwrap();
        let (sender, mut receiver) = tokio_mpsc::channel(capacity);
        for operation in 0..2 {
            assert!(sender.try_send(Control::Cancel(operation)).is_ok());
            assert!(sender.try_send(Control::Retire(operation)).is_ok());
        }
        assert!(sender.try_send(Control::Shutdown).is_ok());
        assert!(matches!(
            sender.try_send(Control::Shutdown),
            Err(tokio_mpsc::error::TrySendError::Full(Control::Shutdown))
        ));
        assert!(matches!(receiver.try_recv(), Ok(Control::Cancel(0))));
        assert!(sender.try_send(Control::Shutdown).is_ok());
        assert_eq!(receiver.len(), capacity);
    }

    #[test]
    fn admitted_operations_fill_control_lane_and_shutdown_uses_reserved_slot() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let owner = super::super::sink_create().expect("create owner");
        let sink = super::super::owner_handle(owner).expect("owner sink");
        let group = super::super::group_create(&sink).expect("create group");
        let capacity = 4;
        let admission = Arc::new(Semaphore::new(capacity));
        let (work, _work_receiver) = tokio_mpsc::channel(capacity);
        let (control, mut control_receiver) =
            tokio_mpsc::channel(control_capacity(capacity).unwrap());
        let commands_processed = Arc::new(AtomicUsize::new(0));
        let processed = Arc::clone(&commands_processed);
        let (start_tx, start_rx) = mpsc::sync_channel(1);
        let thread = thread::spawn(move || {
            let _ = start_rx.recv();
            while control_receiver.blocking_recv().is_some() {
                processed.fetch_add(1, Ordering::Relaxed);
            }
        });
        let driver = Driver {
            work,
            control,
            admission: Arc::clone(&admission),
            thread,
        };
        assert!(
            drivers()
                .lock()
                .unwrap()
                .insert(sink.incarnation, driver)
                .is_none()
        );
        let mut admission_permits = Vec::with_capacity(capacity);
        for slot in 0..capacity {
            admission_permits.push(AdmissionPermit {
                _permit: admission
                    .clone()
                    .try_acquire_owned()
                    .expect("admit operation"),
            });
            let operation = super::super::operation_register(&sink, group, slot as u32, 1)
                .expect("register admitted operation");
            lock_sink(&sink)
                .operations
                .get_mut(&operation)
                .expect("operation remains registered")
                .tokio_timer_started = true;
            assert_eq!(
                super::super::operation_cancel(&sink, operation),
                STATUS_CANCEL_WON
            );
            assert_eq!(cancel(&sink, operation), STATUS_OK);
            assert_eq!(notify(&sink, operation, 3), STATUS_OK);
            assert_eq!(super::super::next_event(&sink), operation);
            assert_eq!(
                super::super::take_event(&sink, operation),
                super::super::EVENT_CANCELLED
            );
            assert_eq!(super::super::operation_retire(&sink, operation), STATUS_OK);
            assert_eq!(retire(&sink, operation), STATUS_OK);
        }
        assert_eq!(admission.available_permits(), 0);

        {
            let active = drivers().lock().unwrap();
            let driver = active
                .get(&sink.incarnation)
                .expect("driver remains active");
            assert_eq!(driver.control.capacity(), 1);
            assert!(send_control(driver, Control::Shutdown, 3).is_ok());
            assert_eq!(driver.control.capacity(), 0);
        }
        start_tx.send(()).expect("release control receiver");
        let driver = drivers()
            .lock()
            .unwrap()
            .remove(&sink.incarnation)
            .expect("remove stopped test driver");
        let Driver {
            work,
            control,
            thread,
            ..
        } = driver;
        drop(work);
        drop(control);
        assert!(thread.join().is_ok());
        assert_eq!(commands_processed.load(Ordering::Relaxed), capacity * 2 + 1);
        assert_eq!(admission_permits.len(), capacity);
        drop(admission_permits);
        assert_eq!(admission.available_permits(), capacity);
        assert_eq!(super::super::group_destroy(&sink, group), STATUS_OK);
        assert_eq!(super::super::sink_close(owner, &sink), STATUS_OK);
    }

    #[test]
    fn full_control_lane_falls_back_to_sender_close_and_joins_driver() {
        let incarnation = u64::MAX - 91;
        let (work, work_receiver) = tokio_mpsc::channel(1);
        let (control, mut control_receiver) = tokio_mpsc::channel(1);
        control.try_send(Control::Cancel(1)).unwrap();
        let thread = thread::spawn(|| {});
        let driver = Driver {
            work,
            control,
            admission: Arc::new(Semaphore::new(1)),
            thread,
        };
        assert!(
            drivers()
                .lock()
                .unwrap()
                .insert(incarnation, driver)
                .is_none()
        );
        assert_eq!(shutdown(incarnation), STATUS_OK);
        assert!(!drivers().lock().unwrap().contains_key(&incarnation));
        assert!(work_receiver.is_closed());
        assert!(matches!(
            control_receiver.try_recv(),
            Ok(Control::Cancel(1))
        ));
        assert!(matches!(
            control_receiver.try_recv(),
            Err(tokio_mpsc::error::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn cancellation_ratios_acknowledge_once_and_release_all_admission() {
        for (operations, cancel_count) in [(100usize, 10usize), (100, 50), (100, 100)] {
            let owner = super::super::sink_create().expect("create sink");
            let sink = super::super::owner_handle(owner).expect("owner handle");
            let group = super::super::group_create(&sink).expect("create group");
            let mut cookies = Vec::with_capacity(operations);
            for slot in 0..operations {
                let cookie = super::super::operation_register(&sink, group, slot as u32, 1)
                    .expect("register operation");
                assert_eq!(
                    super::super::operation_poll_or_register(&sink, cookie),
                    super::super::STATUS_POLL_PENDING
                );
                assert_eq!(
                    start(&sink, cookie, if slot < cancel_count { 5_000 } else { 1 }),
                    STATUS_OK
                );
                cookies.push(cookie);
            }
            for cookie in cookies.iter().take(cancel_count) {
                assert_eq!(
                    super::super::operation_cancel(&sink, *cookie),
                    STATUS_CANCEL_WON
                );
                assert_eq!(cancel(&sink, *cookie), STATUS_OK);
                assert_eq!(cancel(&sink, *cookie), STATUS_DUPLICATE);
            }

            let mut terminal = HashSet::new();
            while terminal.len() != operations {
                let cookie = super::super::next_event(&sink);
                assert!(cookies.contains(&cookie));
                let flags = super::super::take_event(&sink, cookie);
                if flags & super::super::EVENT_READY != 0 {
                    assert_eq!(notify(&sink, cookie, 2), STATUS_OK);
                }
                if flags & (super::super::EVENT_CANCELLED | super::super::EVENT_COMPLETE) != 0 {
                    assert_ne!(
                        flags & super::super::EVENT_CANCELLED,
                        flags & super::super::EVENT_COMPLETE
                    );
                    assert!(terminal.insert(cookie));
                }
                assert!(terminal.len() <= operations);
            }

            for cookie in cookies {
                if super::super::operation_cancel(&sink, cookie)
                    == super::super::STATUS_ALREADY_CANCELLED
                {
                    assert_eq!(cancel(&sink, cookie), STATUS_DUPLICATE);
                }
                assert_eq!(super::super::operation_retire(&sink, cookie), STATUS_OK);
                assert_eq!(retire(&sink, cookie), STATUS_OK);
            }
            assert_eq!(super::super::group_destroy(&sink, group), STATUS_OK);
            assert_eq!(shutdown(sink.incarnation), STATUS_OK);
            assert_eq!(super::super::sink_close(owner, &sink), STATUS_OK);
            assert!(!drivers().lock().unwrap().contains_key(&sink.incarnation));
        }
    }
}
