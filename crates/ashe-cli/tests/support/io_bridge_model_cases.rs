use super::*;
use std::sync::Barrier;
use std::thread;

fn sink_with_operation() -> (Arc<WakeSink>, u64, u64) {
    let sink = Arc::new(WakeSink {
        incarnation: 1,
        state: Mutex::new(SinkState {
            closed: false,
            failed: false,
            next_group: 2,
            next_operation: 2,
            groups: HashMap::from([(1, 1)]),
            operations: HashMap::from([(
                1,
                Operation {
                    id: OperationId {
                        runtime_incarnation: 1,
                        group: 1,
                        slot: 0,
                        generation: 1,
                    },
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
            )]),
            #[cfg(feature = "http")]
            http_results: HashMap::new(),
            operation_ids: HashSet::from([OperationId {
                runtime_incarnation: 1,
                group: 1,
                slot: 0,
                generation: 1,
            }]),
            pending: VecDeque::new(),
            interrupt_pending: false,
        }),
        changed: Condvar::new(),
    });
    #[cfg(io2_bench_instrumentation)]
    io2_metrics::operation_added();
    (sink, 1, 1)
}

#[test]
fn coalesces_duplicate_readiness_until_owner_takes_it() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_PENDING
    );
    assert_eq!(notify(&sink, operation, 1), STATUS_OK);
    assert_eq!(notify(&sink, operation, 1), STATUS_DUPLICATE);
    assert_eq!(sink.pending_count(), 1);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_READY);
    assert_eq!(take_event(&sink, operation), 0);
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_PENDING
    );
    assert_eq!(notify(&sink, operation, 1), STATUS_OK);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_READY);
}

#[test]
fn per_operation_coalescing_does_not_starve_another_operation() {
    let (sink, group, first) = sink_with_operation();
    let second = operation_register(&sink, group, 1, 1).unwrap();
    assert_eq!(
        operation_poll_or_register(&sink, first),
        STATUS_POLL_PENDING
    );
    assert_eq!(
        operation_poll_or_register(&sink, second),
        STATUS_POLL_PENDING
    );
    assert_eq!(notify(&sink, first, 1), STATUS_OK);
    for _ in 0..8 {
        assert_eq!(notify(&sink, first, 1), STATUS_DUPLICATE);
    }
    assert_eq!(notify(&sink, second, 2), STATUS_OK);
    {
        let state = lock_sink(&sink);
        assert!(state.pending.len() <= state.operations.len());
    }
    assert_eq!(next_event(&sink), first);
    assert_eq!(take_event(&sink, first), EVENT_READY);
    assert_eq!(next_event(&sink), second);
    assert_eq!(take_event(&sink, second), EVENT_COMPLETE);
}

#[test]
fn poll_or_register_retains_wake_before_park_and_rearms_without_losing_races() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(notify(&sink, operation, 1), STATUS_OK);
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_READY
    );
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_PENDING
    );

    let barrier = Arc::new(Barrier::new(2));
    let producer = {
        let sink = Arc::clone(&sink);
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier.wait();
            notify(&sink, operation, 1)
        })
    };
    barrier.wait();
    assert_eq!(producer.join().unwrap(), STATUS_OK);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_READY);
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_PENDING
    );
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_PENDING
    );
    assert_eq!(notify(&sink, operation, 1), STATUS_OK);
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_READY
    );
}

#[test]
fn readiness_during_pending_poll_is_requeued_for_the_dispatcher() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_PENDING
    );
    assert_eq!(notify(&sink, operation, 1), STATUS_OK);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_READY);

    // The provider is still pending, but a new wake arrived while it was polled.
    assert_eq!(notify(&sink, operation, 1), STATUS_OK);
    assert_eq!(sink.pending_count(), 0);
    assert_eq!(
        operation_rearm_after_pending(&sink, operation),
        STATUS_POLL_READY
    );
    assert_eq!(sink.pending_count(), 1);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_READY);
}

#[test]
fn nonblocking_event_drain_preserves_fifo_and_interrupts() {
    let (sink, group, first) = sink_with_operation();
    let second = operation_register(&sink, group, 1, 1).unwrap();
    assert_eq!(try_next_event(&sink), 0);
    assert_eq!(
        operation_poll_or_register(&sink, first),
        STATUS_POLL_PENDING
    );
    assert_eq!(notify(&sink, first, 1), STATUS_OK);
    assert_eq!(notify(&sink, second, 2), STATUS_OK);
    assert_eq!(try_next_event(&sink), first);
    assert_eq!(take_event(&sink, first), EVENT_READY);
    assert_eq!(try_next_event(&sink), second);
    assert_eq!(take_event(&sink, second), EVENT_COMPLETE);
    assert_eq!(interrupt(&sink), STATUS_OK);
    assert_eq!(try_next_event(&sink), EVENT_INTERRUPT);
    assert_eq!(try_next_event(&sink), 0);
}

#[test]
fn wake_and_poll_registration_linearize_in_either_order() {
    let (sink, _, operation) = sink_with_operation();
    let barrier = Arc::new(Barrier::new(3));
    let (poll_tx, poll_rx) = std::sync::mpsc::channel();
    let (wake_tx, wake_rx) = std::sync::mpsc::channel();
    let poller = {
        let sink = Arc::clone(&sink);
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier.wait();
            poll_tx
                .send(operation_poll_or_register(&sink, operation))
                .unwrap();
        })
    };
    let producer = {
        let sink = Arc::clone(&sink);
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier.wait();
            wake_tx.send(notify(&sink, operation, 1)).unwrap();
        })
    };
    barrier.wait();
    let poll = poll_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    let wake = wake_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    poller.join().unwrap();
    producer.join().unwrap();
    assert_eq!(wake, STATUS_OK);
    assert!(matches!(poll, STATUS_POLL_PENDING | STATUS_POLL_READY));
    if poll == STATUS_POLL_PENDING {
        assert_eq!(next_event(&sink), operation);
        assert_eq!(take_event(&sink, operation), EVENT_READY);
    }
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_PENDING
    );
}

#[test]
fn wake_during_provider_poll_is_observed_before_owner_parks_again() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_PENDING
    );
    let provider_poll = Arc::new(Barrier::new(2));
    let (wake_tx, wake_rx) = std::sync::mpsc::channel();
    let producer = {
        let sink = Arc::clone(&sink);
        let provider_poll = Arc::clone(&provider_poll);
        thread::spawn(move || {
            provider_poll.wait();
            wake_tx.send(notify(&sink, operation, 1)).unwrap();
        })
    };
    provider_poll.wait();
    assert_eq!(
        wake_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap(),
        STATUS_OK
    );
    producer.join().unwrap();
    assert_eq!(
        operation_rearm_after_pending(&sink, operation),
        STATUS_POLL_READY
    );
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_READY);
    assert_eq!(
        operation_rearm_after_pending(&sink, operation),
        STATUS_POLL_PENDING
    );
}

#[test]
fn completion_and_cancellation_have_one_terminal_winner() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(operation_cancel(&sink, operation), STATUS_CANCEL_WON);
    assert_eq!(notify(&sink, operation, 2), STATUS_CANCEL_WON);
    assert_eq!(notify(&sink, operation, 3), STATUS_OK);
    assert_eq!(notify(&sink, operation, 3), STATUS_DUPLICATE);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_CANCELLED);

    let (sink, _, operation) = sink_with_operation();
    assert_eq!(notify(&sink, operation, 2), STATUS_OK);
    assert_eq!(operation_cancel(&sink, operation), STATUS_COMPLETE_WON);
    assert_eq!(notify(&sink, operation, 3), STATUS_COMPLETE_WON);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_COMPLETE);
}

#[test]
fn operation_retirement_drops_old_wakes_without_dereferencing_owner_data() {
    let (sink, group, operation) = sink_with_operation();
    assert_eq!(notify(&sink, operation, 2), STATUS_OK);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_COMPLETE);
    assert_eq!(operation_retire(&sink, operation), STATUS_OK);
    assert_eq!(notify(&sink, operation, 1), STATUS_STALE);
    assert_eq!(group, 1);
}

#[test]
fn identity_indexes_reject_live_reuse_and_release_group_counts_on_retire() {
    let (sink, group, operation) = sink_with_operation();
    assert!(operation_register(&sink, group, 0, 1).is_err());
    assert_eq!(group_destroy(&sink, group), STATUS_FAILED);
    assert_eq!(notify(&sink, operation, 2), STATUS_OK);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_COMPLETE);
    assert_eq!(operation_retire(&sink, operation), STATUS_OK);
    {
        let state = lock_sink(&sink);
        assert!(state.operation_ids.is_empty());
        assert_eq!(state.groups.get(&group), Some(&0));
    }
    assert_eq!(group_destroy(&sink, group), STATUS_OK);
}

#[test]
fn retirement_lazily_discards_stale_pending_cookie() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(notify(&sink, operation, 2), STATUS_OK);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_COMPLETE);
    lock_sink(&sink).pending.push_back(operation);
    assert_eq!(operation_retire(&sink, operation), STATUS_OK);
    assert_eq!(sink.pending_count(), 1);
    assert_eq!(try_next_event(&sink), 0);
    assert_eq!(sink.pending_count(), 0);
}

#[test]
fn operation_cookie_exhaustion_cannot_alias_sink_control_events() {
    let (sink, group, _) = sink_with_operation();
    {
        let mut state = lock_sink(&sink);
        state.next_operation = EVENT_INTERRUPT - 1;
    }
    assert_eq!(
        operation_register(&sink, group, 1, 2).unwrap(),
        EVENT_INTERRUPT - 1
    );
    assert!(operation_register(&sink, group, 2, 3).is_err());
    assert!(
        lock_sink(&sink)
            .operations
            .contains_key(&(EVENT_INTERRUPT - 1))
    );
}

#[test]
fn old_generation_and_old_runtime_handle_cannot_reach_reused_identity() {
    let (sink, group, old_cookie) = sink_with_operation();
    let old_handle = operation_handle(&Arc::clone(&sink), old_cookie).unwrap();
    assert_eq!(notify(&sink, old_cookie, 2), STATUS_OK);
    assert_eq!(next_event(&sink), old_cookie);
    assert_eq!(take_event(&sink, old_cookie), EVENT_COMPLETE);
    assert_eq!(operation_retire(&sink, old_cookie), STATUS_OK);

    let new_cookie = operation_register(&sink, group, 0, 2).unwrap();
    assert_ne!(old_cookie, new_cookie);
    assert_eq!(notify(&sink, old_cookie, 2), STATUS_STALE);
    assert_eq!(notify(&sink, new_cookie, 2), STATUS_OK);
    assert_eq!(next_event(&sink), new_cookie);
    assert_eq!(take_event(&sink, new_cookie), EVENT_COMPLETE);
    assert_eq!(operation_retire(&sink, new_cookie), STATUS_OK);
    let producer = producer_handle(old_handle).unwrap();
    assert_eq!(notify(&sink, producer.operation, 2), STATUS_STALE);
    let new_runtime = Arc::new(WakeSink {
        incarnation: 2,
        state: Mutex::new(SinkState {
            closed: false,
            failed: false,
            next_group: 2,
            next_operation: 1,
            groups: HashMap::from([(1, 0)]),
            operations: HashMap::new(),
            #[cfg(feature = "http")]
            http_results: HashMap::new(),
            operation_ids: HashSet::new(),
            pending: VecDeque::new(),
            interrupt_pending: false,
        }),
        changed: Condvar::new(),
    });
    let recycled_cookie = operation_register(&new_runtime, group, 0, 2).unwrap();
    assert_eq!(recycled_cookie, old_cookie);
    assert_eq!(
        producer_call(old_handle, STATUS_PANIC, |old| {
            notify(&old.sink.upgrade().unwrap(), old.operation, 2)
        }),
        STATUS_STALE
    );
    assert!(matches!(
        lock_sink(&new_runtime)
            .operations
            .get(&recycled_cookie)
            .unwrap()
            .terminal,
        Terminal::Pending
    ));
    assert_eq!(ashe_io_wake_handle_release(old_handle), STATUS_OK);
}

#[test]
fn simultaneous_completion_and_cancel_ack_publish_one_terminal() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(operation_cancel(&sink, operation), STATUS_CANCEL_WON);
    let barrier = Arc::new(Barrier::new(3));
    let completed = {
        let sink = Arc::clone(&sink);
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier.wait();
            notify(&sink, operation, 2)
        })
    };
    let cancelled = {
        let sink = Arc::clone(&sink);
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier.wait();
            notify(&sink, operation, 3)
        })
    };
    barrier.wait();
    let complete_status = completed.join().unwrap();
    let cancel_status = cancelled.join().unwrap();
    assert_eq!(complete_status, STATUS_CANCEL_WON);
    assert!(matches!(cancel_status, STATUS_OK | STATUS_DUPLICATE));
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_CANCELLED);
}

#[test]
fn completion_committed_before_cancel_cannot_be_replaced() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(notify(&sink, operation, 2), STATUS_OK);
    assert_eq!(operation_cancel(&sink, operation), STATUS_COMPLETE_WON);
    assert_eq!(notify(&sink, operation, 3), STATUS_COMPLETE_WON);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_COMPLETE);
    assert_eq!(take_event(&sink, operation), 0);
}

#[test]
fn cancellation_requested_before_completion_requires_ack_before_retire() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(operation_cancel(&sink, operation), STATUS_CANCEL_WON);
    assert_eq!(notify(&sink, operation, 2), STATUS_CANCEL_WON);
    assert_eq!(operation_retire(&sink, operation), STATUS_FAILED);
    assert_eq!(notify(&sink, operation, 3), STATUS_OK);
    assert_eq!(operation_retire(&sink, operation), STATUS_FAILED);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_CANCELLED);
    assert_eq!(operation_retire(&sink, operation), STATUS_OK);
    assert_eq!(notify(&sink, operation, 2), STATUS_STALE);
}

#[test]
fn readiness_pending_owner_poll_still_accepts_cancel_ack() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_PENDING
    );
    assert_eq!(notify(&sink, operation, 1), STATUS_OK);
    assert_eq!(operation_cancel(&sink, operation), STATUS_CANCEL_WON);
    assert_eq!(notify(&sink, operation, 3), STATUS_DUPLICATE);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_READY | EVENT_CANCELLED);
    assert_eq!(operation_retire(&sink, operation), STATUS_OK);
}

#[test]
fn cancel_request_and_completion_race_has_one_linearized_winner() {
    let (sink, _, operation) = sink_with_operation();
    let barrier = Arc::new(Barrier::new(3));
    let (cancel_tx, cancel_rx) = std::sync::mpsc::channel();
    let (complete_tx, complete_rx) = std::sync::mpsc::channel();
    let cancel_thread = {
        let sink = Arc::clone(&sink);
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier.wait();
            cancel_tx.send(operation_cancel(&sink, operation)).unwrap();
        })
    };
    let completion_thread = {
        let sink = Arc::clone(&sink);
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier.wait();
            complete_tx.send(notify(&sink, operation, 2)).unwrap();
        })
    };
    barrier.wait();
    let cancel = cancel_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    let complete = complete_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    cancel_thread.join().unwrap();
    completion_thread.join().unwrap();

    match (cancel, complete) {
        (STATUS_CANCEL_WON, STATUS_CANCEL_WON) => {
            assert_eq!(notify(&sink, operation, 3), STATUS_OK);
            assert_eq!(next_event(&sink), operation);
            assert_eq!(take_event(&sink, operation), EVENT_CANCELLED);
        }
        (STATUS_COMPLETE_WON, STATUS_OK) => {
            assert_eq!(notify(&sink, operation, 3), STATUS_COMPLETE_WON);
            assert_eq!(next_event(&sink), operation);
            assert_eq!(take_event(&sink, operation), EVENT_COMPLETE);
        }
        observed => panic!("invalid terminal race result: {observed:?}"),
    }
    assert_eq!(operation_retire(&sink, operation), STATUS_OK);
}

#[test]
fn completion_during_owner_drain_coalesces_into_the_pending_event() {
    let (sink, _, operation) = sink_with_operation();
    assert_eq!(
        operation_poll_or_register(&sink, operation),
        STATUS_POLL_PENDING
    );
    assert_eq!(notify(&sink, operation, 1), STATUS_OK);
    let barrier = Arc::new(Barrier::new(2));
    let producer = {
        let sink = Arc::clone(&sink);
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            barrier.wait();
            notify(&sink, operation, 2)
        })
    };
    assert_eq!(next_event(&sink), operation);
    barrier.wait();
    assert_eq!(producer.join().unwrap(), STATUS_DUPLICATE);
    assert_eq!(take_event(&sink, operation), EVENT_READY | EVENT_COMPLETE);
    assert_eq!(lock_sink(&sink).pending.len(), 0);
}

#[test]
fn retained_callback_reference_survives_owner_close_without_touching_queue_memory() {
    let owner = sink_create().unwrap();
    let sink = owner_handle(owner).unwrap();
    let group = group_create(&sink).unwrap();
    let operation = operation_register(&sink, group, 7, 1).unwrap();
    let handle = operation_handle(&sink, operation).unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let callback = {
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            producer_call(handle, STATUS_PANIC, |producer| {
                let callback_sink = producer.sink.upgrade().unwrap();
                barrier.wait();
                barrier.wait();
                notify(&callback_sink, producer.operation, 2)
            })
        })
    };
    barrier.wait();
    assert_eq!(notify(&sink, operation, 2), STATUS_OK);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_COMPLETE);
    assert_eq!(operation_retire(&sink, operation), STATUS_OK);
    assert_eq!(group_destroy(&sink, group), STATUS_OK);
    assert_eq!(sink_close(owner, &sink), STATUS_OK);
    barrier.wait();
    assert_eq!(callback.join().unwrap(), STATUS_CLOSED);
    assert_eq!(ashe_io_wake_handle_release(handle), STATUS_OK);
    assert_eq!(Arc::strong_count(&sink), 1);
}

#[test]
fn last_handle_release_waits_for_an_in_flight_callback_reference() {
    let owner = sink_create().unwrap();
    let sink = owner_handle(owner).unwrap();
    let group = group_create(&sink).unwrap();
    let operation = operation_register(&sink, group, 9, 1).unwrap();
    let handle = operation_handle(&sink, operation).unwrap();
    let entered = Arc::new(Barrier::new(2));
    let proceed = Arc::new(Barrier::new(2));
    let callback = {
        let entered = Arc::clone(&entered);
        let proceed = Arc::clone(&proceed);
        thread::spawn(move || {
            producer_call(handle, STATUS_PANIC, |producer| {
                entered.wait();
                proceed.wait();
                let Some(callback_sink) = producer.sink.upgrade() else {
                    return STATUS_CLOSED;
                };
                notify(&callback_sink, producer.operation, 2)
            })
        })
    };

    entered.wait();
    assert_eq!(ashe_io_wake_handle_release(handle), STATUS_OK);
    proceed.wait();
    assert_eq!(callback.join().unwrap(), STATUS_OK);
    assert_eq!(next_event(&sink), operation);
    assert_eq!(take_event(&sink, operation), EVENT_COMPLETE);
    assert_eq!(operation_retire(&sink, operation), STATUS_OK);
    assert_eq!(group_destroy(&sink, group), STATUS_OK);
    assert_eq!(sink_close(owner, &sink), STATUS_OK);
}

#[test]
fn panic_after_partial_owner_mutation_fails_closed_without_unwinding_to_c() {
    let owner = sink_create().unwrap();
    let result = owner_call(owner, STATUS_PANIC, |sink| -> i32 {
        lock_sink(&sink).groups.insert(999, 0);
        panic!("injected panic after partial state mutation");
    });
    assert_eq!(result, STATUS_PANIC);
    let sink = owner_handle(owner).unwrap();
    assert_eq!(next_event(&sink), EVENT_FAILED);
    lock_registry().handles.remove(&owner);
}

#[test]
fn ffi_panic_guard_catches_and_marks_sink_failed() {
    let (sink, _, _) = sink_with_operation();
    let result = catch_unwind(AssertUnwindSafe(|| -> i32 {
        panic!("intentional bridge boundary test panic")
    }));
    assert!(result.is_err());
    fail_sink(&sink);
    assert_eq!(next_event(&sink), EVENT_FAILED);
}
