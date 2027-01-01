/* Runtime wake/destroy costs. Compiled after io_runtime.c, no sanitizers, no test hooks.
 * perf <mode> <n> : prints "name value" lines. "verified" counts the waiters whose
 * expected state was observed; a wrong state aborts. */
#include <sched.h>
#include <unistd.h>
#include <stdio.h>
#include <string.h>
#include <sys/resource.h>

static _Atomic uint64_t stub_group = 1;
uint32_t ashe_io_bridge_abi_version(void) { return 2; }
uint64_t ashe_io_sink_create(void) { return 1; }
uint64_t ashe_io_sink_group_create(uint64_t o) { (void)o; return stub_group++; }
int32_t ashe_io_sink_group_destroy(uint64_t o, uint64_t g) { (void)o; (void)g; return 0; }
uint64_t ashe_io_sink_operation_register(uint64_t o, uint64_t g, uint32_t s, uint32_t n) { (void)o;(void)g;(void)s;(void)n; abort(); }
uint64_t ashe_io_sink_operation_handle(uint64_t o, uint64_t p) { (void)o; return p; }
int32_t ashe_io_sink_operation_cancel(uint64_t o, uint64_t p) { (void)o;(void)p; abort(); }
int32_t ashe_io_sink_operation_retire(uint64_t o, uint64_t p) { (void)o;(void)p; abort(); }
int32_t ashe_io_sink_operation_poll_or_register(uint64_t o, uint64_t p) { (void)o;(void)p; abort(); }
int32_t ashe_io_sink_operation_rearm_after_pending(uint64_t o, uint64_t p) { (void)o;(void)p; abort(); }
int32_t ashe_io_sink_operation_complete(uint64_t o, uint64_t p) { (void)o;(void)p; abort(); }
uint64_t ashe_io_sink_next_event(uint64_t o) { (void)o; abort(); }
uint64_t ashe_io_sink_try_next_event(uint64_t o) { (void)o; return 0; }
int32_t ashe_io_sink_take_event(uint64_t o, uint64_t p) { (void)o;(void)p; abort(); }
int32_t ashe_io_sink_interrupt(uint64_t o) { (void)o; return 0; }
int32_t ashe_io_sink_close(uint64_t o) { (void)o; return 0; }
uint64_t ashe_io_wake_handle_retain(uint64_t h) { return h; }
int32_t ashe_io_wake_handle_release(uint64_t h) { (void)h; return 0; }
int32_t ashe_io_wake_notify(uint64_t h, uint32_t e) { (void)h;(void)e; return 0; }

static uint64_t now_ns(void) {
    struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000000ull + (uint64_t)t.tv_nsec;
}
static int by_value(const void *a, const void *b) {
    uint64_t x = *(const uint64_t *)a, y = *(const uint64_t *)b;
    return x < y ? -1 : x > y;
}
static void percentiles(const char *name, uint64_t *v, size_t n) {
    qsort(v, n, sizeof(*v), by_value);
    printf("%s_p50_ns %llu\n%s_p95_ns %llu\n%s_p99_ns %llu\n",
           name, (unsigned long long)v[n / 2], name, (unsigned long long)v[n * 95 / 100],
           name, (unsigned long long)v[n * 99 / 100]);
}
static void no_cancel(void *c, uint64_t t) { (void)c; (void)t; }

typedef struct { AsheIoQueue *queue; uint64_t token; int awaited, waiter; AsheIoQueue *inner; } Await;

/* A root with `n` pending operations, each awaited by its own child group. */
static AsheIoQueue *setup(Await *a, uint32_t n, int *root_frame) {
    current_task = (AsheIoTaskId){0};
    AsheIoQueue *root = ashe_io_queue_create(n + 1);
    ashe_io_queue_start(root, 0, root_frame);
    for (uint32_t i = 0; i < n; ++i) {
        ashe_io_queue_start(root, i + 1, &a[i].awaited);
        ashe_io_queue_enter(root, i + 1);
        a[i].queue = root;
        a[i].token = ashe_io_register_current(no_cancel, NULL);
        ashe_io_queue_finish(root, i + 1, 0);
    }
    for (uint32_t i = 0; i < n; ++i) {
        ashe_io_queue_enter(root, 0);
        a[i].inner = ashe_io_queue_create(1);
        ashe_io_queue_start(a[i].inner, 0, &a[i].waiter);
        if (!ashe_io_prepare_park(&a[i].waiter, &a[i].awaited)) abort();
    }
    return root;
}
static _Atomic uint64_t verified;
static void expect_state(Await *a, uint32_t n, enum AsheIoState expected) {
    for (uint32_t i = 0; i < n; ++i) {
        AsheIoSlot *waiter = &a[i].inner->slots[0];
        if (pthread_mutex_lock(&a[i].inner->mutex) != 0) abort();
        int ok = waiter->state == expected;
        if (pthread_mutex_unlock(&a[i].inner->mutex) != 0) abort();
        if (!ok) { fprintf(stderr, "waiter %u in state %d\n", i, (int)waiter->state); abort(); }
    }
    atomic_fetch_add(&verified, n);
}
static void destroy_inner(Await *a) {
    ashe_io_queue_finish(a->inner, 0, 1);
    ashe_io_queue_destroy(a->inner);
}
static void teardown(AsheIoQueue *root, Await *a, uint32_t n) {
    for (uint32_t i = n; i > 0; --i) destroy_inner(&a[i - 1]);
    for (uint32_t i = 0; i <= n; ++i) ashe_io_queue_finish(root, i, 1);
    ashe_io_queue_destroy(root);
}
static void wake(Await *a) {
    ashe_io_wake_complete(a->queue, a->token);
    ashe_io_retire(a->queue, a->token);
}

/* Completion on the owner thread, propagating to the waiter. */
static void owner_wake(uint32_t samples) {
    uint64_t *v = malloc(samples * sizeof(*v));
    for (uint32_t s = 0; s < samples; ++s) {
        int frame; Await a = {0};
        AsheIoQueue *root = setup(&a, 1, &frame);
        uint64_t t0 = now_ns(); wake(&a); v[s] = now_ns() - t0;
        expect_state(&a, 1, ASHE_IO_READY);
        teardown(root, &a, 1);
    }
    percentiles("owner_wake", v, samples);
}

/* Persistent producers: release a batch, measure. */
static _Atomic uint64_t epoch, done, sent_ns;
static _Atomic int stop;
typedef struct { Await *awaits; uint32_t count, stride, first; } Job;
static Job jobs[64];
static void *producer(void *opaque) {
    Job *job = opaque;
    uint64_t seen = 0;
    for (;;) {
        while (atomic_load(&epoch) == seen) { if (stop) return NULL; sched_yield(); }
        seen = atomic_load(&epoch);
        for (uint32_t i = job->first; i < job->count; i += job->stride) {
            if (job->count == 1) atomic_store(&sent_ns, now_ns());
            wake(&job->awaits[i]);
        }
        atomic_fetch_add(&done, 1);
    }
}
static void start_producers(pthread_t *t, uint32_t p) {
    stop = 0; epoch = 0; done = 0;
    for (uint32_t k = 0; k < p; ++k) { jobs[k] = (Job){0}; pthread_create(&t[k], NULL, producer, &jobs[k]); }
}
static void stop_producers(pthread_t *t, uint32_t p) {
    stop = 1; for (uint32_t k = 0; k < p; ++k) pthread_join(t[k], NULL);
}

/* Producer's call to the owner's wait returning. */
static void external_wake(uint32_t samples) {
    uint64_t *v = malloc(samples * sizeof(*v));
    pthread_t t; start_producers(&t, 1);
    for (uint32_t s = 0; s < samples; ++s) {
        int frame; Await a = {0};
        AsheIoQueue *root = setup(&a, 1, &frame);
        ashe_io_queue_enter(a.inner, 0);
        jobs[0] = (Job){&a, 1, 1, 0};
        atomic_fetch_add(&epoch, 1);
        if (ashe_io_queue_wait_current() != 1) abort();
        v[s] = now_ns() - atomic_load(&sent_ns);
        while (atomic_load(&done) != s + 1) sched_yield();
        expect_state(&a, 1, ASHE_IO_RUNNING);
        teardown(root, &a, 1);
    }
    stop_producers(&t, 1);
    percentiles("external_wake", v, samples);
}

/* `p` producers completing 512 awaited operations of one runtime. */
static void contention(uint32_t p) {
    enum { N = 512, ROUNDS = 40 };
    static Await a[N];
    pthread_t t[64]; start_producers(t, p);
    uint64_t total = 0;
    for (int r = 0; r < ROUNDS; ++r) {
        int frame;
        AsheIoQueue *root = setup(a, N, &frame);
        for (uint32_t k = 0; k < p; ++k) jobs[k] = (Job){a, N, p, k};
        uint64_t t0 = now_ns();
        atomic_fetch_add(&epoch, 1);
        while (atomic_load(&done) != (uint64_t)(r + 1) * p) sched_yield();
        total += now_ns() - t0;
        expect_state(a, N, ASHE_IO_READY);
        teardown(root, a, N);
    }
    stop_producers(t, p);
    printf("contention_wakes_per_s %llu\n", (unsigned long long)((uint64_t)N * ROUNDS * 1000000000ull / total));
}

/* Cancel every waiter, then destroy every group and the root. */
static void mass_cancel(uint32_t n) {
    Await *a = calloc(n, sizeof(*a));
    int frame;
    AsheIoQueue *root = setup(a, n, &frame);
    uint64_t t0 = now_ns();
    for (uint32_t i = 0; i < n; ++i) { ashe_io_queue_enter(a[i].inner, 0); ashe_io_request_cancel_current(); }
    uint64_t t1 = now_ns();
    expect_state(a, n, ASHE_IO_READY);
    uint64_t t3 = now_ns();
    for (uint32_t i = n; i > 0; --i) destroy_inner(&a[i - 1]);
    uint64_t t2 = now_ns();
    for (uint32_t i = 0; i < n; ++i) wake(&a[i]);
    for (uint32_t i = 0; i <= n; ++i) ashe_io_queue_finish(root, i, 1);
    ashe_io_queue_destroy(root);
    printf("cancel_ns %llu\ndestroy_ns %llu\n", (unsigned long long)(t1 - t0), (unsigned long long)(t2 - t3));
}

/* `p` owner threads, each with its own runtime, full cycles. */
static void *cycle_owner(void *opaque) {
    uint32_t cycles = *(uint32_t *)opaque;
    for (uint32_t c = 0; c < cycles; ++c) {
        int frame; Await a[8] = {{0}};
        AsheIoQueue *root = setup(a, 8, &frame);
        for (int i = 0; i < 8; ++i) wake(&a[i]);
        expect_state(a, 8, ASHE_IO_READY);
        teardown(root, a, 8);
    }
    return NULL;
}
static void runtimes(uint32_t p) {
    uint32_t cycles = 3000;
    pthread_t t[64];
    uint64_t t0 = now_ns();
    for (uint32_t k = 0; k < p; ++k) pthread_create(&t[k], NULL, cycle_owner, &cycles);
    for (uint32_t k = 0; k < p; ++k) pthread_join(t[k], NULL);
    printf("runtime_wakes_per_s %llu\n",
           (unsigned long long)((uint64_t)p * cycles * 8 * 1000000000ull / (now_ns() - t0)));
}

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    uint32_t n = (uint32_t)atoi(argv[2]);
    alarm(120);
    if (!strcmp(argv[1], "owner_wake")) owner_wake(n);
    else if (!strcmp(argv[1], "external_wake")) external_wake(n);
    else if (!strcmp(argv[1], "contention")) contention(n);
    else if (!strcmp(argv[1], "mass_cancel")) mass_cancel(n);
    else if (!strcmp(argv[1], "runtimes")) runtimes(n);
    else return 2;
    printf("verified %llu\n", (unsigned long long)atomic_load(&verified));
    struct rusage u; getrusage(RUSAGE_SELF, &u);
    printf("maxrss %ld\n", u.ru_maxrss);
    return 0;
}
