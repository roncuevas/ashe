#include <stdint.h>
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

extern uint64_t ashe_io_safe_register_current(void (*)(void *, uint64_t),
                                               int32_t (*)(void *, uint64_t), void *);
extern int32_t ashe_io_safe_release(uint64_t);
extern int32_t ashe_io_tokio_timer_start(uint64_t, uint64_t);
extern int32_t ashe_io_tokio_timer_cancel(uint64_t);

typedef struct {
    uint64_t delay_ms;
    uint64_t handle;
    int started;
} TokioTimerJob;

static TokioTimerJob jobs[8];
static size_t job_count;
static int poll_count;
static int cancel_count;
static int released_handle_count;
static int wrong_thread_count;
static pthread_t owner_thread;
static struct timespec first_start;
static struct timespec finished_at;
static struct timespec process_cpu_started;

static void release_timer_handles(void) {
    for (size_t index = 0; index < job_count; ++index) {
        TokioTimerJob *job = &jobs[index];
        if (job->handle != 0) {
            if (ashe_io_safe_release(job->handle) != 0) abort();
            job->handle = 0;
            released_handle_count++;
        }
    }
}

static int32_t timer_poll(void *opaque, uint64_t handle) {
    TokioTimerJob *job = opaque;
    if (!pthread_equal(owner_thread, pthread_self())) wrong_thread_count++;
    if (job->started) {
        poll_count++;
        return 1;
    }
    job->started = 1;
    if (job_count == 1) {
        clock_gettime(CLOCK_MONOTONIC, &first_start);
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &process_cpu_started);
    }
    poll_count++;
    if (ashe_io_tokio_timer_start(handle, job->delay_ms) < 0) abort();
    return 0;
}

static void timer_cancel(void *opaque, uint64_t handle) {
    (void)opaque;
    if (!pthread_equal(owner_thread, pthread_self())) wrong_thread_count++;
    cancel_count++;
    if (ashe_io_tokio_timer_cancel(handle) < 0) abort();
}

int64_t fixture_tokio_timer_begin(int64_t delay_ms) {
    alarm(10);
    if (delay_ms < 0 || job_count == sizeof(jobs) / sizeof(jobs[0])) abort();
    if (job_count == 0) owner_thread = pthread_self();
    else if (!pthread_equal(owner_thread, pthread_self())) wrong_thread_count++;
    TokioTimerJob *job = &jobs[job_count++];
    job->delay_ms = (uint64_t)delay_ms;
    uint64_t handle = ashe_io_safe_register_current(timer_cancel, timer_poll, job);
    if (handle == 0) abort();
    job->handle = handle;
    return 1;
}

int64_t fixture_tokio_concurrent_ok(void) {
    alarm(0);
    clock_gettime(CLOCK_MONOTONIC, &finished_at);
    int64_t elapsed_ms = (finished_at.tv_sec - first_start.tv_sec) * 1000 +
        (finished_at.tv_nsec - first_start.tv_nsec) / 1000000;
    struct timespec process_cpu_finished;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &process_cpu_finished);
    int64_t elapsed_ns = (finished_at.tv_sec - first_start.tv_sec) * INT64_C(1000000000) +
        finished_at.tv_nsec - first_start.tv_nsec;
    int64_t process_cpu_ns =
        (process_cpu_finished.tv_sec - process_cpu_started.tv_sec) * INT64_C(1000000000) +
        process_cpu_finished.tv_nsec - process_cpu_started.tv_nsec;
    release_timer_handles();
    return job_count >= 2 && elapsed_ms < 500 && process_cpu_ns < elapsed_ns - elapsed_ns / 5;
}

int64_t fixture_tokio_poll_count(void) { return poll_count; }
int64_t fixture_tokio_cancel_count(void) {
    alarm(0);
    release_timer_handles();
    return cancel_count;
}
int64_t fixture_tokio_released_handle_count(void) { return released_handle_count; }
int64_t fixture_tokio_wrong_thread_count(void) { return wrong_thread_count; }
