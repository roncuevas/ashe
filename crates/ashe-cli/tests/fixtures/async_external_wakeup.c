#include <pthread.h>
#include <stdio.h>
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <unistd.h>

/* The fixture itself uses the real calls; see root_wait_interpose.h. */
#undef pthread_cond_wait
#undef pthread_mutex_lock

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
/* Set before the producer thread starts; checks are guarded by the queue mutex. */
static AsheIoQueue *root_wait_queue;
static uint32_t root_wait_slot;
static int hold_root_wait;
static int root_wait_held;
static uint64_t root_wait_checks;
static pthread_cond_t root_wait_checked = PTHREAD_COND_INITIALIZER;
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

/* Mode 10 is mode 5 with the producer forced to sleep before the root wait. */
static int observes_root_wait(int mode) { return mode == 5 || mode == 10; }

int fixture_cond_wait(pthread_cond_t *cond, pthread_mutex_t *mutex) {
    // Signal the uncounted root wait while still holding the mutex: the producer
    // cannot run until the wait below releases it.
    if (root_wait_queue != NULL && pthread_equal(owner, pthread_self()) &&
        cond == &root_wait_queue->changed && pthread_cond_broadcast(cond) != 0) abort();
    return pthread_cond_wait(cond, mutex);
}

int fixture_mutex_lock(pthread_mutex_t *mutex) {
    int status = pthread_mutex_lock(mutex);
    if (status != 0 || !hold_root_wait || !pthread_equal(owner, pthread_self()) ||
        mutex != &root_wait_queue->mutex) return status;
    if (root_wait_queue->slots[root_wait_slot].park_requested &&
        root_wait_queue->root_wait_calls == 0) {
        // Wake the producer and wait until it has rechecked and gone back to sleep.
        uint64_t seen = root_wait_checks;
        if (pthread_cond_broadcast(&root_wait_queue->changed) != 0) abort();
        while (root_wait_checks == seen)
            if (pthread_cond_wait(&root_wait_checked, mutex) != 0) abort();
        root_wait_held = 1;
    }
    return status;
}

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
           (observes_root_wait(job->mode)
                ? queue->root_wait_calls == 0
                : job->mode == 4 ? !queue->slots[job->slot].park_requested
                                 : !queue->slots[job->slot].parked)) {
        if (job->mode == 7 && queue->slots[0].parked &&
            queue->slots[0].operation_owned) break;
        if (observes_root_wait(job->mode)) {
            root_wait_checks++;
            if (pthread_cond_signal(&root_wait_checked) != 0) abort();
        }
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
    if (observes_root_wait(job->mode)) {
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
    if (observes_root_wait(job->mode)) {
        root_wait_queue = queue;
        root_wait_slot = job->slot;
        hold_root_wait = job->mode == 10;
    }
    if (pthread_create(&job->thread, NULL, wake_job, job) != 0) abort();
    return (int64_t)token;
}

int64_t fixture_join(void) {
    for (size_t index = 0; index < job_count; ++index) {
        if (!jobs[index].joined) pthread_join(jobs[index].thread, NULL);
    }
    hold_root_wait = 0;
    root_wait_queue = NULL;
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

int64_t fixture_root_wait_held(void) { return root_wait_held; }
int64_t fixture_root_wait_calls(void) { return (int64_t)root_wait_calls_observed; }
int64_t fixture_owner_wait_preserved(void) {
    return owner_state_before_own_wake == ASHE_IO_WAITING ? 1 : 0;
}
int64_t fixture_live_queues(void) { return (int64_t)ashe_io_test_live_queues; }

int64_t fixture_frame_index_generation_and_address_reuse(void) {
    int owner_frame = 0;
    int reused_frame = 0;
    AsheIoQueue *root = ashe_io_queue_create(1);
    ashe_io_queue_start(root, 0, &owner_frame);

    AsheIoQueue *first = ashe_io_queue_create(2);
    ashe_io_queue_start(first, 0, &owner_frame);
    ashe_io_queue_start(first, 1, &reused_frame);
    uintptr_t first_group_address = (uintptr_t)first;
    uint32_t first_generation = first->slots[1].frame_generation;
    AsheIoTaskId first_match = find_frame_from_current(&reused_frame);
    AsheIoTaskId deepest_owner = find_frame_from_current(&owner_frame);
    bool first_ok = first_match.valid && first_match.group == first && first_match.slot == 1 &&
                    deepest_owner.valid && deepest_owner.group == first && deepest_owner.slot == 0;
    ashe_io_queue_finish_frame(first, &reused_frame, 1);
    ashe_io_frame_destroying(&reused_frame);
    bool stale_missing = !find_frame_from_current(&reused_frame).valid;
    ashe_io_queue_destroy(first);

    AsheIoQueue *second = ashe_io_queue_create(2);
    ashe_io_queue_start(second, 0, &owner_frame);
    ashe_io_queue_start(second, 1, &reused_frame);
    uint32_t second_generation = second->slots[1].frame_generation;
    AsheIoTaskId second_match = find_frame_from_current(&reused_frame);
    bool reused_ok = second_match.valid && second_match.group == second &&
                     second_match.slot == 1 && second_generation > first_generation &&
                     ((uintptr_t)second != first_group_address || second_generation != first_generation) &&
                     find_frame_from_current(&owner_frame).group == second;
    ashe_io_queue_finish_frame(second, &reused_frame, 1);
    ashe_io_frame_destroying(&reused_frame);
    ashe_io_queue_destroy(second);

    bool restored_root = find_frame_from_current(&owner_frame).valid &&
                         find_frame_from_current(&owner_frame).group == root;
    AsheIoQueue *nested[64];
    bool nested_ok = true;
    for (size_t index = 0; index < 64; ++index) {
        nested[index] = ashe_io_queue_create(1);
        ashe_io_queue_start(nested[index], 0, &owner_frame);
        AsheIoTaskId deepest = find_frame_from_current(&owner_frame);
        if (!deepest.valid || deepest.group != nested[index] || deepest.slot != 0)
            nested_ok = false;
    }
    AsheIoTaskId shallowest = find_future_task_from_current(&owner_frame);
    nested_ok = nested_ok && shallowest.valid && shallowest.group == root && shallowest.slot == 0;
    for (size_t index = 64; index > 0; --index) ashe_io_queue_destroy(nested[index - 1]);
    AsheIoTaskId restored_after_nesting = find_frame_from_current(&owner_frame);
    nested_ok = nested_ok && restored_after_nesting.valid &&
                restored_after_nesting.group == root && restored_after_nesting.slot == 0;
    ashe_io_frame_destroying(&owner_frame);
    ashe_io_queue_destroy(root);
    return first_ok && stale_missing && reused_ok && restored_root && nested_ok ? 1 : 0;
}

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
