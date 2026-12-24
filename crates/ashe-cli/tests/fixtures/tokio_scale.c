#include <inttypes.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <time.h>
#include <unistd.h>

extern uint64_t ashe_io_safe_register_current(void (*)(void *, uint64_t),
                                              int32_t (*)(void *, uint64_t), void *);
extern int32_t ashe_io_safe_release(uint64_t);
extern int32_t ashe_io_tokio_timer_start(uint64_t, uint64_t);
extern int32_t ashe_io_tokio_timer_cancel(uint64_t);
extern uint64_t ashe_io_bench_metric(uint32_t);
extern uint64_t ashe_io_bench_provider_metric(uint32_t);
__attribute__((weak, noinline)) uint64_t ashe_io_bench_provider_metric(uint32_t index) {
    (void)index;
    return 0;
}
extern uint64_t ashe_io_bench_resume(uint64_t);
extern uint64_t ashe_io_bench_profile_metric(uint32_t);
extern uint64_t ashe_io_runtime_diagnostic_metric(uint32_t);
#ifndef ASHE_IO2_BENCH_INSTRUMENT
uint64_t ashe_io_bench_metric(uint32_t index) { (void)index; return 0; }
uint64_t ashe_io_bench_profile_metric(uint32_t index) { (void)index; return 0; }
uint64_t ashe_io_bench_resume(uint64_t handle) { (void)handle; return 1; }
#endif
#ifndef ASHE_IO2_DIAGNOSTICS
uint64_t ashe_io_runtime_diagnostic_metric(uint32_t index) { (void)index; return 0; }
#endif

enum { MAX_JOBS = 10000, METRICS = 30, PROVIDER_METRICS = 14, PROFILE_METRICS = 7, RUNTIME_METRICS = 20 };
typedef struct {
    uint64_t delay_ms;
    uint64_t handle;
    int started;
    int completed;
    int admission_rejected;
    int resumed;
    struct timespec start_at;
} TimerJob;

static TimerJob jobs[MAX_JOBS];
static uint64_t wake_resume_ns[MAX_JOBS];
static uint64_t provider_start_to_poll_ns[MAX_JOBS];
static size_t job_count;
static size_t completed_count;
static size_t wake_resume_count;
static size_t expected_count;
static size_t expected_cancel_count;
static size_t admission_rejected_count;
static size_t rejected_continuation_count;
static size_t poll_count;
static size_t cancel_count;
static size_t released_handles;
static size_t wrong_thread_count;
static pthread_t owner_thread;
static struct timespec first_start;
static struct timespec owner_finished;
static struct timespec cpu_started;
static struct timespec cpu_finished;

static void release_handles(void) {
    for (size_t index = 0; index < job_count; ++index) {
        if (jobs[index].handle != 0) {
            if (ashe_io_safe_release(jobs[index].handle) != 0) abort();
            jobs[index].handle = 0;
            ++released_handles;
        }
    }
}

static int32_t timer_poll(void *opaque, uint64_t handle) {
    TimerJob *job = opaque;
    if (!pthread_equal(owner_thread, pthread_self())) ++wrong_thread_count;
    ++poll_count;
    if (job->started) {
        if (!job->completed) {
            job->completed = 1;
            ++completed_count;
            struct timespec ready_at;
            clock_gettime(CLOCK_MONOTONIC, &ready_at);
            provider_start_to_poll_ns[completed_count - 1] =
                (uint64_t)(ready_at.tv_sec - job->start_at.tv_sec) * UINT64_C(1000000000) +
                (uint64_t)(ready_at.tv_nsec - job->start_at.tv_nsec);
            clock_gettime(CLOCK_MONOTONIC, &owner_finished);
        }
        return 1;
    }
    job->started = 1;
    if (job_count == 1) clock_gettime(CLOCK_MONOTONIC, &first_start);
    clock_gettime(CLOCK_MONOTONIC, &job->start_at);
    int32_t status = ashe_io_tokio_timer_start(handle, job->delay_ms);
    if (status == -2) {
        job->admission_rejected = 1;
        admission_rejected_count++;
        return 1;
    }
    if (status != 0) abort();
    return 0;
}

static void timer_cancel(void *opaque, uint64_t handle) {
    (void)opaque;
    if (!pthread_equal(owner_thread, pthread_self())) ++wrong_thread_count;
    ++cancel_count;
    if (ashe_io_tokio_timer_cancel(handle) < 0) abort();
}

int64_t fixture_tokio_scale_timer_begin(int64_t delay_ms) {
    alarm(120);
    if (delay_ms < 0 || job_count == MAX_JOBS) abort();
    if (job_count == 0) owner_thread = pthread_self();
    if (!pthread_equal(owner_thread, pthread_self())) ++wrong_thread_count;
    size_t id = job_count++;
    TimerJob *job = &jobs[id];
    job->delay_ms = (uint64_t)delay_ms;
    job->handle = ashe_io_safe_register_current(timer_cancel, timer_poll, job);
    if (job->handle == 0) abort();
    return (int64_t)id;
}

int64_t fixture_tokio_scale_resumed(int64_t id) {
    if (id < 0 || (size_t)id >= job_count) abort();
    TimerJob *job = &jobs[id];
    if ((!job->completed && !job->admission_rejected) || job->resumed) abort();
    if (!pthread_equal(owner_thread, pthread_self())) ++wrong_thread_count;
    if (job->admission_rejected) {
        rejected_continuation_count++;
    } else {
        if (wake_resume_count == MAX_JOBS) abort();
#ifdef ASHE_IO2_BENCH_INSTRUMENT
        uint64_t elapsed = ashe_io_bench_resume(job->handle);
        if (elapsed == 0) abort();
        wake_resume_ns[wake_resume_count] = elapsed;
#endif
        wake_resume_count++;
    }
    job->resumed = 1;
    clock_gettime(CLOCK_MONOTONIC, &owner_finished);
    return 1;
}

int64_t fixture_tokio_scale_report(int64_t expected) {
    if (expected < 0 || (size_t)expected > MAX_JOBS || (size_t)expected != job_count) abort();
    if (admission_rejected_count > (size_t)expected) abort();
    expected_count = (size_t)expected - admission_rejected_count;
    release_handles();
    return expected;
}

int64_t fixture_tokio_scale_cancel_report(int64_t expected_completed, int64_t expected_cancelled) {
    if (expected_completed < 0 || expected_cancelled < 0 ||
        (uint64_t)expected_completed + (uint64_t)expected_cancelled != job_count) abort();
    expected_count = (size_t)expected_completed;
    expected_cancel_count = (size_t)expected_cancelled;
    release_handles();
    return (int64_t)completed_count;
}

static void print_final_report(void) {
    alarm(0);
    if (job_count != expected_count + expected_cancel_count + admission_rejected_count ||
        completed_count != expected_count || rejected_continuation_count != admission_rejected_count ||
        cancel_count != expected_cancel_count || wake_resume_count != expected_count ||
        released_handles != job_count) {
        fprintf(stderr, "scale mismatch: started=%zu completed=%zu cancelled=%zu resumed=%zu released=%zu expected=%zu+%zu\n",
                job_count, completed_count, cancel_count, wake_resume_count, released_handles,
                expected_count, expected_cancel_count);
        abort();
    }
    uint64_t values[METRICS];
    for (uint32_t index = 0; index < METRICS; ++index) values[index] = ashe_io_bench_metric(index);
    int64_t elapsed_ns = expected_count == 0 ? 0 :
        (int64_t)(owner_finished.tv_sec - first_start.tv_sec) * 1000000000LL +
        (owner_finished.tv_nsec - first_start.tv_nsec);
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_finished);
    int64_t cpu_ns = (int64_t)(cpu_finished.tv_sec - cpu_started.tv_sec) * 1000000000LL +
        (cpu_finished.tv_nsec - cpu_started.tv_nsec);
    struct rusage usage;
    if (getrusage(RUSAGE_SELF, &usage) != 0) abort();
#ifdef __APPLE__
    uint64_t peak_rss_bytes = (uint64_t)usage.ru_maxrss;
#else
    uint64_t peak_rss_bytes = (uint64_t)usage.ru_maxrss * 1024;
#endif
    printf("{\"operations\":%zu,\"completed\":%zu,\"admission_rejected\":%zu,\"polls\":%zu,\"cancels\":%zu,\"handles_released\":%zu,\"wrong_thread_resumes\":%zu,\"owner_span_ns\":%" PRId64 ",\"process_cpu_ns\":%" PRId64 ",\"peak_rss_bytes\":%" PRIu64 ",\"wake_resume_count\":%zu,\"bridge_metrics_enabled\":%s,\"runtime_diagnostics_enabled\":%s,\"metrics\":[", job_count, completed_count, admission_rejected_count, poll_count, cancel_count, released_handles, wrong_thread_count, elapsed_ns, cpu_ns, peak_rss_bytes, wake_resume_count,
#ifdef ASHE_IO2_BENCH_INSTRUMENT
           "true",
#else
           "false",
#endif
#ifdef ASHE_IO2_DIAGNOSTICS
           "true"
#else
           "false"
#endif
    );
    for (size_t index = 0; index < METRICS; ++index) printf("%s%" PRIu64, index ? "," : "", values[index]);
    printf("],\"provider_metrics\":[");
    for (size_t index = 0; index < PROVIDER_METRICS; ++index) {
        uint64_t value = ashe_io_bench_provider_metric != NULL
            ? ashe_io_bench_provider_metric((uint32_t)index) : 0;
        printf("%s%" PRIu64, index ? "," : "", value);
    }
    uint64_t latency_count = ashe_io_bench_metric(29);
    printf("],\"wake_drain_ns\":[");
    for (uint64_t index = 0; index < latency_count; ++index) {
        printf("%s%" PRIu64, index ? "," : "", ashe_io_bench_metric((uint32_t)(30 + index)));
    }
    printf("],\"wake_resume_ns\":[");
#ifdef ASHE_IO2_BENCH_INSTRUMENT
    for (size_t index = 0; index < wake_resume_count; ++index)
        printf("%s%" PRIu64, index ? "," : "", wake_resume_ns[index]);
#endif
    printf("],\"provider_start_to_poll_ns\":[");
    for (size_t index = 0; index < completed_count; ++index)
        printf("%s%" PRIu64, index ? "," : "", provider_start_to_poll_ns[index]);
#ifdef ASHE_IO2_DIAGNOSTICS
    printf("],\"profile_metrics\":[");
    for (size_t index = 0; index < PROFILE_METRICS; ++index)
        printf("%s%" PRIu64, index ? "," : "", ashe_io_bench_profile_metric((uint32_t)index));
    printf("],\"runtime_metrics\":[");
    for (size_t index = 0; index < RUNTIME_METRICS; ++index)
        printf("%s%" PRIu64, index ? "," : "", ashe_io_runtime_diagnostic_metric((uint32_t)index));
#endif
    puts("]}");
}

__attribute__((constructor)) static void register_final_report(void) {
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &cpu_started);
    if (atexit(print_final_report) != 0) abort();
}
