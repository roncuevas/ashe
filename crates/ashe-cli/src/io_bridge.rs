use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};

#[cfg(io2_bench_instrumentation)]
mod io2_metrics;

mod tokio_provider;

const EVENT_FAILED: u64 = u64::MAX;
const EVENT_INTERRUPT: u64 = u64::MAX - 1;
const EVENT_READY: i32 = 1;
const EVENT_COMPLETE: i32 = 2;
const EVENT_CANCELLED: i32 = 4;

const STATUS_OK: i32 = 0;
const STATUS_DUPLICATE: i32 = 1;
const STATUS_CLOSED: i32 = 2;
const STATUS_STALE: i32 = 3;
const STATUS_CANCEL_WON: i32 = 4;
const STATUS_COMPLETE_WON: i32 = 5;
const STATUS_ALREADY_CANCELLED: i32 = 6;
const STATUS_POLL_PENDING: i32 = 7;
const STATUS_POLL_READY: i32 = 8;
const STATUS_POLL_COMPLETE: i32 = 9;
const STATUS_POLL_CANCELLED: i32 = 10;
const STATUS_FAILED: i32 = -1;
const STATUS_SATURATED: i32 = -2;
#[cfg(feature = "http")]
const STATUS_INVALID: i32 = -3;
const STATUS_PANIC: i32 = -127;

#[cfg(feature = "http")]
const HTTP_RESULT_OK: i32 = 0;
#[cfg(feature = "http")]
const HTTP_RESULT_TOO_LARGE: i32 = 1;
#[cfg(feature = "http")]
const HTTP_RESULT_TRANSPORT: i32 = 2;
#[cfg(feature = "http")]
const HTTP_RESPONSE_LIMIT: u32 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct OperationId {
    runtime_incarnation: u64,
    group: u64,
    slot: u32,
    generation: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Terminal {
    Pending,
    CancelRequested,
    Complete,
    Cancelled,
}

struct Operation {
    id: OperationId,
    terminal: Terminal,
    readiness: bool,
    armed: bool,
    queued: bool,
    terminal_taken: bool,
    tokio_timer_started: bool,
    tokio_http_started: bool,
    tokio_cancel_queued: bool,
    #[cfg(io2_bench_instrumentation)]
    wake_at: Option<std::time::Instant>,
}

#[cfg(feature = "http")]
struct HttpResult {
    code: i32,
    status: u16,
    body: Vec<u8>,
}

struct SinkState {
    closed: bool,
    failed: bool,
    next_group: u64,
    next_operation: u64,
    groups: HashMap<u64, usize>,
    operations: HashMap<u64, Operation>,
    #[cfg(feature = "http")]
    http_results: HashMap<u64, HttpResult>,
    operation_ids: HashSet<OperationId>,
    pending: VecDeque<u64>,
    interrupt_pending: bool,
}

struct WakeSink {
    incarnation: u64,
    state: Mutex<SinkState>,
    changed: Condvar,
}

struct ProducerHandle {
    sink: Weak<WakeSink>,
    operation: u64,
}

enum Handle {
    Owner(Arc<WakeSink>),
    Producer(Arc<ProducerHandle>),
}

struct Registry {
    failed: bool,
    next_handle: u64,
    next_incarnation: u64,
    handles: HashMap<u64, Handle>,
}

impl Registry {
    fn new() -> Self {
        Self {
            failed: false,
            next_handle: 1,
            next_incarnation: 1,
            handles: HashMap::new(),
        }
    }

    fn insert(&mut self, handle: Handle) -> Result<u64, ()> {
        let id = self.next_handle;
        self.next_handle = id.checked_add(1).ok_or(())?;
        self.handles.try_reserve(1).map_err(|_| ())?;
        self.handles.insert(id, handle);
        Ok(id)
    }
}

static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();

fn registry() -> &'static Mutex<Registry> {
    REGISTRY.get_or_init(|| Mutex::new(Registry::new()))
}

fn lock_registry() -> MutexGuard<'static, Registry> {
    #[cfg(io2_bench_instrumentation)]
    let started = std::time::Instant::now();
    match registry().lock() {
        Ok(guard) => {
            #[cfg(io2_bench_instrumentation)]
            io2_metrics::mutex_wait(started.elapsed().as_nanos() as u64);
            guard
        }
        Err(poisoned) => {
            #[cfg(io2_bench_instrumentation)]
            io2_metrics::mutex_wait(started.elapsed().as_nanos() as u64);
            let mut guard = poisoned.into_inner();
            guard.failed = true;
            guard
        }
    }
}

fn lock_sink(sink: &WakeSink) -> MutexGuard<'_, SinkState> {
    #[cfg(io2_bench_instrumentation)]
    let started = std::time::Instant::now();
    match sink.state.lock() {
        Ok(guard) => {
            #[cfg(io2_bench_instrumentation)]
            io2_metrics::mutex_wait(started.elapsed().as_nanos() as u64);
            guard
        }
        Err(poisoned) => {
            #[cfg(io2_bench_instrumentation)]
            io2_metrics::mutex_wait(started.elapsed().as_nanos() as u64);
            let mut guard = poisoned.into_inner();
            guard.failed = true;
            sink.changed.notify_all();
            guard
        }
    }
}

fn owner_handle(id: u64) -> Option<Arc<WakeSink>> {
    let registry = lock_registry();
    if registry.failed {
        return None;
    }
    match registry.handles.get(&id) {
        Some(Handle::Owner(sink)) => Some(Arc::clone(sink)),
        _ => None,
    }
}

fn producer_handle(id: u64) -> Option<Arc<ProducerHandle>> {
    let registry = lock_registry();
    if registry.failed {
        return None;
    }
    match registry.handles.get(&id) {
        Some(Handle::Producer(handle)) => Some(Arc::clone(handle)),
        _ => None,
    }
}

fn fail_sink(sink: &WakeSink) {
    let mut state = lock_sink(sink);
    state.failed = true;
    sink.changed.notify_all();
}

fn fail_owner_handle(id: u64) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(sink) = owner_handle(id) {
            fail_sink(&sink);
        } else {
            lock_registry().failed = true;
        }
    }));
}

fn fail_producer_handle(id: u64) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(handle) = producer_handle(id) {
            if let Some(sink) = handle.sink.upgrade() {
                fail_sink(&sink);
            }
        } else {
            lock_registry().failed = true;
        }
    }));
}

fn owner_call<T: Copy>(id: u64, fallback: T, call: impl FnOnce(Arc<WakeSink>) -> T) -> T {
    match catch_unwind(AssertUnwindSafe(|| owner_handle(id).map(call))) {
        Ok(Some(result)) => result,
        Ok(None) => fallback,
        Err(_) => {
            fail_owner_handle(id);
            fallback
        }
    }
}

fn producer_call<T: Copy>(id: u64, fallback: T, call: impl FnOnce(Arc<ProducerHandle>) -> T) -> T {
    match catch_unwind(AssertUnwindSafe(|| producer_handle(id).map(call))) {
        Ok(Some(result)) => result,
        Ok(None) => fallback,
        Err(_) => {
            fail_producer_handle(id);
            fallback
        }
    }
}

fn sink_create() -> Result<u64, ()> {
    let mut registry = lock_registry();
    if registry.failed {
        return Err(());
    }
    let incarnation = registry.next_incarnation;
    registry.next_incarnation = incarnation.checked_add(1).ok_or(())?;
    let sink = Arc::new(WakeSink {
        incarnation,
        state: Mutex::new(SinkState {
            closed: false,
            failed: false,
            next_group: 1,
            next_operation: 1,
            groups: HashMap::new(),
            operations: HashMap::new(),
            #[cfg(feature = "http")]
            http_results: HashMap::new(),
            operation_ids: HashSet::new(),
            pending: VecDeque::new(),
            interrupt_pending: false,
        }),
        changed: Condvar::new(),
    });
    registry.insert(Handle::Owner(sink))
}

fn group_create(sink: &WakeSink) -> Result<u64, ()> {
    let mut state = lock_sink(sink);
    if state.failed || state.closed {
        return Err(());
    }
    let group = state.next_group;
    state.next_group = group.checked_add(1).ok_or(())?;
    state.groups.try_reserve(1).map_err(|_| ())?;
    state.groups.insert(group, 0);
    Ok(group)
}

fn group_destroy(sink: &WakeSink, group: u64) -> i32 {
    let mut state = lock_sink(sink);
    if state.failed {
        return STATUS_FAILED;
    }
    if state.closed {
        return STATUS_CLOSED;
    }
    #[cfg(io2_bench_instrumentation)]
    io2_metrics::group_operation_checked();
    let Some(active_operations) = state.groups.get(&group) else {
        return STATUS_STALE;
    };
    if *active_operations != 0 {
        return STATUS_FAILED;
    }
    if state.groups.remove(&group).is_some() {
        STATUS_OK
    } else {
        STATUS_STALE
    }
}

fn operation_register(sink: &WakeSink, group: u64, slot: u32, generation: u32) -> Result<u64, ()> {
    let mut state = lock_sink(sink);
    if state.failed || state.closed || slot == u32::MAX || generation == 0 {
        return Err(());
    }
    let Some(group_active) = state.groups.get(&group).copied() else {
        return Err(());
    };
    let cookie = state.next_operation;
    // The last two values are reserved for sink control events in next_event.
    if cookie >= EVENT_INTERRUPT {
        return Err(());
    }
    state.next_operation = cookie.checked_add(1).ok_or(())?;
    let active_after = state.operations.len().checked_add(1).ok_or(())?;
    // Reserve room for every active operation beyond any stale cookies awaiting lazy discard.
    state.pending.try_reserve(active_after).map_err(|_| ())?;
    state.operations.try_reserve(1).map_err(|_| ())?;
    let id = OperationId {
        runtime_incarnation: sink.incarnation,
        group,
        slot,
        generation,
    };
    #[cfg(io2_bench_instrumentation)]
    io2_metrics::operation_id_checked();
    if state.operation_ids.contains(&id) {
        return Err(());
    }
    state.operation_ids.try_reserve(1).map_err(|_| ())?;
    let next_group_active = group_active.checked_add(1).ok_or(())?;
    state.operations.insert(
        cookie,
        Operation {
            id,
            terminal: Terminal::Pending,
            readiness: false,
            armed: false,
            queued: false,
            terminal_taken: false,
            tokio_timer_started: false,
            tokio_http_started: false,
            tokio_cancel_queued: false,
            #[cfg(io2_bench_instrumentation)]
            wake_at: None,
        },
    );
    state.operation_ids.insert(id);
    state.groups.insert(group, next_group_active);
    #[cfg(io2_bench_instrumentation)]
    io2_metrics::operation_added();
    Ok(cookie)
}

fn operation_handle(sink: &Arc<WakeSink>, cookie: u64) -> Result<u64, ()> {
    let state = lock_sink(sink);
    if state.failed || state.closed || !state.operations.contains_key(&cookie) {
        return Err(());
    }
    drop(state);
    let mut registry = lock_registry();
    if registry.failed {
        return Err(());
    }
    registry.insert(Handle::Producer(Arc::new(ProducerHandle {
        sink: Arc::downgrade(sink),
        operation: cookie,
    })))
}

fn enqueue(state: &mut SinkState, cookie: u64) -> i32 {
    let Some(operation) = state.operations.get_mut(&cookie) else {
        return STATUS_STALE;
    };
    if operation.queued {
        return STATUS_DUPLICATE;
    }
    operation.queued = true;
    state.pending.push_back(cookie);
    STATUS_OK
}

fn notify_inner(sink: &WakeSink, cookie: u64, event: u32) -> i32 {
    let mut state = lock_sink(sink);
    if state.failed {
        return STATUS_FAILED;
    }
    if state.closed {
        return STATUS_CLOSED;
    }
    let Some(operation) = state.operations.get_mut(&cookie) else {
        return STATUS_STALE;
    };
    match event {
        1 => match operation.terminal {
            Terminal::Pending => {
                if operation.readiness {
                    return STATUS_DUPLICATE;
                }
                operation.readiness = true;
            }
            Terminal::CancelRequested => return STATUS_CANCEL_WON,
            Terminal::Complete | Terminal::Cancelled => return STATUS_STALE,
        },
        2 => match operation.terminal {
            Terminal::Pending => operation.terminal = Terminal::Complete,
            Terminal::CancelRequested => return STATUS_CANCEL_WON,
            Terminal::Complete => return STATUS_DUPLICATE,
            // Keep the losing terminal outcome stable after the cancellation ack.
            Terminal::Cancelled => return STATUS_CANCEL_WON,
        },
        3 => match operation.terminal {
            Terminal::CancelRequested => operation.terminal = Terminal::Cancelled,
            Terminal::Cancelled => return STATUS_DUPLICATE,
            Terminal::Complete => return STATUS_COMPLETE_WON,
            Terminal::Pending => return STATUS_FAILED,
        },
        _ => return STATUS_FAILED,
    }
    #[cfg(io2_bench_instrumentation)]
    if event == 1 && operation.wake_at.is_none() {
        operation.wake_at = Some(std::time::Instant::now());
    }
    let should_wake = event != 1
        || state
            .operations
            .get(&cookie)
            .is_some_and(|operation| operation.armed);
    if should_wake {
        let status = enqueue(&mut state, cookie);
        sink.changed.notify_one();
        status
    } else {
        STATUS_OK
    }
}

fn notify(sink: &WakeSink, cookie: u64, event: u32) -> i32 {
    let status = notify_inner(sink, cookie, event);
    #[cfg(io2_bench_instrumentation)]
    if event == 1 {
        io2_metrics::wake(status);
    }
    status
}

#[cfg(feature = "http")]
fn publish_http_result(sink: &WakeSink, cookie: u64, result: HttpResult) {
    let inserted = {
        let mut state = lock_sink(sink);
        if state.failed || state.closed || !state.operations.contains_key(&cookie) {
            false
        } else if state.http_results.contains_key(&cookie) {
            false
        } else if state.http_results.try_reserve(1).is_err() {
            state.failed = true;
            sink.changed.notify_all();
            false
        } else {
            state.http_results.insert(cookie, result);
            true
        }
    };
    if inserted {
        let status = notify(sink, cookie, EVENT_READY as u32);
        if !matches!(status, STATUS_OK | STATUS_DUPLICATE | STATUS_CANCEL_WON) {
            fail_sink(sink);
        }
    }
}

fn operation_poll_or_register(sink: &WakeSink, cookie: u64) -> i32 {
    let mut state = lock_sink(sink);
    if state.failed {
        return STATUS_FAILED;
    }
    if state.closed {
        return STATUS_CLOSED;
    }
    let Some(operation) = state.operations.get_mut(&cookie) else {
        return STATUS_STALE;
    };
    match operation.terminal {
        Terminal::Complete => return STATUS_POLL_COMPLETE,
        Terminal::Cancelled => return STATUS_POLL_CANCELLED,
        Terminal::CancelRequested => return STATUS_POLL_PENDING,
        Terminal::Pending => {}
    }
    if operation.readiness {
        operation.readiness = false;
        operation.armed = false;
        #[cfg(io2_bench_instrumentation)]
        if let Some(started) = operation.wake_at.take() {
            io2_metrics::wake_drained(sink.incarnation, cookie, started);
        }
        STATUS_POLL_READY
    } else {
        operation.armed = true;
        STATUS_POLL_PENDING
    }
}

fn operation_rearm_after_pending(sink: &WakeSink, cookie: u64) -> i32 {
    let mut state = lock_sink(sink);
    if state.failed {
        return STATUS_FAILED;
    }
    if state.closed {
        return STATUS_CLOSED;
    }
    let Some(operation) = state.operations.get_mut(&cookie) else {
        return STATUS_STALE;
    };
    match operation.terminal {
        Terminal::Complete => return STATUS_POLL_COMPLETE,
        Terminal::Cancelled => return STATUS_POLL_CANCELLED,
        Terminal::CancelRequested => return STATUS_POLL_PENDING,
        Terminal::Pending => {}
    }
    let readiness = operation.readiness;
    operation.armed = !readiness;
    #[cfg(io2_bench_instrumentation)]
    if readiness && let Some(started) = operation.wake_at.take() {
        io2_metrics::wake_drained(sink.incarnation, cookie, started);
    }
    if readiness {
        let status = enqueue(&mut state, cookie);
        if status != STATUS_OK && status != STATUS_DUPLICATE {
            return STATUS_FAILED;
        }
        sink.changed.notify_one();
        STATUS_POLL_READY
    } else {
        STATUS_POLL_PENDING
    }
}

fn operation_cancel(sink: &WakeSink, cookie: u64) -> i32 {
    let mut state = lock_sink(sink);
    if state.failed {
        return STATUS_FAILED;
    }
    if state.closed {
        return STATUS_CLOSED;
    }
    match state.operations.get_mut(&cookie) {
        Some(operation) if operation.terminal == Terminal::Pending => {
            operation.terminal = Terminal::CancelRequested;
            STATUS_CANCEL_WON
        }
        Some(operation) if operation.terminal == Terminal::CancelRequested => STATUS_DUPLICATE,
        Some(operation) if operation.terminal == Terminal::Complete => STATUS_COMPLETE_WON,
        Some(operation) if operation.terminal == Terminal::Cancelled => STATUS_ALREADY_CANCELLED,
        Some(_) => STATUS_FAILED,
        None => STATUS_STALE,
    }
}

fn operation_retire(sink: &WakeSink, cookie: u64) -> i32 {
    let mut state = lock_sink(sink);
    if state.failed {
        return STATUS_FAILED;
    }
    if state.closed {
        return STATUS_CLOSED;
    }
    let Some(operation) = state.operations.get(&cookie) else {
        return STATUS_STALE;
    };
    if !matches!(operation.terminal, Terminal::Complete | Terminal::Cancelled)
        || !operation.terminal_taken
    {
        return STATUS_FAILED;
    }
    #[cfg(io2_bench_instrumentation)]
    let completed = operation.terminal == Terminal::Complete;
    #[cfg(not(test))]
    let provider_started = operation.tokio_timer_started || operation.tokio_http_started;
    let id = operation.id;
    let Some(active_group_operations) = state.groups.get(&id.group).copied() else {
        return STATUS_FAILED;
    };
    if active_group_operations == 0 || !state.operation_ids.contains(&id) {
        return STATUS_FAILED;
    }
    #[cfg(not(test))]
    if provider_started && tokio_provider::retire(sink, cookie) != STATUS_OK {
        state.failed = true;
        sink.changed.notify_all();
        return STATUS_FAILED;
    }
    state.operations.remove(&cookie);
    #[cfg(feature = "http")]
    state.http_results.remove(&cookie);
    state.operation_ids.remove(&id);
    state.groups.insert(id.group, active_group_operations - 1);
    // Event queues can contain only one cookie per operation; popped stale cookies are skipped.
    drop(state);
    #[cfg(io2_bench_instrumentation)]
    {
        io2_metrics::operation_removed();
        io2_metrics::operation_retired(sink.incarnation, cookie, completed);
    }
    STATUS_OK
}

fn next_event(sink: &WakeSink) -> u64 {
    let mut state = lock_sink(sink);
    loop {
        if state.failed {
            return EVENT_FAILED;
        }
        if let Some(cookie) = state.pending.pop_front() {
            if state.operations.contains_key(&cookie) {
                return cookie;
            }
            continue;
        }
        if state.interrupt_pending {
            state.interrupt_pending = false;
            return EVENT_INTERRUPT;
        }
        if state.closed {
            return 0;
        }
        state = match sink.changed.wait(state) {
            Ok(state) => state,
            Err(poisoned) => {
                let mut state = poisoned.into_inner();
                state.failed = true;
                sink.changed.notify_all();
                return EVENT_FAILED;
            }
        };
    }
}

fn try_next_event(sink: &WakeSink) -> u64 {
    let mut state = lock_sink(sink);
    if state.failed {
        return EVENT_FAILED;
    }
    loop {
        if let Some(cookie) = state.pending.pop_front() {
            if state.operations.contains_key(&cookie) {
                return cookie;
            }
            continue;
        }
        if state.interrupt_pending {
            state.interrupt_pending = false;
            return EVENT_INTERRUPT;
        }
        return 0;
    }
}

fn interrupt(sink: &WakeSink) -> i32 {
    let mut state = lock_sink(sink);
    if state.failed {
        return STATUS_FAILED;
    }
    if state.closed {
        return STATUS_CLOSED;
    }
    state.interrupt_pending = true;
    sink.changed.notify_one();
    STATUS_OK
}

fn take_event(sink: &WakeSink, cookie: u64) -> i32 {
    let mut state = lock_sink(sink);
    if state.failed {
        return STATUS_FAILED;
    }
    let Some(operation) = state.operations.get_mut(&cookie) else {
        return STATUS_STALE;
    };
    let mut events = 0;
    if operation.readiness {
        events |= EVENT_READY;
        operation.readiness = false;
        operation.armed = false;
    }
    if !operation.terminal_taken {
        match operation.terminal {
            Terminal::Complete => {
                events |= EVENT_COMPLETE;
                operation.terminal_taken = true;
            }
            Terminal::Cancelled => {
                events |= EVENT_CANCELLED;
                operation.terminal_taken = true;
            }
            Terminal::Pending | Terminal::CancelRequested => {}
        }
    }
    operation.queued = false;
    #[cfg(io2_bench_instrumentation)]
    if let Some(started) = operation.wake_at.take() {
        io2_metrics::wake_drained(sink.incarnation, cookie, started);
    }
    events
}

fn sink_close(handle: u64, sink: &WakeSink) -> i32 {
    {
        let mut state = lock_sink(sink);
        if state.failed {
            return STATUS_FAILED;
        }
        if state.closed {
            return STATUS_CLOSED;
        }
        if !state.groups.is_empty() || !state.operations.is_empty() {
            return STATUS_FAILED;
        }
        state.closed = true;
        sink.changed.notify_all();
    }
    if tokio_provider::shutdown(sink.incarnation) != STATUS_OK {
        fail_sink(sink);
        return STATUS_FAILED;
    }
    let mut registry = lock_registry();
    match registry.handles.get(&handle) {
        Some(Handle::Owner(_)) => {}
        _ => return STATUS_STALE,
    }
    registry.handles.remove(&handle);
    STATUS_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_bridge_abi_version() -> u32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_create() -> u64 {
    match catch_unwind(AssertUnwindSafe(sink_create)) {
        Ok(Ok(handle)) => handle,
        Ok(Err(())) => 0,
        Err(_) => {
            lock_registry().failed = true;
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_group_create(owner: u64) -> u64 {
    owner_call(owner, 0, |sink| group_create(&sink).unwrap_or(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_group_destroy(owner: u64, group: u64) -> i32 {
    owner_call(owner, STATUS_PANIC, |sink| group_destroy(&sink, group))
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_operation_register(
    owner: u64,
    group: u64,
    slot: u32,
    generation: u32,
) -> u64 {
    #[cfg(io2_bench_instrumentation)]
    let started = std::time::Instant::now();
    let result = owner_call(owner, 0, |sink| {
        operation_register(&sink, group, slot, generation).unwrap_or(0)
    });
    #[cfg(io2_bench_instrumentation)]
    io2_metrics::register_elapsed(started.elapsed().as_nanos() as u64);
    result
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_operation_handle(owner: u64, operation: u64) -> u64 {
    owner_call(owner, 0, |sink| {
        operation_handle(&sink, operation).unwrap_or(0)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_operation_cancel(owner: u64, operation: u64) -> i32 {
    owner_call(owner, STATUS_PANIC, |sink| {
        operation_cancel(&sink, operation)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_operation_poll_or_register(owner: u64, operation: u64) -> i32 {
    owner_call(owner, STATUS_PANIC, |sink| {
        operation_poll_or_register(&sink, operation)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_operation_rearm_after_pending(owner: u64, operation: u64) -> i32 {
    owner_call(owner, STATUS_PANIC, |sink| {
        operation_rearm_after_pending(&sink, operation)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_operation_complete(owner: u64, operation: u64) -> i32 {
    owner_call(owner, STATUS_PANIC, |sink| notify(&sink, operation, 2))
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_operation_retire(owner: u64, operation: u64) -> i32 {
    #[cfg(io2_bench_instrumentation)]
    let started = std::time::Instant::now();
    let result = owner_call(owner, STATUS_PANIC, |sink| {
        operation_retire(&sink, operation)
    });
    #[cfg(io2_bench_instrumentation)]
    io2_metrics::retire_elapsed(started.elapsed().as_nanos() as u64);
    result
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_next_event(owner: u64) -> u64 {
    owner_call(owner, EVENT_FAILED, |sink| next_event(&sink))
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_try_next_event(owner: u64) -> u64 {
    owner_call(owner, EVENT_FAILED, |sink| try_next_event(&sink))
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_interrupt(owner: u64) -> i32 {
    owner_call(owner, STATUS_PANIC, |sink| interrupt(&sink))
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_take_event(owner: u64, operation: u64) -> i32 {
    owner_call(owner, STATUS_PANIC, |sink| take_event(&sink, operation))
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_sink_close(owner: u64) -> i32 {
    owner_call(owner, STATUS_PANIC, |sink| sink_close(owner, &sink))
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_wake_handle_retain(handle: u64) -> u64 {
    producer_call(handle, 0, |producer| {
        let mut registry = lock_registry();
        if registry.failed {
            return 0;
        }
        registry.insert(Handle::Producer(producer)).unwrap_or(0)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_wake_handle_release(handle: u64) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut registry = lock_registry();
        if registry.failed {
            return STATUS_FAILED;
        }
        match registry.handles.get(&handle) {
            Some(Handle::Producer(_)) => {
                registry.handles.remove(&handle);
                #[cfg(io2_bench_instrumentation)]
                io2_metrics::handle_released();
                STATUS_OK
            }
            _ => STATUS_STALE,
        }
    }));
    result.unwrap_or_else(|_| {
        lock_registry().failed = true;
        STATUS_PANIC
    })
}

#[cfg(io2_bench_instrumentation)]
#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_bench_metric(index: u32) -> u64 {
    if index == 28 {
        return lock_registry().handles.len() as u64;
    }
    io2_metrics::get(index)
}

#[cfg(io2_bench_instrumentation)]
#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_bench_provider_metric(index: u32) -> u64 {
    io2_metrics::provider_get(index)
}

#[cfg(io2_bench_instrumentation)]
#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_bench_resume(handle: u64) -> u64 {
    producer_call(handle, 0, |producer| {
        let Some(sink) = producer.sink.upgrade() else {
            return 0;
        };
        io2_metrics::wake_resumed(sink.incarnation, producer.operation).unwrap_or(0)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_wake_notify(handle: u64, event: u32) -> i32 {
    producer_call(handle, STATUS_PANIC, |producer| {
        let Some(sink) = producer.sink.upgrade() else {
            return STATUS_CLOSED;
        };
        notify(&sink, producer.operation, event)
    })
}

#[cfg(not(test))]
#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_tokio_timer_start(handle: u64, delay_ms: u64) -> i32 {
    producer_call(handle, STATUS_PANIC, |producer| {
        let Some(sink) = producer.sink.upgrade() else {
            return STATUS_CLOSED;
        };
        tokio_provider::start(&sink, producer.operation, delay_ms)
    })
}

#[cfg(not(test))]
#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_tokio_timer_cancel(handle: u64) -> i32 {
    producer_call(handle, STATUS_PANIC, |producer| {
        let Some(sink) = producer.sink.upgrade() else {
            return STATUS_CLOSED;
        };
        tokio_provider::cancel(&sink, producer.operation)
    })
}

#[cfg(all(feature = "http", not(test)))]
#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_tokio_http_get(
    handle: u64,
    url: *const u8,
    url_length: u32,
    response_limit: u32,
) -> i32 {
    producer_call(handle, STATUS_PANIC, |producer| {
        let length = url_length as usize;
        if url.is_null()
            || length == 0
            || length > tokio_provider::HTTP_MAX_URL_BYTES
            || response_limit == 0
            || response_limit > HTTP_RESPONSE_LIMIT
        {
            return STATUS_INVALID;
        }
        // The C fixture owns this input for the duration of this synchronous call.
        let bytes = unsafe { std::slice::from_raw_parts(url, length) };
        let Ok(url) = std::str::from_utf8(bytes) else {
            return STATUS_INVALID;
        };
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return STATUS_INVALID;
        }
        let Some(sink) = producer.sink.upgrade() else {
            return STATUS_CLOSED;
        };
        tokio_provider::start_http(&sink, producer.operation, url, response_limit)
    })
}

#[cfg(all(feature = "http", not(test)))]
#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_tokio_http_take_result(
    handle: u64,
    output: *mut u8,
    output_capacity: u32,
    output_length: *mut u32,
    http_status: *mut u16,
) -> i32 {
    producer_call(handle, STATUS_PANIC, |producer| {
        if output_length.is_null() || http_status.is_null() {
            return STATUS_INVALID;
        }
        let Some(sink) = producer.sink.upgrade() else {
            return STATUS_CLOSED;
        };
        let mut state = lock_sink(&sink);
        let Some(result) = state.http_results.get(&producer.operation) else {
            return STATUS_STALE;
        };
        if result.body.len() > output_capacity as usize
            || (!result.body.is_empty() && output.is_null())
        {
            return STATUS_SATURATED;
        }
        let code = result.code;
        let status = result.status;
        let body_length = result.body.len() as u32;
        if !result.body.is_empty() {
            // The caller provides a writable buffer of `output_capacity` bytes.
            unsafe {
                std::ptr::copy_nonoverlapping(result.body.as_ptr(), output, result.body.len());
            }
        }
        unsafe {
            output_length.write(body_length);
            http_status.write(status);
        }
        state.http_results.remove(&producer.operation);
        code
    })
}

impl WakeSink {
    #[cfg(test)]
    fn pending_count(&self) -> usize {
        lock_sink(self).pending.len()
    }
}

#[cfg(test)]
#[path = "../tests/support/io_bridge_model_cases.rs"]
mod tests;
