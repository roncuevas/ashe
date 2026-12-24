use super::*;

fn test_admission(runtime: &Arc<Semaphore>) -> AdmissionPermit {
    let runtime = Arc::clone(runtime)
        .try_acquire_owned()
        .expect("runtime admission");
    let process = process_admission()
        .try_acquire_owned()
        .expect("process admission");
    #[cfg(io2_bench_instrumentation)]
    super::super::io2_metrics::provider_operation_added();
    AdmissionPermit {
        _runtime: runtime,
        _process: process,
        _http_runtime: None,
        _http_process: None,
        _bytes_runtime: None,
        _bytes_process: None,
    }
}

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
        #[cfg(feature = "http")]
        http_admission: Arc::new(Semaphore::new(HTTP_OPERATION_CAPACITY_PER_RUNTIME)),
        #[cfg(feature = "http")]
        http_bytes: Arc::new(Semaphore::new(HTTP_BYTES_PER_RUNTIME)),
        #[cfg(feature = "http")]
        http_client_lease: None,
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
    #[cfg(io2_bench_instrumentation)]
    let live_before = super::super::io2_metrics::provider_get(0);
    assert!(
        driver
            .work
            .try_send(Work::Start {
                operation: 1,
                delay_ms: 0,
                permit: test_admission(&driver.admission),
            })
            .is_ok()
    );

    assert_eq!(enqueue_start(&driver, 2, 1), STATUS_SATURATED);
    assert_eq!(driver.admission.available_permits(), 1);
    assert_eq!(receiver.len(), 1);
    #[cfg(io2_bench_instrumentation)]
    assert_eq!(
        super::super::io2_metrics::provider_get(0),
        live_before + 1,
        "full-queue rejection must not decrement the queued operation's live metric"
    );
    drop(receiver.try_recv().expect("remove the first queued start"));
    #[cfg(io2_bench_instrumentation)]
    assert_eq!(super::super::io2_metrics::provider_get(0), live_before);
    assert_eq!(enqueue_start(&driver, 2, 1), STATUS_OK);
    assert_eq!(receiver.len(), 1);
    #[cfg(io2_bench_instrumentation)]
    assert_eq!(super::super::io2_metrics::provider_get(0), live_before + 1);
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
            permit: test_admission(&unrelated_admission),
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
    #[cfg(io2_bench_instrumentation)]
    super::super::io2_metrics::provider_operation_added();
    state.permits.insert(
        operation,
        AdmissionPermit {
            _runtime: permit,
            _process: process_admission().try_acquire_owned().unwrap(),
            _http_runtime: None,
            _http_process: None,
            _bytes_runtime: None,
            _bytes_process: None,
        },
    );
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
    let (control, mut control_receiver) = tokio_mpsc::channel(control_capacity(capacity).unwrap());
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
        #[cfg(feature = "http")]
        http_admission: Arc::new(Semaphore::new(HTTP_OPERATION_CAPACITY_PER_RUNTIME)),
        #[cfg(feature = "http")]
        http_bytes: Arc::new(Semaphore::new(HTTP_BYTES_PER_RUNTIME)),
        #[cfg(feature = "http")]
        http_client_lease: None,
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
        admission_permits.push(test_admission(&admission));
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
        #[cfg(feature = "http")]
        http_admission: Arc::new(Semaphore::new(HTTP_OPERATION_CAPACITY_PER_RUNTIME)),
        #[cfg(feature = "http")]
        http_bytes: Arc::new(Semaphore::new(HTTP_BYTES_PER_RUNTIME)),
        #[cfg(feature = "http")]
        http_client_lease: None,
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
