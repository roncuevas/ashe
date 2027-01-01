/* Lifetime of a waiter's group while an external producer wakes it.
 * Compiled after io_runtime.c (ASHE_IO_TESTING) and drives its API directly.
 * Usage: runtime_lifetime <scenario> [rounds] */
#include <sched.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

/* A bridge without safe operations. Atomic: several runtimes run at once. */
static _Atomic uint64_t stub_group = 1;
uint32_t ashe_io_bridge_abi_version(void) { return 2; }
uint64_t ashe_io_sink_create(void) { return 1; }
uint64_t ashe_io_sink_group_create(uint64_t owner) { (void)owner; return stub_group++; }
int32_t ashe_io_sink_group_destroy(uint64_t o, uint64_t g) { (void)o; (void)g; return 0; }
uint64_t ashe_io_sink_operation_register(uint64_t o, uint64_t g, uint32_t s, uint32_t n) {
    (void)o; (void)g; (void)s; (void)n; abort(); }
uint64_t ashe_io_sink_operation_handle(uint64_t o, uint64_t p) { (void)o; return p; }
int32_t ashe_io_sink_operation_cancel(uint64_t o, uint64_t p) { (void)o; (void)p; abort(); }
int32_t ashe_io_sink_operation_retire(uint64_t o, uint64_t p) { (void)o; (void)p; abort(); }
int32_t ashe_io_sink_operation_poll_or_register(uint64_t o, uint64_t p) { (void)o; (void)p; abort(); }
int32_t ashe_io_sink_operation_rearm_after_pending(uint64_t o, uint64_t p) { (void)o; (void)p; abort(); }
int32_t ashe_io_sink_operation_complete(uint64_t o, uint64_t p) { (void)o; (void)p; abort(); }
uint64_t ashe_io_sink_next_event(uint64_t o) { (void)o; abort(); }
uint64_t ashe_io_sink_try_next_event(uint64_t o) { (void)o; return 0; }
int32_t ashe_io_sink_take_event(uint64_t o, uint64_t p) { (void)o; (void)p; abort(); }
int32_t ashe_io_sink_interrupt(uint64_t o) { (void)o; return 0; }
int32_t ashe_io_sink_close(uint64_t o) { (void)o; return 0; }
uint64_t ashe_io_wake_handle_retain(uint64_t h) { return h; }
int32_t ashe_io_wake_handle_release(uint64_t h) { (void)h; return 0; }
int32_t ashe_io_wake_notify(uint64_t h, uint32_t e) { (void)h; (void)e; return 0; }

#define CHECK(condition) do { if (!(condition)) { \
    fprintf(stderr, "check failed at line %d: %s\n", __LINE__, #condition); exit(1); } } while (0)

typedef struct {
    AsheIoQueue *queue;
    uint64_t token;
    pthread_t thread;
    bool cancel_joins;
    _Atomic int cancel_calls;
    _Atomic int go;
} Producer;

/* One awaited operation in the runtime root and one child group awaiting it. */
typedef struct {
    uint32_t slot;
    int awaited_frame;
    int waiter_frame;
    AsheIoQueue *inner;
    Producer producer;
} Await;

static pthread_mutex_t gate = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t gate_changed = PTHREAD_COND_INITIALIZER;
static bool held, released, owner_finished, finished_while_held;
static int hook_calls;

static struct timespec deadline_after_ms(long milliseconds) {
    struct timespec at;
    CHECK(clock_gettime(CLOCK_REALTIME, &at) == 0);
    at.tv_nsec += milliseconds * 1000000L;
    at.tv_sec += at.tv_nsec / 1000000000L;
    at.tv_nsec %= 1000000000L;
    return at;
}

/* The producer holds the waiter's group and waits for the owner to get past it.
 * With the fix the owner cannot, so the wait ends by timeout. */
static _Thread_local bool is_producer;
static _Thread_local bool pause_this_producer;
static void pause_producer(void *waiter_group) {
    (void)waiter_group;
    if (!is_producer || !pause_this_producer) return;
    CHECK(pthread_mutex_lock(&gate) == 0);
    hook_calls++;
    held = true;
    CHECK(pthread_cond_broadcast(&gate_changed) == 0);
    struct timespec at = deadline_after_ms(300);
    while (!owner_finished &&
           pthread_cond_timedwait(&gate_changed, &gate, &at) == 0) {}
    finished_while_held = owner_finished;
    released = true;
    CHECK(pthread_cond_broadcast(&gate_changed) == 0);
    CHECK(pthread_mutex_unlock(&gate) == 0);
}

static void yield_producer(void *waiter_group) {
    if (is_producer && ((uintptr_t)waiter_group >> 6) % 3 == 0) sched_yield();
}

static void wait_until_held(void) {
    CHECK(pthread_mutex_lock(&gate) == 0);
    while (!held) CHECK(pthread_cond_wait(&gate_changed, &gate) == 0);
    CHECK(pthread_mutex_unlock(&gate) == 0);
}

static void mark_owner_finished(void) {
    CHECK(pthread_mutex_lock(&gate) == 0);
    owner_finished = true;
    CHECK(pthread_cond_broadcast(&gate_changed) == 0);
    CHECK(pthread_mutex_unlock(&gate) == 0);
}

static void reset_gate(void) {
    held = released = owner_finished = finished_while_held = false;
    hook_calls = 0;
}

static void *produce(void *opaque) {
    Producer *producer = opaque;
    is_producer = true;
    if (producer->cancel_joins)
        while (!producer->go) sched_yield();
    if (producer->cancel_joins) ashe_io_wake_cancelled(producer->queue, producer->token);
    else ashe_io_wake_complete(producer->queue, producer->token);
    ashe_io_retire(producer->queue, producer->token);
    return NULL;
}

static void *produce_paused(void *opaque) {
    pause_this_producer = true;
    return produce(opaque);
}

/* The contract's cancel callback: stop the producer and join it. */
static void cancel_and_join(void *context, uint64_t token) {
    (void)token;
    Producer *producer = context;
    producer->cancel_calls++;
    producer->go = 1;
    CHECK(pthread_join(producer->thread, NULL) == 0);
}

static void never_cancel(void *context, uint64_t token) { (void)context; (void)token; abort(); }

static AsheIoQueue *create_root(uint32_t slots, int *frame) {
    current_task = (AsheIoTaskId){0};
    AsheIoQueue *root = ashe_io_queue_create(slots);
    ashe_io_queue_start(root, 0, frame);
    return root;
}

static void begin_operation(AsheIoQueue *root, Await *await, uint32_t slot, AsheCancelFn cancel) {
    await->slot = slot;
    ashe_io_queue_start(root, slot, &await->awaited_frame);
    ashe_io_queue_enter(root, slot);
    await->producer.queue = root;
    await->producer.token = ashe_io_register_current(cancel, &await->producer);
    ashe_io_queue_finish(root, slot, 0);
}

static void begin_await(AsheIoQueue *root, Await *await) {
    ashe_io_queue_enter(root, 0);
    await->inner = ashe_io_queue_create(1);
    ashe_io_queue_start(await->inner, 0, &await->waiter_frame);
    CHECK(ashe_io_prepare_park(&await->waiter_frame, &await->awaited_frame));
}

static void destroy_inner(Await *await) {
    ashe_io_queue_finish(await->inner, 0, 1);
    ashe_io_queue_destroy(await->inner);
    await->inner = NULL;
}

static void finish_root(AsheIoQueue *root, uint32_t slots) {
    for (uint32_t slot = 0; slot < slots; ++slot) ashe_io_queue_finish(root, slot, 1);
    ashe_io_queue_destroy(root);
}

static void start(Producer *producer, void *(*body)(void *)) {
    CHECK(pthread_create(&producer->thread, NULL, body, producer) == 0);
}

static void join(Producer *producer) { CHECK(pthread_join(producer->thread, NULL) == 0); }

/* The owner resumes the awaited task itself and destroys the waiting group while
 * the producer is about to wake it (#129, #214). */
static void destroy_during_wake(void) {
    int root_frame = 0;
    Await await = {0};
    AsheIoQueue *root = create_root(2, &root_frame);
    begin_operation(root, &await, 1, never_cancel);
    begin_await(root, &await);
    reset_gate();
    ashe_io_test_set_propagate_hook(pause_producer);
    start(&await.producer, produce_paused);
    wait_until_held();
    ashe_io_queue_finish(root, 1, 1);
    destroy_inner(&await);
    mark_owner_finished();
    join(&await.producer);
    CHECK(hook_calls == 1);
    CHECK(!finished_while_held);
    finish_root(root, 2);
}

/* The waiting group goes away with its registration still in the awaited slot. */
static void destroy_before_wake(void) {
    int root_frame = 0;
    Await await = {0};
    AsheIoQueue *root = create_root(2, &root_frame);
    begin_operation(root, &await, 1, never_cancel);
    begin_await(root, &await);
    destroy_inner(&await);
    reset_gate();
    ashe_io_test_set_propagate_hook(pause_producer);
    mark_owner_finished();
    start(&await.producer, produce_paused);
    join(&await.producer);
    CHECK(hook_calls == 0);
    finish_root(root, 2);
}

/* A waiter that moved on to another task leaves nothing on the first one. */
static void destroy_after_waiting_again(void) {
    int root_frame = 0;
    Await first = {0}, second = {0};
    AsheIoQueue *root = create_root(3, &root_frame);
    begin_operation(root, &first, 1, never_cancel);
    begin_operation(root, &second, 2, never_cancel);
    begin_await(root, &first);
    CHECK(ashe_io_prepare_park(&first.waiter_frame, &second.awaited_frame));
    destroy_inner(&first);
    reset_gate();
    ashe_io_test_set_propagate_hook(pause_producer);
    mark_owner_finished();
    start(&first.producer, produce_paused);
    join(&first.producer);
    start(&second.producer, produce_paused);
    join(&second.producer);
    CHECK(hook_calls == 0);
    finish_root(root, 3);
}

/* The waiter is cancelled while the producer is waking it. */
static void cancel_waiter_during_wake(void) {
    int root_frame = 0;
    Await await = {0};
    AsheIoQueue *root = create_root(2, &root_frame);
    begin_operation(root, &await, 1, never_cancel);
    begin_await(root, &await);
    reset_gate();
    ashe_io_test_set_propagate_hook(pause_producer);
    start(&await.producer, produce_paused);
    wait_until_held();
    ashe_io_queue_enter(await.inner, 0);
    ashe_io_request_cancel_current();
    destroy_inner(&await);
    mark_owner_finished();
    join(&await.producer);
    CHECK(!finished_while_held);
    finish_root(root, 2);
}

/* A cancel callback joins its producer while another producer is inside a wake. */
static void cancel_callback_joins_during_wake(void) {
    int root_frame = 0;
    Await woken = {0}, cancelled = {0};
    AsheIoQueue *root = create_root(3, &root_frame);
    begin_operation(root, &woken, 1, never_cancel);
    begin_operation(root, &cancelled, 2, cancel_and_join);
    begin_await(root, &woken);
    begin_await(root, &cancelled);
    reset_gate();
    ashe_io_test_set_propagate_hook(pause_producer);
    cancelled.producer.cancel_joins = true;
    start(&cancelled.producer, produce);
    start(&woken.producer, produce_paused);
    wait_until_held();
    ashe_io_queue_enter(root, 2);
    ashe_io_request_cancel_current();
    ashe_io_queue_enter(cancelled.inner, 0);
    CHECK(ashe_io_queue_wait_current() == 1);
    join(&woken.producer);
    CHECK(cancelled.producer.cancel_calls == 1);
    destroy_inner(&woken);
    destroy_inner(&cancelled);
    finish_root(root, 3);
}

/* Another runtime destroys its groups while this one's producer is paused. */
static void *run_unpaused_runtime(void *opaque) {
    int root_frame = 0;
    Await await = {0};
    AsheIoQueue *root = create_root(2, &root_frame);
    begin_operation(root, &await, 1, never_cancel);
    begin_await(root, &await);
    start(&await.producer, produce);
    join(&await.producer);
    ashe_io_queue_enter(await.inner, 0);
    CHECK(ashe_io_queue_wait_current() == 1);
    destroy_inner(&await);
    finish_root(root, 2);
    return opaque;
}

static void independent_runtimes(void) {
    int root_frame = 0;
    Await await = {0};
    AsheIoQueue *root = create_root(2, &root_frame);
    begin_operation(root, &await, 1, never_cancel);
    begin_await(root, &await);
    reset_gate();
    ashe_io_test_set_propagate_hook(pause_producer);
    start(&await.producer, produce_paused);
    wait_until_held();
    pthread_t other;
    CHECK(pthread_create(&other, NULL, run_unpaused_runtime, NULL) == 0);
    CHECK(pthread_join(other, NULL) == 0);
    /* Its whole life fitted inside the pause: no lock is shared. */
    CHECK(!released);
    mark_owner_finished();
    join(&await.producer);
    destroy_inner(&await);
    finish_root(root, 2);
}

/* Many producers. Every surviving waiter must be woken (a lost notification blocks
 * until the alarm); the others are destroyed while wakes are in flight. */
#define AWAITS 8
static void stress_rounds(int rounds) {
    for (int round = 0; round < rounds; ++round) {
        int root_frame = 0;
        Await awaits[AWAITS] = {{0}};
        AsheIoQueue *root = create_root(AWAITS + 1, &root_frame);
        for (int i = 0; i < AWAITS; ++i) {
            begin_operation(root, &awaits[i], (uint32_t)i + 1, never_cancel);
            begin_await(root, &awaits[i]);
        }
        for (int i = 0; i < AWAITS; ++i) start(&awaits[i].producer, produce);
        for (int i = 0; i < AWAITS; ++i) {
            int choice = (round + i) % 3;
            if (choice == 0) {
                /* Nothing but the producer's notification can end this wait. */
                ashe_io_queue_enter(awaits[i].inner, 0);
                CHECK(ashe_io_queue_wait_current() == 1);
            } else if (choice == 1) {
                ashe_io_queue_finish(root, awaits[i].slot, 1);
            }
            destroy_inner(&awaits[i]);
        }
        for (int i = 0; i < AWAITS; ++i) join(&awaits[i].producer);
        finish_root(root, AWAITS + 1);
    }
}

static void stress(int rounds) {
    ashe_io_test_set_propagate_hook(yield_producer);
    stress_rounds(rounds);
}

static void *stress_runtime(void *opaque) {
    stress_rounds(*(int *)opaque);
    return NULL;
}

static void stress_runtimes(int rounds) {
    ashe_io_test_set_propagate_hook(yield_producer);
    pthread_t owners[4];
    for (int i = 0; i < 4; ++i)
        CHECK(pthread_create(&owners[i], NULL, stress_runtime, &rounds) == 0);
    for (int i = 0; i < 4; ++i) CHECK(pthread_join(owners[i], NULL) == 0);
}

int main(int argc, char **argv) {
    CHECK(argc >= 2);
    int rounds = argc > 2 ? atoi(argv[2]) : 100;
    alarm(120);
    const char *scenario = argv[1];
    if (strcmp(scenario, "destroy_during_wake") == 0) destroy_during_wake();
    else if (strcmp(scenario, "destroy_before_wake") == 0) destroy_before_wake();
    else if (strcmp(scenario, "destroy_after_waiting_again") == 0) destroy_after_waiting_again();
    else if (strcmp(scenario, "cancel_waiter_during_wake") == 0) cancel_waiter_during_wake();
    else if (strcmp(scenario, "cancel_callback_joins_during_wake") == 0)
        cancel_callback_joins_during_wake();
    else if (strcmp(scenario, "independent_runtimes") == 0) independent_runtimes();
    else if (strcmp(scenario, "stress") == 0) stress(rounds);
    else if (strcmp(scenario, "stress_runtimes") == 0) stress_runtimes(rounds);
    else CHECK(!"unknown scenario");
    CHECK(ashe_io_test_live_queues == 0);
    puts("ok");
    return 0;
}
