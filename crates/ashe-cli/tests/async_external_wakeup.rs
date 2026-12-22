mod common;

use common::assert_ffi_sanitized_execution;
use std::process::Command;

const C_FIXTURE: &str = r#"
#include <pthread.h>
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <unistd.h>

extern uint64_t ashe_io_register_current(void (*cancel)(void *, uint64_t), void *context);
extern void ashe_io_wake_complete(void *queue, uint64_t token);
extern void ashe_io_wake_cancelled(void *queue, uint64_t token);
extern void ashe_io_retire(void *queue, uint64_t token);
extern void *ashe_io_current_queue(void);
extern void ashe_io_test_set_wakeup_hooks(void (*prepare_await)(void *, void *, uint32_t),
                                          void (*finish_operation)(void *, uint32_t));

typedef struct {
    void *queue;
    uint64_t token;
    uint32_t slot;
    int mode;
    int joined;
    uint64_t observed_root_wait_calls;
    pthread_t thread;
} FixtureJob;

static FixtureJob jobs[8];
static size_t job_count;
static pthread_t owner;
static int owner_set;
static int cancellation_count;
static pthread_mutex_t fixture_gate_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t fixture_gate_changed = PTHREAD_COND_INITIALIZER;
static int sibling_woke;
static int owner_state_before_own_wake = -1;
static uint64_t root_wait_calls_observed;
static AsheIoQueue *previous_queues[8];
static uint64_t previous_tokens[8];
static pthread_mutex_t race_gate_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t race_gate_changed = PTHREAD_COND_INITIALIZER;
static void *race_target_queue;
static uint32_t race_target_slot;
static int race_waiter_arrived;
static int race_producer_arrived;
static int race_prepare_classified;
static int race_prepare_holds_awaited;
static int duplicate_wakes_arrived;
static pthread_mutex_t duplicate_wakes_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t duplicate_wakes_changed = PTHREAD_COND_INITIALIZER;

static void race_gate(void *queue, uint32_t slot) {
    if (queue != race_target_queue || slot != race_target_slot) return;
    pthread_mutex_lock(&race_gate_mutex);
    int *arrived = pthread_equal(owner, pthread_self())
        ? &race_waiter_arrived : &race_producer_arrived;
    if (*arrived) {
        pthread_mutex_unlock(&race_gate_mutex);
        return;
    }
    *arrived = 1;
    pthread_cond_broadcast(&race_gate_changed);
    while (!race_waiter_arrived || !race_producer_arrived)
        pthread_cond_wait(&race_gate_changed, &race_gate_mutex);
    pthread_mutex_unlock(&race_gate_mutex);
}

static void race_prepare_gate(void *waiter_group, void *queue, uint32_t slot) {
    if (queue == race_target_queue && slot == race_target_slot && waiter_group == queue) abort();
    if (queue != race_target_queue || slot != race_target_slot) return;
    int locked = pthread_mutex_trylock(&((AsheIoQueue *)queue)->mutex);
    if (locked == 0) pthread_mutex_unlock(&((AsheIoQueue *)queue)->mutex);
    else if (locked != EBUSY) abort();
    pthread_mutex_lock(&race_gate_mutex);
    race_prepare_holds_awaited = locked == EBUSY;
    race_prepare_classified = 1;
    pthread_cond_broadcast(&race_gate_changed);
    pthread_mutex_unlock(&race_gate_mutex);
    if (!race_prepare_holds_awaited) {
        race_gate(queue, slot);
        volatile enum AsheIoState observed = ((AsheIoQueue *)queue)->slots[slot].state;
        (void)observed;
    }
}

static void race_finish_gate(void *queue, uint32_t slot) {
    if (queue != race_target_queue || slot != race_target_slot) return;
    pthread_mutex_lock(&race_gate_mutex);
    while (!race_prepare_classified)
        pthread_cond_wait(&race_gate_changed, &race_gate_mutex);
    int prepare_holds_awaited = race_prepare_holds_awaited;
    pthread_mutex_unlock(&race_gate_mutex);
    if (!prepare_holds_awaited) race_gate(queue, slot);
}

static void *duplicate_complete(void *opaque) {
    FixtureJob *job = opaque;
    pthread_mutex_lock(&duplicate_wakes_mutex);
    duplicate_wakes_arrived++;
    pthread_cond_broadcast(&duplicate_wakes_changed);
    while (duplicate_wakes_arrived != 2)
        pthread_cond_wait(&duplicate_wakes_changed, &duplicate_wakes_mutex);
    pthread_mutex_unlock(&duplicate_wakes_mutex);
    ashe_io_wake_complete(job->queue, job->token);
    return NULL;
}

static void cancel_job(void *opaque, uint64_t token) {
    FixtureJob *job = opaque;
    cancellation_count++;
    AsheIoQueue *queue = job->queue;
    pthread_mutex_lock(&queue->mutex);
    pthread_cond_broadcast(&queue->changed);
    pthread_mutex_unlock(&queue->mutex);
    if (pthread_join(job->thread, NULL) != 0) abort();
    job->joined = 1;
    ashe_io_wake_cancelled(job->queue, token);
    ashe_io_retire(job->queue, token);
}

static void *wake_job(void *opaque) {
    FixtureJob *job = opaque;
    AsheIoQueue *queue = job->queue;
    pthread_mutex_lock(&queue->mutex);
    while (queue->slots[job->slot].state == ASHE_IO_WAITING &&
           (job->mode == 5
                ? queue->root_wait_calls == 0
                : job->mode == 4 ? !queue->slots[job->slot].park_requested
                                 : !queue->slots[job->slot].parked)) {
        if (job->mode == 7 && queue->slots[0].parked &&
            queue->slots[0].operation_owned) break;
        pthread_cond_wait(&queue->changed, &queue->mutex);
    }
    if (job->mode == 3) {
        while (queue->slots[job->slot].state != ASHE_IO_CANCEL_REQUESTED &&
               queue->slots[job->slot].state != ASHE_IO_COMPLETE) {
            pthread_cond_wait(&queue->changed, &queue->mutex);
        }
    }
    if (job->mode == 8) {
        while (queue->slots[job->slot].state != ASHE_IO_CANCEL_REQUESTED &&
               queue->slots[job->slot].state != ASHE_IO_COMPLETE) {
            pthread_cond_wait(&queue->changed, &queue->mutex);
        }
    }
    int cancelled = queue->slots[job->slot].state == ASHE_IO_CANCEL_REQUESTED;
    if (job->mode == 9) {
        pthread_mutex_unlock(&queue->mutex);
        duplicate_wakes_arrived = 0;
        pthread_t duplicate;
        if (pthread_create(&duplicate, NULL, duplicate_complete, job) != 0) abort();
        (void)duplicate_complete(job);
        if (pthread_join(duplicate, NULL) != 0) abort();
        ashe_io_retire(job->queue, job->token);
        return NULL;
    }
    if (job->mode == 7) {
        pthread_mutex_unlock(&queue->mutex);
        ashe_io_wake_complete(job->queue, job->token);
        pthread_mutex_lock(&fixture_gate_mutex);
        sibling_woke = 1;
        pthread_cond_broadcast(&fixture_gate_changed);
        pthread_mutex_unlock(&fixture_gate_mutex);
        ashe_io_retire(job->queue, job->token);
        return NULL;
    }
    if (job->mode == 6) {
        pthread_mutex_unlock(&queue->mutex);
        pthread_mutex_lock(&fixture_gate_mutex);
        while (!sibling_woke) pthread_cond_wait(&fixture_gate_changed, &fixture_gate_mutex);
        pthread_mutex_unlock(&fixture_gate_mutex);
        pthread_mutex_lock(&queue->mutex);
        owner_state_before_own_wake = queue->slots[0].state;
        pthread_mutex_unlock(&queue->mutex);
        ashe_io_wake_complete(job->queue, job->token);
        ashe_io_retire(job->queue, job->token);
        return NULL;
    }
    if (job->mode == 8) {
        pthread_mutex_unlock(&queue->mutex);
        if (cancelled) ashe_io_wake_complete(job->queue, job->token);
        ashe_io_retire(job->queue, job->token);
        return NULL;
    }
    if (job->mode == 5) {
        job->observed_root_wait_calls = queue->root_wait_calls;
        root_wait_calls_observed = queue->root_wait_calls;
    }
    pthread_mutex_unlock(&queue->mutex);
    if (cancelled) return NULL;
    ashe_io_wake_complete(job->queue, job->token);
    ashe_io_wake_complete(job->queue, job->token);
    ashe_io_wake_complete(job->queue, job->token - (UINT64_C(1) << 32));
    ashe_io_retire(job->queue, job->token);
    return NULL;
}

int64_t fixture_begin(int64_t mode) {
    if (!owner_set) {
        owner = pthread_self();
        owner_set = 1;
    }
    AsheIoQueue *queue = ashe_io_current_queue();
    uint64_t token = ashe_io_register_current(cancel_job, NULL);
    uint32_t slot = (uint32_t)token;
    if (previous_tokens[slot] != 0) {
        ashe_io_wake_complete(previous_queues[slot], previous_tokens[slot]);
    }
    previous_queues[slot] = queue;
    previous_tokens[slot] = token;
    if (mode == 2) {
        ashe_io_wake_complete(queue, token);
        ashe_io_wake_complete(queue, token);
        ashe_io_wake_complete(queue, token - (UINT64_C(1) << 32));
        ashe_io_retire(queue, token);
        return (int64_t)token;
    }
    if (job_count == sizeof(jobs) / sizeof(jobs[0])) abort();
    FixtureJob *job = &jobs[job_count++];
    job->queue = queue;
    job->token = token;
    job->slot = (uint32_t)token;
    job->mode = (int)mode;
    job->joined = 0;
    // The callback context is stable until fixture_join joins every controller.
    if (pthread_mutex_lock(&queue->mutex) != 0) abort();
    queue->slots[job->slot].cancel_context = job;
    if (pthread_mutex_unlock(&queue->mutex) != 0) abort();
    if (pthread_create(&job->thread, NULL, wake_job, job) != 0) abort();
    return (int64_t)token;
}

int64_t fixture_join(void) {
    for (size_t index = 0; index < job_count; ++index) {
        if (!jobs[index].joined) pthread_join(jobs[index].thread, NULL);
    }
    return owner_set && pthread_equal(owner, pthread_self()) &&
                   cancellation_count == 0
               ? 1
               : 0;
}

int64_t fixture_arm_timeout(void) {
    alarm(5);
    return 0;
}

int64_t fixture_cancelled(void) {
    for (size_t index = 0; index < job_count; ++index) {
        if (!jobs[index].joined) pthread_join(jobs[index].thread, NULL);
    }
    return owner_set && pthread_equal(owner, pthread_self()) && cancellation_count == 1 ? 1 : 0;
}

int64_t fixture_root_wait_calls(void) { return (int64_t)root_wait_calls_observed; }
int64_t fixture_owner_wait_preserved(void) {
    return owner_state_before_own_wake == ASHE_IO_WAITING ? 1 : 0;
}
int64_t fixture_live_queues(void) { return (int64_t)ashe_io_test_live_queues; }

static void *complete_direct_operation(void *opaque) {
    FixtureJob *job = opaque;
    ashe_io_wake_complete(job->queue, job->token);
    ashe_io_retire(job->queue, job->token);
    return NULL;
}

int64_t fixture_cross_group_wakeup(void) {
    owner = pthread_self();
    owner_set = 1;
    AsheIoTaskId saved_task = current_task;
    int outer_frame = 0;
    int awaited_frame = 0;
    int waiter_frame = 0;
    AsheIoQueue *outer = ashe_io_queue_create(2);
    ashe_io_queue_start(outer, 0, &outer_frame);
    ashe_io_queue_start(outer, 1, &awaited_frame);
    AsheIoSlot *awaited = &outer->slots[1];
    awaited->generation = 1;
    awaited->state = ASHE_IO_WAITING;
    awaited->operation_owned = true;
    awaited->operation_pending = true;
    AsheIoQueue *inner = ashe_io_queue_create(1);
    ashe_io_queue_start(inner, 0, &waiter_frame);

    FixtureJob producer = {.queue = outer, .token = (UINT64_C(1) << 32) | 1};
    race_target_queue = outer;
    race_target_slot = 1;
    race_waiter_arrived = 0;
    race_producer_arrived = 0;
    race_prepare_classified = 0;
    race_prepare_holds_awaited = 0;
    ashe_io_test_set_wakeup_hooks(race_prepare_gate, race_finish_gate);
    if (pthread_create(&producer.thread, NULL, complete_direct_operation, &producer) != 0)
        abort();
    (void)ashe_io_prepare_park(&waiter_frame, &awaited_frame);
    if (pthread_join(producer.thread, NULL) != 0) abort();
    ashe_io_test_set_wakeup_hooks(NULL, NULL);

    bool race_exercised = race_prepare_classified &&
        (race_prepare_holds_awaited || (race_waiter_arrived && race_producer_arrived));
    bool resumed = race_exercised &&
                   (inner->slots[0].state == ASHE_IO_READY ||
                    inner->slots[0].state == ASHE_IO_RUNNING);
    ashe_io_queue_finish(outer, 1, 1);
    ashe_io_queue_finish(inner, 0, 1);
    ashe_io_queue_destroy(inner);
    ashe_io_queue_finish(outer, 0, 1);
    ashe_io_queue_destroy(outer);
    current_task = saved_task;
    return resumed ? 1 : 0;
}
"#;

#[test]
fn external_wakeup_resumes_nested_awaits_on_owner_thread() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
}
async fn ready() -> Int { return 1 }
async fn waiting(mode: copy Int) -> Int {
    const token = unsafe { fixture_begin(mode) }
    return await ready()
}
async fn outer() {
    const first = await waiting(1)
    const after_park = await waiting(1)
    const before_park = await waiting(2)
    const during_park = await waiting(4)
    print(first + after_park + before_park + during_park)
}
async fn cpu_only() { print("cpu") }
fn main() {
    taskgroup {
        async const cpu = cpu_only()
        async const child = outer()
    }
    print(unsafe { fixture_join() })
}
"#;
    let ast = ashe_parser::parse(source).expect("IO1 consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("IO1 consumer type-checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("IO1 consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("IO1 consumer emits native coroutines and taskgroup");
    assert!(llvm_ir.contains("call i1 @ashe_io_prepare_park(ptr"));
    assert!(llvm_ir.contains("ashe_io_queue_next"));
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "cpu\n4\n1\n");
}

#[test]
fn external_wakeup_preserves_typed_error_propagation() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
}
async fn ready() -> Int { return 1 }
enum Failure { case failed }
async fn fail_after_wake() throws Failure -> Int {
    const token = unsafe { fixture_begin(1) }
    const value = await ready()
    throw Failure.failed()
}
fn main() {
    do {
        taskgroup { async const child = fail_after_wake() }
    } catch error {
        print("caught")
    }
    print(unsafe { fixture_join() })
}
"#;
    let ast = ashe_parser::parse(source).expect("typed wake consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("typed wake consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("typed wake consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("typed wake consumer emits");
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "caught\n1\n");
}

#[test]
fn cancellation_waits_for_external_acknowledgement_before_cleanup() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_cancelled() -> Int
}

async fn ready() -> Int { return 1 }
async fn waiting(value: own String) {
    const token = unsafe { fixture_begin(3) }
    const result = await ready()
    print(value)
    print(result)
}
async fn complete_before_error() {
    const token = unsafe { fixture_begin(2) }
    const result = await ready()
    print("completed but not awaited")
}
enum Failure { case failed }
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    do {
        taskgroup {
            async const pending = waiting("must be cleaned")
            async const completed = complete_before_error()
            async const failed = fail()
        }
    } catch error {
        print("caught")
    }
    print(unsafe { fixture_cancelled() })
}
"#;
    let ast = ashe_parser::parse(source).expect("cancel consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("cancel consumer type-checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("cancel consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("cancel consumer emits cleanup paths");
    assert!(llvm_ir.contains("call void @ashe_io_request_cancel_current()"));
    assert!(llvm_ir.contains("call i32 @ashe_io_queue_wait_current()"));
    assert_ffi_sanitized_execution(
        &llvm_ir,
        C_FIXTURE,
        "completed but not awaited\ncaught\n1\n",
    );
}

#[test]
fn awaiting_completed_child_does_not_park_on_cancelled_sibling() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_cancelled() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 7 }
async fn waiting() {
    const token = unsafe { fixture_begin(3) }
    const value = await ready()
}
async fn early_exit() -> Int {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const first = ready()
        async const pending = waiting()
        return await first
    }
    return 0
}
fn main() {
    taskgroup {
        async const exited = early_exit()
        print(await exited)
    }
    print(unsafe { fixture_cancelled() })
}
"#;
    let llvm_ir = compile_ashe(source);
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "7\n1\n");
}

#[test]
fn resuming_an_earlier_child_restores_its_registration_slot() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 7 }
async fn twice() -> Int {
    const first_token = unsafe { fixture_begin(1) }
    const first = await ready()
    const second_token = unsafe { fixture_begin(2) }
    const second = await ready()
    return first + second
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const first = twice()
        async const later = ready()
        const joined = unsafe { fixture_join() }
        print(joined)
        print(await first)
        print(await later)
    }
}
"#;
    let llvm_ir = compile_ashe(source);
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "1\n14\n7\n");
}

#[test]
fn explicit_main_await_waits_for_external_notification() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_root_wait_calls() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 9 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(5) }
    return await ready()
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const child = waiting()
        print(await child)
    }
    print(unsafe { fixture_join() })
    print(unsafe { fixture_root_wait_calls() })
}
"#;
    let llvm_ir = compile_ashe(source);
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "9\n1\n1\n");
}

#[test]
fn concurrent_duplicate_wakeups_finish_before_operation_retirement() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_live_queues() -> Int
}
async fn pending() -> Int {
    const token = unsafe { fixture_begin(9) }
    return await ready()
}
async fn ready() -> Int { return 42 }
fn main() {
    taskgroup {
        async const child = pending()
        print(await child)
    }
    print(unsafe { fixture_join() })
    print(unsafe { fixture_live_queues() })
}"#;
    let ast = ashe_parser::parse(source).expect("duplicate-wakeup consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("duplicate-wakeup consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("duplicate-wakeup consumer lowers");
    let llvm_ir = ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("duplicate-wakeup consumer emits");
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "42\n1\n0\n");
    assert_ffi_thread_sanitized_execution(&llvm_ir, C_FIXTURE, "42\n1\n0\n");
}

#[test]
fn taskgroup_await_without_async_children_gets_an_owner_slot() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 12 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(9) }
    return await ready()
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup { print(await waiting()) }
    print(unsafe { fixture_join() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "12\n1\n");
}

#[test]
fn cold_future_await_uses_owner_slot_after_completed_sibling() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
}
async fn ready() -> Int { return 18 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(2) }
    return await ready()
}
fn main() {
    taskgroup {
        async const completed = ready()
        print(await waiting())
    }
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "18\n");
}

#[test]
fn cancel_nested_waiter_cancels_inner_external_operation() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_cancelled() -> Int
    fn fixture_arm_timeout() -> Int
    fn fixture_live_queues() -> Int
}

async fn ready() -> Int { return 1 }
async fn waiting() {
    const token = unsafe { fixture_begin(3) }
    const value = await ready()
}
async fn nested() {
    taskgroup { async const child = waiting() }
}
enum Failure { case failed }
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    do {
        taskgroup {
            async const pending = nested()
            async const failed = fail()
        }
    } catch error { print("caught") }
    print(unsafe { fixture_cancelled() })
    print(unsafe { fixture_live_queues() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "caught\n1\n0\n");
}

#[test]
fn completion_after_cancel_request_releases_the_operation_once() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_cancelled() -> Int
    fn fixture_live_queues() -> Int
}
async fn waiting() {
    const token = unsafe { fixture_begin(8) }
    const value = await ready()
}
async fn ready() -> Int { return 1 }
enum Failure { case failed }
async fn fail() throws Failure -> Int { throw Failure.failed() }
fn main() {
    do {
        taskgroup {
            async const pending = waiting()
            async const failed = fail()
        }
    } catch error { print("caught") }
    print(unsafe { fixture_cancelled() })
    print(unsafe { fixture_live_queues() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "caught\n1\n0\n");
}

#[test]
fn nested_taskgroup_wakeup_resumes_outer_owner() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 15 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(1) }
    return await ready()
}
async fn nested() {
    taskgroup {
        async const child = waiting()
        print(await child)
    }
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup { async const outer = nested() }
    print(unsafe { fixture_join() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "15\n1\n");
}

#[test]
fn nested_wakeup_requeues_outer_child_with_completed_sibling() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready() -> Int { return 15 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(1) }
    return await ready()
}
async fn nested() {
    taskgroup {
        async const child = waiting()
        print(await child)
    }
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const outer = nested()
        async const completed = ready()
    }
    print(unsafe { fixture_join() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "15\n1\n");
}

#[test]
fn nested_taskgroup_tracks_multiple_pending_operations() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn ready(value: copy Int) -> Int { return value }
async fn waiting(value: copy Int) -> Int {
    const token = unsafe { fixture_begin(1) }
    return await ready(value)
}
async fn nested() {
    taskgroup {
        async const first = waiting(21)
        async const second = waiting(22)
        print(await first)
        print(await second)
    }
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup { async const outer = nested() }
    print(unsafe { fixture_join() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "21\n22\n1\n");
}

#[test]
fn propagated_await_error_cleans_its_taskgroup_queue() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
    fn fixture_live_queues() -> Int
}
enum Failure { case failed }
async fn fail_after_wake() throws Failure -> Int {
    const token = unsafe { fixture_begin(1) }
    throw Failure.failed()
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    do {
        taskgroup {
            async const child = fail_after_wake()
            const value = try await child
            print(value)
        }
    } catch error { print("caught") }
    print(unsafe { fixture_join() })
    print(unsafe { fixture_live_queues() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "caught\n1\n0\n");
}

#[test]
fn sibling_wakeup_does_not_complete_owner_operation() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_owner_wait_preserved() -> Int
}
async fn ready() -> Int { return 7 }
async fn sibling() {
    const token = unsafe { fixture_begin(7) }
    const value = await ready()
}
async fn owner_operation() -> Int {
    const token = unsafe { fixture_begin(6) }
    return await ready()
}
fn main() {
    taskgroup {
        async const child = sibling()
        print(await owner_operation())
    }
    print(unsafe { fixture_owner_wait_preserved() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "7\n1\n");
}

#[test]
fn root_await_preserves_nested_dispatcher_ready_work() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
}
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(1) }
    return await ready()
}
async fn ready() -> Int { return 23 }
async fn nested() -> Int {
    taskgroup { async const child = waiting() }
    return 23
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup { print(await nested()) }
    print(unsafe { fixture_join() })
}
"#;
    assert_ffi_sanitized_execution(&compile_ashe(source), C_FIXTURE, "23\n1\n");
}

#[test]
fn nested_group_await_completion_is_thread_sanitizer_clean() {
    let source = r#"
foreign "C" from "fixture" {
    fn fixture_begin(mode: Int) -> Int
    fn fixture_join() -> Int
    fn fixture_arm_timeout() -> Int
    fn fixture_cross_group_wakeup() -> Int
}
async fn ready() -> Int { return 29 }
async fn waiting() -> Int {
    const token = unsafe { fixture_begin(1) }
    return await ready()
}
fn main() {
    const armed = unsafe { fixture_arm_timeout() }
    taskgroup {
        async const child = waiting()
        taskgroup { print(await child) }
    }
    print(unsafe { fixture_cross_group_wakeup() })
    print(unsafe { fixture_join() })
}
"#;
    let llvm_ir = compile_ashe(source);
    common::assert_generated_llvm_has_sanitizer_hooks(&llvm_ir);
    common::assert_sanitizers_detect_intentional_faults();
    assert_ffi_sanitized_execution(&llvm_ir, C_FIXTURE, "29\n1\n1\n");
    assert_ffi_thread_sanitized_execution(&llvm_ir, C_FIXTURE, "29\n1\n1\n");
}

fn assert_ffi_thread_sanitized_execution(llvm_ir: &str, c_source: &str, expected_stdout: &str) {
    let id = common::NEXT_FILE_ID.fetch_add(1, common::Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!("ashe-tsan-{}-{id}", std::process::id()));
    let llvm_path = stem.with_extension("ll");
    let c_path = stem.with_extension("c");
    let executable_path = stem.with_extension(std::env::consts::EXE_EXTENSION);
    let use_docker = std::env::var_os("ASHE_TSAN_DOCKER").is_some();
    let attributed_ir = common::add_sanitizer_attribute(llvm_ir, "sanitize_thread");
    let tsan_ir = if use_docker {
        attributed_ir.replace("@__stdoutp", "@stdout")
    } else {
        attributed_ir
    };
    std::fs::write(&llvm_path, tsan_ir).expect("write ThreadSanitizer LLVM IR");
    std::fs::write(
        &c_path,
        format!(
            "{}\n{}\n{c_source}",
            include_str!("../src/commands/io_runtime.c"),
            common::IO_BRIDGE_TEST_STUB
        ),
    )
    .expect("write ThreadSanitizer C fixture");

    let compile = if use_docker {
        let mount = format!("{}:/work", std::env::temp_dir().display());
        Command::new("docker")
            .args([
                "run",
                "--rm",
                "-v",
                &mount,
                "ashe-v05-fedora45-v05",
                "clang",
            ])
            .args(["-g", "-DASHE_IO_TESTING", "-O1", "-fsanitize=thread"])
            .args([
                "-fno-omit-frame-pointer",
                "-Wno-override-module",
                "-x",
                "ir",
            ])
            .arg(format!(
                "/work/{}",
                llvm_path.file_name().unwrap().to_string_lossy()
            ))
            .args(["-x", "c"])
            .arg(format!(
                "/work/{}",
                c_path.file_name().unwrap().to_string_lossy()
            ))
            .args(["-pthread", "-o"])
            .arg(format!(
                "/work/{}",
                executable_path.file_name().unwrap().to_string_lossy()
            ))
            .output()
            .expect("run container Clang with ThreadSanitizer")
    } else {
        Command::new("clang")
            .arg("-g")
            .arg("-DASHE_IO_TESTING")
            .arg("-O1")
            .arg("-fsanitize=thread")
            .arg("-fno-omit-frame-pointer")
            .arg("-Wno-override-module")
            .arg("-x")
            .arg("ir")
            .arg(&llvm_path)
            .arg("-x")
            .arg("c")
            .arg(&c_path)
            .arg("-pthread")
            .arg("-o")
            .arg(&executable_path)
            .output()
            .expect("run Clang with ThreadSanitizer")
    };
    assert!(
        compile.status.success(),
        "ThreadSanitizer build failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    for iteration in 0..1 {
        let output = if use_docker {
            let mount = format!("{}:/work", std::env::temp_dir().display());
            Command::new("docker")
                .args(["run", "--rm", "-v", &mount, "ashe-v05-fedora45-v05", "env"])
                .arg("TSAN_OPTIONS=halt_on_error=1:second_deadlock_stack=1")
                .arg(format!(
                    "/work/{}",
                    executable_path.file_name().unwrap().to_string_lossy()
                ))
                .output()
                .expect("run container ThreadSanitizer-instrumented Ashe consumer")
        } else {
            Command::new(&executable_path)
                .env("TSAN_OPTIONS", "halt_on_error=1:second_deadlock_stack=1")
                .output()
                .expect("run ThreadSanitizer-instrumented Ashe consumer")
        };
        assert!(
            output.status.success(),
            "ThreadSanitizer run {iteration} failed:\nstderr: {}\nstdout: {}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected_stdout);
        assert!(output.stderr.is_empty());
    }
    let _ = std::fs::remove_file(executable_path);
    let _ = std::fs::remove_file(llvm_path);
    let _ = std::fs::remove_file(c_path);
}

fn compile_ashe(source: &str) -> String {
    let ast = ashe_parser::parse(source).expect("IO1 regression consumer parses");
    let analysis = ashe_semantics::analyze(source, &ast).expect("IO1 regression consumer checks");
    let program = ashe_ir::lower(&ast, &analysis).expect("IO1 regression consumer lowers");
    ashe_codegen_llvm::emit_with_allocation_tracking(&program)
        .expect("IO1 regression consumer emits")
}
