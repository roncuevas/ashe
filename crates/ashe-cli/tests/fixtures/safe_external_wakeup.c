#include <pthread.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdatomic.h>
#include <unistd.h>

extern uint64_t ashe_io_safe_register_current(void (*cancel)(void *, uint64_t),
                                               int32_t (*poll)(void *, uint64_t),
                                               void *context);
extern uint64_t ashe_io_safe_retain(uint64_t handle);
extern int32_t ashe_io_safe_release(uint64_t handle);
extern int32_t ashe_io_safe_notify(uint64_t handle, uint32_t event);
extern uint64_t ashe_io_register_current(void (*cancel)(void *, uint64_t), void *context);
extern void ashe_io_wake_complete(void *queue, uint64_t token);
extern void ashe_io_retire(void *queue, uint64_t token);
extern void *ashe_io_current_queue(void);

typedef struct { pthread_mutex_t mutex; pthread_cond_t changed; unsigned arrived; unsigned total; int released; } SafeGate;
typedef struct SafeJob SafeJob;
struct SafeJob { uint64_t handle; SafeGate *gate; int32_t status; atomic_int ready; atomic_int completed; atomic_uint poll_calls; SafeJob *provider; uint32_t event; int released; };
static SafeJob jobs[8];
static SafeJob worker_jobs[16];
static SafeGate gates[8];
static pthread_t producers[16];
static size_t producer_count;
static size_t job_count;
static uint64_t retained_after_shutdown;
static SafeGate *root_wait_gate;
static pthread_t owner_thread;
static int owner_thread_set;
static int owner_only_finishes = 1;
static int inject_pre_poll_ready;
static pthread_mutex_t wait_hook_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t wait_hook_changed = PTHREAD_COND_INITIALIZER;
static unsigned wait_hook_count;
static pthread_t legacy_thread;
static int legacy_thread_started;
static int legacy_retired;
static void *legacy_queue;
static uint64_t legacy_token;

static void safe_pre_poll_wake(uint64_t handle) {
    if (!inject_pre_poll_ready) return;
    inject_pre_poll_ready = 0;
    if (ashe_io_safe_notify(handle, 1) != 0) abort();
}

static void safe_gate_wait(SafeGate *gate) {
    if (gate == NULL) return;
    pthread_mutex_lock(&gate->mutex);
    if (!gate->released) {
        gate->arrived++;
        if (gate->arrived >= gate->total) {
            gate->released = 1;
            pthread_cond_broadcast(&gate->changed);
        }
        while (!gate->released) pthread_cond_wait(&gate->changed, &gate->mutex);
    }
    pthread_mutex_unlock(&gate->mutex);
}

static void safe_gate_open(SafeGate *gate) {
    if (gate == NULL) return;
    pthread_mutex_lock(&gate->mutex);
    gate->released = 1;
    pthread_cond_broadcast(&gate->changed);
    pthread_mutex_unlock(&gate->mutex);
}

static void safe_stage_set(SafeGate *gate, unsigned stage) {
    pthread_mutex_lock(&gate->mutex);
    if (gate->arrived < stage) gate->arrived = stage;
    pthread_cond_broadcast(&gate->changed);
    pthread_mutex_unlock(&gate->mutex);
}

static void safe_stage_wait(SafeGate *gate, unsigned stage) {
    pthread_mutex_lock(&gate->mutex);
    while (gate->arrived < stage) pthread_cond_wait(&gate->changed, &gate->mutex);
    pthread_mutex_unlock(&gate->mutex);
}

static void release_at_owner_wait(void) {
    safe_gate_wait(root_wait_gate);
    pthread_mutex_lock(&wait_hook_mutex);
    wait_hook_count++;
    pthread_cond_broadcast(&wait_hook_changed);
    pthread_mutex_unlock(&wait_hook_mutex);
}

static void wait_for_owner_wait(unsigned count) {
    pthread_mutex_lock(&wait_hook_mutex);
    while (wait_hook_count < count) pthread_cond_wait(&wait_hook_changed, &wait_hook_mutex);
    pthread_mutex_unlock(&wait_hook_mutex);
}

static void legacy_cancel(void *opaque, uint64_t token) {
    (void)opaque;
    (void)token;
    abort();
}

static void *legacy_complete_then_retire(void *opaque) {
    (void)opaque;
    wait_for_owner_wait(1);
    ashe_io_wake_complete(legacy_queue, legacy_token);
    wait_for_owner_wait(2);
    ashe_io_retire(legacy_queue, legacy_token);
    pthread_mutex_lock(&wait_hook_mutex);
    legacy_retired = 1;
    pthread_cond_broadcast(&wait_hook_changed);
    pthread_mutex_unlock(&wait_hook_mutex);
    return NULL;
}

static void *safe_wake_after_legacy_retire(void *opaque) {
    SafeJob *job = opaque;
    wait_for_owner_wait(3);
    atomic_store_explicit(&job->provider->ready, 1, memory_order_release);
    job->status = ashe_io_safe_notify(job->handle, 1);
    return NULL;
}

static void safe_finish_hook(void *queue, uint32_t slot) {
    (void)queue;
    (void)slot;
    if (!owner_thread_set || !pthread_equal(owner_thread, pthread_self()))
        owner_only_finishes = 0;
}

static void safe_cancel(void *opaque, uint64_t handle) {
    SafeJob *job = opaque;
    safe_gate_open(job->gate);
    if (ashe_io_safe_notify(handle, 3) != 0) abort();
}

static void *safe_wake(void *opaque);

static int32_t safe_poll(void *opaque, uint64_t handle) {
    SafeJob *job = opaque;
    atomic_fetch_add_explicit(&job->poll_calls, 1, memory_order_relaxed);
    int32_t ready = atomic_exchange_explicit(&job->ready, 0, memory_order_acq_rel) ? 1 : 0;
    if (job->event == 8) {
        if (ready) {
            atomic_store_explicit(&job->completed, 1, memory_order_release);
            return 1;
        }
        atomic_store_explicit(&job->ready, 1, memory_order_release);
        if (ashe_io_safe_notify(handle, 1) != 0) abort();
        return 0;
    }
    if (job->event == 7 && !ready) {
        if (ashe_io_safe_notify(handle, 1) != 0) abort();
        return 0;
    }
    if (job->event == 5 && job->released == 0) {
        job->released = 1;
        SafeJob *worker = &worker_jobs[producer_count];
        *worker = (SafeJob){.handle = handle, .gate = job->gate, .status = -99,
                            .provider = job, .event = 5};
        if (pthread_create(&producers[producer_count], NULL, safe_wake, worker) != 0)
            abort();
        producer_count++;
        safe_stage_set(job->gate, 1);
        safe_stage_wait(job->gate, 2);
    }
    return ready;
}

static void *safe_wake(void *opaque) {
    SafeJob *job = opaque;
    if (job->event == 5) {
        safe_stage_wait(job->gate, 1);
        atomic_store_explicit(&job->provider->ready, 1, memory_order_release);
        job->status = ashe_io_safe_notify(job->handle, 1);
        safe_stage_set(job->gate, 2);
        return NULL;
    }
    safe_gate_wait((SafeGate *)job->gate);
    if (job->event == 1)
        atomic_store_explicit(&job->provider->ready, 1, memory_order_release);
    job->status = ashe_io_safe_notify(job->handle, job->event);
    return NULL;
}

int64_t fixture_safe_begin(int64_t mode) {
    if (!owner_thread_set) {
        owner_thread = pthread_self();
        owner_thread_set = 1;
        extern void ashe_io_test_set_wakeup_hooks(void (*)(void *, void *, uint32_t),
                                                   void (*)(void *, uint32_t));
        ashe_io_test_set_wakeup_hooks(NULL, safe_finish_hook);
    }
    if (job_count == sizeof(jobs) / sizeof(jobs[0])) abort();
    SafeJob *job = &jobs[job_count++];
    if (mode == 7) job->event = 7;
    if (mode == 8) job->event = 8;
    if (mode == 5) {
        SafeGate *gate = &gates[job_count - 1];
        *gate = (SafeGate){.mutex = PTHREAD_MUTEX_INITIALIZER,
                           .changed = PTHREAD_COND_INITIALIZER};
        job->gate = gate;
        job->event = 5;
        inject_pre_poll_ready = 1;
        extern void ashe_io_test_set_safe_poll_hook(void (*)(uint64_t));
        ashe_io_test_set_safe_poll_hook(safe_pre_poll_wake);
    }
    uint64_t handle = ashe_io_safe_register_current(safe_cancel, safe_poll, job);
    job->handle = handle;
    if (handle == 0) abort();
    if (mode == 7 || mode == 8) return 1;
    if (mode == 6) {
        root_wait_gate = NULL;
        extern void ashe_io_test_set_root_wait_hook(void (*)(void));
        ashe_io_test_set_root_wait_hook(release_at_owner_wait);
        return 1;
    }
    if (mode == 0) {
        retained_after_shutdown = ashe_io_safe_retain(handle);
        if (retained_after_shutdown == 0 || ashe_io_safe_notify(handle, 2) != 0 ||
            ashe_io_safe_release(handle) != 0) abort();
        job->released = 1;
        return 1;
    }
    if (mode == 3) {
        atomic_store_explicit(&job->ready, 1, memory_order_release);
        if (ashe_io_safe_notify(handle, 1) != 0) abort();
        return 1;
    }
    SafeGate *gate = &gates[job_count - 1];
    job->event = mode == 4 ? 2u : 1u;
    *gate = (SafeGate){.mutex = PTHREAD_MUTEX_INITIALIZER,
                       .changed = PTHREAD_COND_INITIALIZER,
                       .total = mode == 2 ? 3u : 2u};
    job->gate = gate;
    root_wait_gate = gate;
    extern void ashe_io_test_set_root_wait_hook(void (*)(void));
    ashe_io_test_set_root_wait_hook(release_at_owner_wait);
    unsigned workers = mode == 2 ? 2 : 1;
    for (unsigned index = 0; index < workers; ++index) {
        if (producer_count == sizeof(producers) / sizeof(producers[0])) abort();
        worker_jobs[producer_count] = (SafeJob){.handle = handle, .gate = gate,
                                                .status = -99, .provider = job,
                                                .event = job->event};
        if (pthread_create(&producers[producer_count], NULL, safe_wake,
                           &worker_jobs[producer_count]) != 0)
            abort();
        producer_count++;
    }
    return 1;
}

int64_t fixture_safe_allow_completion(void) {
    if (job_count == 0) return 0;
    atomic_store_explicit(&jobs[0].ready, 1, memory_order_release);
    return 1;
}

int64_t fixture_safe_completion_observed(void) {
    return job_count != 0 &&
           atomic_load_explicit(&jobs[0].completed, memory_order_acquire) != 0;
}

int64_t fixture_arm_timeout(void) { alarm(5); return 0; }

int64_t fixture_legacy_begin(void) {
    legacy_queue = ashe_io_current_queue();
    legacy_token = ashe_io_register_current(legacy_cancel, NULL);
    if (legacy_queue == NULL || legacy_token == 0 || legacy_thread_started) abort();
    legacy_thread_started = 1;
    if (pthread_create(&legacy_thread, NULL, legacy_complete_then_retire, NULL) != 0) abort();

    SafeJob *job = &jobs[0];
    if (producer_count == sizeof(producers) / sizeof(producers[0])) abort();
    SafeJob *worker = &worker_jobs[producer_count];
    *worker = (SafeJob){.handle = job->handle, .provider = job, .status = -99, .event = 1};
    if (pthread_create(&producers[producer_count], NULL, safe_wake_after_legacy_retire, worker) != 0)
        abort();
    producer_count++;
    return 1;
}

int64_t fixture_safe_join(void) {
    extern void ashe_io_test_set_root_wait_hook(void (*)(void));
    ashe_io_test_set_root_wait_hook(NULL);
    extern void ashe_io_test_set_safe_poll_hook(void (*)(uint64_t));
    ashe_io_test_set_safe_poll_hook(NULL);
    for (size_t index = 0; index < producer_count; ++index) {
        if (pthread_join(producers[index], NULL) != 0) abort();
        if (worker_jobs[index].status != 0 && worker_jobs[index].status != 1 &&
            worker_jobs[index].status != 2 && worker_jobs[index].status != 3 &&
            worker_jobs[index].status != 4) {
            return 100 + worker_jobs[index].status;
        }
    }
    if (legacy_thread_started) {
        if (pthread_join(legacy_thread, NULL) != 0 || !legacy_retired || wait_hook_count < 3)
            return 250;
    }
    for (size_t index = 0; index < job_count; ++index) {
        if (atomic_load_explicit(&jobs[index].poll_calls, memory_order_relaxed) > 2)
            return 300 + (int64_t)index;
        if (!jobs[index].released && ashe_io_safe_release(jobs[index].handle) != 0) {
            return 200 + (int64_t)index;
        }
        if (jobs[index].gate != NULL &&
            (pthread_cond_destroy(&jobs[index].gate->changed) != 0 ||
             pthread_mutex_destroy(&jobs[index].gate->mutex) != 0)) {
            abort();
        }
    }
    return legacy_thread_started ? (legacy_retired && wait_hook_count >= 3 ? 1 : 0)
                                 : (owner_only_finishes ? 1 : 0);
}

int64_t fixture_safe_stale_before_shutdown(void) {
    return ashe_io_safe_notify(retained_after_shutdown, 2) == 3 ? 1 : 0;
}

int64_t fixture_safe_after_shutdown(void) {
    int32_t status = ashe_io_safe_notify(retained_after_shutdown, 2);
    if (ashe_io_safe_release(retained_after_shutdown) != 0) abort();
    return status == 2 ? 1 : 0;
}
