use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

// Test-only metrics. This module is only compiled into the private bridge when
// ASHE_IO2_BENCH_INSTRUMENT=1 is set for the outer Cargo build.
static SENT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static PROCESSED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static QUEUE_CURRENT: AtomicU64 = AtomicU64::new(0);
static QUEUE_MAX: AtomicU64 = AtomicU64::new(0);
static WORK_QUEUE_CURRENT: AtomicU64 = AtomicU64::new(0);
static WORK_QUEUE_MAX: AtomicU64 = AtomicU64::new(0);
static CONTROL_QUEUE_CURRENT: AtomicU64 = AtomicU64::new(0);
static CONTROL_QUEUE_MAX: AtomicU64 = AtomicU64::new(0);
static ACTIVE_OPERATIONS: AtomicU64 = AtomicU64::new(0);
static ACTIVE_OPERATIONS_MAX: AtomicU64 = AtomicU64::new(0);
static PROVIDER_OPERATIONS: AtomicU64 = AtomicU64::new(0);
static PROVIDER_OPERATIONS_MAX: AtomicU64 = AtomicU64::new(0);
static PROVIDER_ADMITTED: AtomicU64 = AtomicU64::new(0);
static PROVIDER_REJECTED: AtomicU64 = AtomicU64::new(0);
static PROVIDER_BYTES: AtomicU64 = AtomicU64::new(0);
static PROVIDER_BYTES_MAX: AtomicU64 = AtomicU64::new(0);
static PROVIDER_CONTROL_REJECTED: AtomicU64 = AtomicU64::new(0);
static PROVIDER_OPERATION_CAPACITY: AtomicU64 = AtomicU64::new(0);
static PROVIDER_WORK_CAPACITY: AtomicU64 = AtomicU64::new(0);
static PROVIDER_CONTROL_CAPACITY: AtomicU64 = AtomicU64::new(0);
static PROVIDER_REGISTRY_MUTEX_WAIT_NS: AtomicU64 = AtomicU64::new(0);
static PROVIDER_REGISTRY_MUTEX_LOCKS: AtomicU64 = AtomicU64::new(0);
static WAKES: AtomicU64 = AtomicU64::new(0);
static DUPLICATE_WAKES: AtomicU64 = AtomicU64::new(0);
static DISCARDED_WAKES: AtomicU64 = AtomicU64::new(0);
static RUNTIMES_CREATED: AtomicU64 = AtomicU64::new(0);
static RUNTIMES_ACTIVE: AtomicU64 = AtomicU64::new(0);
static THREADS_CREATED: AtomicU64 = AtomicU64::new(0);
static THREADS_ACTIVE: AtomicU64 = AtomicU64::new(0);
static RUNTIME_CREATE_NS: AtomicU64 = AtomicU64::new(0);
static RUNTIME_DROP_NS: AtomicU64 = AtomicU64::new(0);
static MUTEX_WAIT_NS: AtomicU64 = AtomicU64::new(0);
static MUTEX_LOCKS: AtomicU64 = AtomicU64::new(0);
static OPERATION_ID_CHECKS: AtomicU64 = AtomicU64::new(0);
static GROUP_OPERATION_CHECKS: AtomicU64 = AtomicU64::new(0);
static REGISTER_NS: AtomicU64 = AtomicU64::new(0);
static RETIRE_NS: AtomicU64 = AtomicU64::new(0);
static WAKE_TO_DRAIN_NS: AtomicU64 = AtomicU64::new(0);
static WAKE_TO_DRAIN_COUNT: AtomicU64 = AtomicU64::new(0);
static SHUTDOWN_NS: AtomicU64 = AtomicU64::new(0);
static DRIVER_STARTUP_NS: AtomicU64 = AtomicU64::new(0);
static HANDLES_RELEASED: AtomicU64 = AtomicU64::new(0);
static WAKE_LATENCIES: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static RESUME_STARTS: LazyLock<Mutex<HashMap<(u64, u64), std::time::Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn add_max(maximum: &AtomicU64, value: u64) {
    maximum.fetch_max(value, Ordering::Relaxed);
}

pub(super) fn command_sent(kind: usize) {
    SENT[kind].fetch_add(1, Ordering::Relaxed);
    add_max(
        &QUEUE_MAX,
        QUEUE_CURRENT.fetch_add(1, Ordering::Relaxed) + 1,
    );
}

pub(super) fn command_processed(kind: usize) {
    QUEUE_CURRENT.fetch_sub(1, Ordering::Relaxed);
    PROCESSED[kind].fetch_add(1, Ordering::Relaxed);
}

pub(super) fn work_queued() {
    add_max(
        &WORK_QUEUE_MAX,
        WORK_QUEUE_CURRENT.fetch_add(1, Ordering::Relaxed) + 1,
    );
}

pub(super) fn work_dequeued() {
    WORK_QUEUE_CURRENT.fetch_sub(1, Ordering::Relaxed);
    command_processed(0);
}

pub(super) fn control_queued() {
    add_max(
        &CONTROL_QUEUE_MAX,
        CONTROL_QUEUE_CURRENT.fetch_add(1, Ordering::Relaxed) + 1,
    );
}

pub(super) fn control_dequeued(kind: usize) {
    CONTROL_QUEUE_CURRENT.fetch_sub(1, Ordering::Relaxed);
    command_processed(kind);
}

pub(super) fn provider_operation_added() {
    add_max(
        &PROVIDER_OPERATIONS_MAX,
        PROVIDER_OPERATIONS.fetch_add(1, Ordering::Relaxed) + 1,
    );
}

pub(super) fn provider_operation_removed() {
    PROVIDER_OPERATIONS.fetch_sub(1, Ordering::Relaxed);
}

pub(super) fn provider_operation_admitted() {
    PROVIDER_ADMITTED.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn provider_operation_rejected() {
    PROVIDER_REJECTED.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn provider_bytes_added(bytes: u64) {
    add_max(
        &PROVIDER_BYTES_MAX,
        PROVIDER_BYTES.fetch_add(bytes, Ordering::Relaxed) + bytes,
    );
}

pub(super) fn provider_bytes_removed(bytes: u64) {
    PROVIDER_BYTES.fetch_sub(bytes, Ordering::Relaxed);
}

pub(super) fn provider_control_rejected() {
    PROVIDER_CONTROL_REJECTED.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn provider_capacities(operations: usize, work: usize, control: usize) {
    PROVIDER_OPERATION_CAPACITY.fetch_max(operations as u64, Ordering::Relaxed);
    PROVIDER_WORK_CAPACITY.fetch_max(work as u64, Ordering::Relaxed);
    PROVIDER_CONTROL_CAPACITY.fetch_max(control as u64, Ordering::Relaxed);
}

pub(super) fn provider_registry_mutex_wait(elapsed_ns: u64) {
    PROVIDER_REGISTRY_MUTEX_LOCKS.fetch_add(1, Ordering::Relaxed);
    PROVIDER_REGISTRY_MUTEX_WAIT_NS.fetch_add(elapsed_ns, Ordering::Relaxed);
}

pub(super) fn operation_added() {
    add_max(
        &ACTIVE_OPERATIONS_MAX,
        ACTIVE_OPERATIONS.fetch_add(1, Ordering::Relaxed) + 1,
    );
}

pub(super) fn operation_removed() {
    ACTIVE_OPERATIONS.fetch_sub(1, Ordering::Relaxed);
}

pub(super) fn wake(status: i32) {
    WAKES.fetch_add(1, Ordering::Relaxed);
    if status == super::STATUS_DUPLICATE {
        DUPLICATE_WAKES.fetch_add(1, Ordering::Relaxed);
    } else if matches!(status, super::STATUS_STALE | super::STATUS_CLOSED) {
        DISCARDED_WAKES.fetch_add(1, Ordering::Relaxed);
    }
}

pub(super) fn runtime_created(elapsed_ns: u64) {
    RUNTIMES_CREATED.fetch_add(1, Ordering::Relaxed);
    RUNTIMES_ACTIVE.fetch_add(1, Ordering::Relaxed);
    RUNTIME_CREATE_NS.fetch_add(elapsed_ns, Ordering::Relaxed);
}

pub(super) fn runtime_dropped(elapsed_ns: u64) {
    RUNTIMES_ACTIVE.fetch_sub(1, Ordering::Relaxed);
    RUNTIME_DROP_NS.fetch_add(elapsed_ns, Ordering::Relaxed);
}

pub(super) fn thread_started() {
    THREADS_CREATED.fetch_add(1, Ordering::Relaxed);
    THREADS_ACTIVE.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn thread_finished() {
    THREADS_ACTIVE.fetch_sub(1, Ordering::Relaxed);
}

pub(super) fn mutex_wait(elapsed_ns: u64) {
    MUTEX_LOCKS.fetch_add(1, Ordering::Relaxed);
    MUTEX_WAIT_NS.fetch_add(elapsed_ns, Ordering::Relaxed);
}

pub(super) fn operation_id_checked() {
    OPERATION_ID_CHECKS.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn group_operation_checked() {
    GROUP_OPERATION_CHECKS.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn register_elapsed(elapsed_ns: u64) {
    REGISTER_NS.fetch_add(elapsed_ns, Ordering::Relaxed);
}

pub(super) fn retire_elapsed(elapsed_ns: u64) {
    RETIRE_NS.fetch_add(elapsed_ns, Ordering::Relaxed);
}

pub(super) fn wake_drained(incarnation: u64, operation: u64, started: std::time::Instant) {
    let elapsed_ns = started.elapsed().as_nanos() as u64;
    WAKE_TO_DRAIN_NS.fetch_add(elapsed_ns, Ordering::Relaxed);
    WAKE_TO_DRAIN_COUNT.fetch_add(1, Ordering::Relaxed);
    WAKE_LATENCIES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(elapsed_ns);
    RESUME_STARTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert((incarnation, operation), started);
}

pub(super) fn operation_retired(incarnation: u64, operation: u64, completed: bool) {
    if !completed {
        RESUME_STARTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&(incarnation, operation));
    }
}

pub(super) fn wake_resumed(incarnation: u64, operation: u64) -> Option<u64> {
    RESUME_STARTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&(incarnation, operation))
        .map(|started| started.elapsed().as_nanos() as u64)
}

pub(super) fn shutdown(elapsed_ns: u64) {
    SHUTDOWN_NS.fetch_add(elapsed_ns, Ordering::Relaxed);
}

pub(super) fn driver_startup(elapsed_ns: u64) {
    DRIVER_STARTUP_NS.fetch_add(elapsed_ns, Ordering::Relaxed);
}

pub(super) fn handle_released() {
    HANDLES_RELEASED.fetch_add(1, Ordering::Relaxed);
}

// Stable metric IDs are consumed by the benchmark's C fixture. Values are
// scalar so this private test interface does not expose Rust layouts over FFI.
pub(super) fn get(index: u32) -> u64 {
    match index {
        0..=3 => SENT[index as usize].load(Ordering::Relaxed),
        4..=7 => PROCESSED[(index - 4) as usize].load(Ordering::Relaxed),
        8 => QUEUE_CURRENT.load(Ordering::Relaxed),
        9 => QUEUE_MAX.load(Ordering::Relaxed),
        10 => ACTIVE_OPERATIONS.load(Ordering::Relaxed),
        11 => ACTIVE_OPERATIONS_MAX.load(Ordering::Relaxed),
        12 => WAKES.load(Ordering::Relaxed),
        13 => DUPLICATE_WAKES.load(Ordering::Relaxed),
        14 => DISCARDED_WAKES.load(Ordering::Relaxed),
        15 => RUNTIMES_CREATED.load(Ordering::Relaxed),
        16 => RUNTIMES_ACTIVE.load(Ordering::Relaxed),
        17 => THREADS_CREATED.load(Ordering::Relaxed),
        18 => THREADS_ACTIVE.load(Ordering::Relaxed),
        19 => RUNTIME_CREATE_NS.load(Ordering::Relaxed),
        20 => RUNTIME_DROP_NS.load(Ordering::Relaxed),
        21 => MUTEX_WAIT_NS.load(Ordering::Relaxed),
        22 => WAKE_TO_DRAIN_NS.load(Ordering::Relaxed),
        23 => WAKE_TO_DRAIN_COUNT.load(Ordering::Relaxed),
        24 => SHUTDOWN_NS.load(Ordering::Relaxed),
        25 => HANDLES_RELEASED.load(Ordering::Relaxed),
        26 => DRIVER_STARTUP_NS.load(Ordering::Relaxed),
        27 => RESUME_STARTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len() as u64,
        28 => 0,
        29 => WAKE_LATENCIES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len() as u64,
        index @ 30.. => WAKE_LATENCIES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get((index - 30) as usize)
            .copied()
            .unwrap_or(0),
    }
}

pub(super) fn provider_get(index: u32) -> u64 {
    match index {
        0 => PROVIDER_OPERATIONS.load(Ordering::Relaxed),
        1 => PROVIDER_OPERATIONS_MAX.load(Ordering::Relaxed),
        2 => PROVIDER_ADMITTED.load(Ordering::Relaxed),
        3 => PROVIDER_REJECTED.load(Ordering::Relaxed),
        4 => WORK_QUEUE_MAX.load(Ordering::Relaxed),
        5 => CONTROL_QUEUE_MAX.load(Ordering::Relaxed),
        6 => PROVIDER_CONTROL_REJECTED.load(Ordering::Relaxed),
        7 => WORK_QUEUE_CURRENT.load(Ordering::Relaxed),
        8 => CONTROL_QUEUE_CURRENT.load(Ordering::Relaxed),
        9 => PROVIDER_OPERATION_CAPACITY.load(Ordering::Relaxed),
        10 => PROVIDER_WORK_CAPACITY.load(Ordering::Relaxed),
        11 => PROVIDER_CONTROL_CAPACITY.load(Ordering::Relaxed),
        12 => PROVIDER_REGISTRY_MUTEX_LOCKS.load(Ordering::Relaxed),
        13 => PROVIDER_REGISTRY_MUTEX_WAIT_NS.load(Ordering::Relaxed),
        14 => PROVIDER_BYTES.load(Ordering::Relaxed),
        15 => PROVIDER_BYTES_MAX.load(Ordering::Relaxed),
        _ => 0,
    }
}

pub(super) fn profile_get(index: u32) -> u64 {
    match index {
        0 => MUTEX_LOCKS.load(Ordering::Relaxed),
        1 => MUTEX_WAIT_NS.load(Ordering::Relaxed),
        2 => OPERATION_ID_CHECKS.load(Ordering::Relaxed),
        3 => GROUP_OPERATION_CHECKS.load(Ordering::Relaxed),
        4 => 0,
        5 => REGISTER_NS.load(Ordering::Relaxed),
        6 => RETIRE_NS.load(Ordering::Relaxed),
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_bench_profile_metric(index: u32) -> u64 {
    profile_get(index)
}
