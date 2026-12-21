//! Executable model for the proposed IO2 wake-sink lifetime contract.
//!
//! This test intentionally does not call `io_runtime.c` or an FFI provider.
//! Passing it checks the model only; integration tests must still verify the
//! eventual sink against a compiled Ashe consumer.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread::{self, ThreadId};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
struct OperationId {
    runtime: u64,
    group: u64,
    slot: u32,
    generation: u64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct SlotId {
    runtime: u64,
    group: u64,
    slot: u32,
}

impl From<OperationId> for SlotId {
    fn from(id: OperationId) -> Self {
        Self {
            runtime: id.runtime,
            group: id.group,
            slot: id.slot,
        }
    }
}

#[derive(Default)]
struct SinkState {
    closed: bool,
    parked: bool,
    notifications: BTreeSet<OperationId>,
}

struct WakeSink {
    owner: ThreadId,
    state: Mutex<SinkState>,
    changed: Condvar,
}

#[derive(Clone)]
struct WakeHandle {
    sink: Weak<WakeSink>,
    operation: OperationId,
}

impl WakeSink {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            owner: thread::current().id(),
            state: Mutex::new(SinkState::default()),
            changed: Condvar::new(),
        })
    }

    fn handle(self: &Arc<Self>, operation: OperationId) -> WakeHandle {
        WakeHandle {
            sink: Arc::downgrade(self),
            operation,
        }
    }

    fn check_owner(&self) {
        assert_eq!(self.owner, thread::current().id());
    }

    fn try_take(&self) -> Option<OperationId> {
        self.check_owner();
        self.state
            .lock()
            .expect("sink mutex poisoned")
            .notifications
            .pop_first()
    }

    fn wait_take(&self) -> Option<OperationId> {
        self.check_owner();
        let mut state = self.state.lock().expect("sink mutex poisoned");
        loop {
            if let Some(operation) = state.notifications.pop_first() {
                state.parked = false;
                return Some(operation);
            }
            if state.closed {
                state.parked = false;
                return None;
            }
            state.parked = true;
            self.changed.notify_all();
            state = self.changed.wait(state).expect("sink mutex poisoned");
        }
    }

    fn close(&self) {
        self.check_owner();
        let mut state = self.state.lock().expect("sink mutex poisoned");
        state.closed = true;
        self.changed.notify_all();
    }

    fn wait_until_parked(&self) {
        let mut state = self.state.lock().expect("sink mutex poisoned");
        while !state.parked {
            state = self.changed.wait(state).expect("sink mutex poisoned");
        }
    }
}

impl WakeHandle {
    fn wake(&self) -> bool {
        let Some(sink) = self.sink.upgrade() else {
            return false;
        };
        let mut state = sink.state.lock().expect("sink mutex poisoned");
        if state.closed {
            return false;
        }
        let inserted = state.notifications.insert(self.operation);
        sink.changed.notify_one();
        inserted
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OperationState {
    Waiting,
    Ready,
    Completed,
    Cancelled,
}

struct OwnerTable {
    owner: ThreadId,
    active: HashMap<SlotId, OperationId>,
    states: HashMap<OperationId, OperationState>,
    resumed_on: Vec<ThreadId>,
}

impl OwnerTable {
    fn new() -> Self {
        Self {
            owner: thread::current().id(),
            active: HashMap::new(),
            states: HashMap::new(),
            resumed_on: Vec::new(),
        }
    }

    fn check_owner(&self) {
        assert_eq!(self.owner, thread::current().id());
    }

    fn register(&mut self, id: OperationId) {
        self.check_owner();
        assert!(self.active.insert(id.into(), id).is_none());
        assert!(self.states.insert(id, OperationState::Waiting).is_none());
    }

    fn retire(&mut self, id: OperationId) {
        self.check_owner();
        if self.active.get(&id.into()) == Some(&id) {
            self.active.remove(&id.into());
        }
        self.states.remove(&id);
    }

    fn apply(&mut self, event: OperationId) -> bool {
        self.check_owner();
        if self.active.get(&event.into()) != Some(&event) {
            return false;
        }
        let Some(state) = self.states.get_mut(&event) else {
            return false;
        };
        if *state != OperationState::Waiting {
            return false;
        }
        *state = OperationState::Ready;
        self.resumed_on.push(thread::current().id());
        true
    }

    fn dispatch_one(&mut self, sink: &WakeSink, wait: bool) -> bool {
        let event = if wait {
            sink.wait_take()
        } else {
            sink.try_take()
        };
        event.is_some_and(|event| self.apply(event))
    }

    fn terminal(&mut self, id: OperationId, next: OperationState) -> bool {
        self.check_owner();
        assert!(matches!(
            next,
            OperationState::Completed | OperationState::Cancelled
        ));
        let Some(state) = self.states.get_mut(&id) else {
            return false;
        };
        if matches!(
            *state,
            OperationState::Completed | OperationState::Cancelled
        ) {
            return false;
        }
        *state = next;
        true
    }
}

fn operation(runtime: u64, generation: u64) -> OperationId {
    OperationId {
        runtime,
        group: 9,
        slot: 2,
        generation,
    }
}

#[test]
fn wake_before_owner_wait_is_retained() {
    let sink = WakeSink::new();
    let mut owner = OwnerTable::new();
    let id = operation(1, 1);
    owner.register(id);
    let handle = sink.handle(id);

    assert!(handle.wake());
    assert!(owner.dispatch_one(&sink, true));
    assert_eq!(owner.states[&id], OperationState::Ready);
}

#[test]
fn wake_while_owner_is_parked_only_marks_owner_ready() {
    let sink = WakeSink::new();
    let mut owner = OwnerTable::new();
    let id = operation(2, 1);
    owner.register(id);
    let handle = sink.handle(id);
    let producer_sink = Arc::clone(&sink);
    let producer = thread::spawn(move || {
        producer_sink.wait_until_parked();
        assert!(handle.wake());
    });

    assert!(owner.dispatch_one(&sink, true));
    producer.join().expect("producer completed");
    assert_eq!(owner.resumed_on, vec![thread::current().id()]);
    assert_eq!(owner.states[&id], OperationState::Ready);
}

#[test]
fn duplicate_notifications_coalesce_by_operation_id() {
    let sink = WakeSink::new();
    let mut owner = OwnerTable::new();
    let id = operation(3, 1);
    owner.register(id);
    let handle = sink.handle(id);

    assert!(handle.wake());
    assert!(!handle.wake());
    assert!(owner.dispatch_one(&sink, false));
    assert!(!owner.dispatch_one(&sink, false));
}

#[test]
fn stale_generation_and_prior_runtime_incarnation_are_rejected() {
    let old_sink = WakeSink::new();
    let old_handle = old_sink.handle(operation(4, 1));
    let new_sink = WakeSink::new();
    let mut owner = OwnerTable::new();
    let retired = operation(5, 1);
    let current = operation(5, 2);
    owner.register(retired);
    owner.retire(retired);
    owner.register(current);

    assert!(old_handle.wake());
    assert!(!owner.dispatch_one(&new_sink, false));
    let stale = new_sink.handle(retired);
    assert!(stale.wake());
    assert!(!owner.dispatch_one(&new_sink, false));
    assert_eq!(owner.states[&current], OperationState::Waiting);
}

#[test]
fn completion_and_cancellation_each_have_one_winning_transition() {
    let mut owner = OwnerTable::new();
    let completed = operation(6, 1);
    let cancelled = OperationId {
        slot: 3,
        ..operation(6, 2)
    };
    owner.register(completed);
    owner.register(cancelled);

    assert!(owner.terminal(completed, OperationState::Completed));
    assert!(!owner.terminal(completed, OperationState::Cancelled));
    assert!(owner.terminal(cancelled, OperationState::Cancelled));
    assert!(!owner.terminal(cancelled, OperationState::Completed));
    assert_eq!(owner.states[&completed], OperationState::Completed);
    assert_eq!(owner.states[&cancelled], OperationState::Cancelled);
}

#[test]
fn closed_or_destroyed_sink_makes_retained_wake_handles_inert() {
    let sink = WakeSink::new();
    let handle = sink.handle(operation(7, 1));
    sink.close();
    assert!(!handle.wake());

    drop(sink);
    assert!(!handle.wake());
}
