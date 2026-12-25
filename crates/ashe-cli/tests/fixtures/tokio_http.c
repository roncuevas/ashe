#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>

#ifdef ASHE_IO2_BENCH_INSTRUMENT
extern uint64_t ashe_io_bench_provider_metric(uint32_t);
extern uint64_t ashe_io_bench_metric(uint32_t);
extern uint64_t ashe_io_bench_resume(uint64_t);
#endif

extern uint64_t ashe_io_safe_register_current(void (*)(void *, uint64_t),
                                               int32_t (*)(void *, uint64_t), void *);
extern int32_t ashe_io_safe_release(uint64_t);
extern int32_t ashe_io_tokio_http_get(uint64_t, const uint8_t *, uint32_t, uint32_t);
extern int32_t ashe_io_tokio_http_take_result(uint64_t, uint8_t *, uint32_t,
                                              uint32_t *, uint16_t *);
extern int32_t ashe_io_tokio_timer_cancel(uint64_t);

#define HTTP_URL "__HTTP_URL__"
#define HTTP_RESPONSE_LIMIT __HTTP_LIMIT__
#define HTTP_BODY_CAPACITY __HTTP_BUFFER__
#define HTTP_BODY "ashe-http-ok"

typedef struct {
    uint64_t handle;
    int64_t id;
    int started;
    int start_status;
    int result_code;
    uint16_t status;
    uint32_t body_length;
    uint8_t body[HTTP_BODY_CAPACITY];
    int delay_only;
    uint64_t wake_to_resume_ns;
} HttpJob;

static HttpJob jobs[64];
static HttpJob delay_job;
static size_t job_count;
static pthread_t owner_thread;
static int owner_thread_set;
static int wrong_thread_count;
static int released_handle_count;
static int poll_count;
static struct timespec benchmark_wall_started;
static struct timespec benchmark_cpu_started;
static int benchmark_clock_started;

int64_t ashe_http_provider_live_operations(void) {
#ifdef ASHE_IO2_BENCH_INSTRUMENT
    return (int64_t)ashe_io_bench_provider_metric(0);
#else
    return -1;
#endif
}

int64_t ashe_http_provider_max_operations(void) {
#ifdef ASHE_IO2_BENCH_INSTRUMENT
    return (int64_t)ashe_io_bench_provider_metric(1);
#else
    return -1;
#endif
}

int64_t ashe_http_provider_live_bytes(void) {
#ifdef ASHE_IO2_BENCH_INSTRUMENT
    return (int64_t)ashe_io_bench_provider_metric(14);
#else
    return -1;
#endif
}

int64_t ashe_http_provider_max_bytes(void) {
#ifdef ASHE_IO2_BENCH_INSTRUMENT
    return (int64_t)ashe_io_bench_provider_metric(15);
#else
    return -1;
#endif
}

int64_t ashe_http_provider_metric(int64_t index) {
#ifdef ASHE_IO2_BENCH_INSTRUMENT
    if (index < 0 || index > 15) abort();
    return (int64_t)ashe_io_bench_provider_metric((uint32_t)index);
#else
    (void)index;
    return -1;
#endif
}

int64_t ashe_http_wake_to_resume_seen(int64_t id) {
    if (id <= 0 || id > (int64_t)(sizeof(jobs) / sizeof(jobs[0]))) abort();
    return jobs[id - 1].wake_to_resume_ns > 0;
}

int64_t ashe_http_runtime_metric(int64_t index) {
#ifdef ASHE_IO2_BENCH_INSTRUMENT
    if (index < 0 || index > 29) abort();
    return (int64_t)ashe_io_bench_metric((uint32_t)index);
#else
    (void)index;
    return -1;
#endif
}

int64_t ashe_http_wake_to_resume_ns(int64_t id) {
    if (id <= 0 || id > (int64_t)(sizeof(jobs) / sizeof(jobs[0]))) abort();
    return (int64_t)jobs[id - 1].wake_to_resume_ns;
}

int64_t ashe_http_max_rss_kib(void) {
    struct rusage usage;
    if (getrusage(RUSAGE_SELF, &usage) != 0) return -1;
#ifdef __APPLE__
    return usage.ru_maxrss / 1024;
#else
    return usage.ru_maxrss;
#endif
}

static int64_t elapsed_microseconds(struct timespec start, struct timespec end) {
    return (end.tv_sec - start.tv_sec) * INT64_C(1000000) +
           (end.tv_nsec - start.tv_nsec) / 1000;
}

static void http_cancel(void *opaque, uint64_t handle) {
    (void)opaque;
    if (!pthread_equal(owner_thread, pthread_self())) wrong_thread_count++;
    if (ashe_io_tokio_timer_cancel(handle) < 0) abort();
}

static int32_t http_poll(void *opaque, uint64_t handle) {
    HttpJob *job = opaque;
    poll_count++;
    if (!pthread_equal(owner_thread, pthread_self())) wrong_thread_count++;
    if (!job->started) {
        job->started = 1;
        if (job->delay_only) {
            extern int32_t ashe_io_tokio_timer_start(uint64_t, uint64_t);
            if (ashe_io_tokio_timer_start(handle, 100) < 0) abort();
            return 0;
        }
        job->start_status = ashe_io_tokio_http_get(
            handle, (const uint8_t *)HTTP_URL, (uint32_t)strlen(HTTP_URL),
            HTTP_RESPONSE_LIMIT);
        if (job->start_status != 0) job->result_code = job->start_status;
        return job->start_status == 0 ? 0 : 1;
    }
    if (job->delay_only) return 1;
#ifdef ASHE_IO2_BENCH_INSTRUMENT
    job->wake_to_resume_ns = ashe_io_bench_resume(handle);
#endif
    job->result_code = ashe_io_tokio_http_take_result(
        handle, job->body, sizeof(job->body), &job->body_length, &job->status);
    return 1;
}

int64_t ashe_http_get(int64_t id) {
    if (id <= 0 || id > (int64_t)(sizeof(jobs) / sizeof(jobs[0]))) abort();
    if ((size_t)id > job_count) job_count = (size_t)id;
    HttpJob *job = &jobs[id - 1];
    if (job->handle != 0) abort();
    const char *active_text = getenv("ASHE_IO3_ACTIVE_REQUESTS");
    char *active_end = NULL;
    unsigned long active_requests = active_text == NULL
        ? (unsigned long)(sizeof(jobs) / sizeof(jobs[0]))
        : strtoul(active_text, &active_end, 10);
    if (active_text != NULL && (active_end == active_text || *active_end != '\0')) abort();
    if ((unsigned long)id > active_requests) {
        job->id = id;
        job->started = 1;
        job->start_status = -2;
        job->result_code = -2;
        return id;
    }
    if (!owner_thread_set) {
        owner_thread = pthread_self();
        owner_thread_set = 1;
    } else if (!pthread_equal(owner_thread, pthread_self())) {
        wrong_thread_count++;
    }
    job->id = id;
    if (!benchmark_clock_started) {
        clock_gettime(CLOCK_MONOTONIC, &benchmark_wall_started);
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &benchmark_cpu_started);
        benchmark_clock_started = 1;
    }
    job->handle = ashe_io_safe_register_current(http_cancel, http_poll, job);
    if (job->handle == 0) abort();
    return id;
}

int64_t ashe_http_delay(void) {
    HttpJob *job = &delay_job;
    if (job->handle != 0) abort();
    if (!owner_thread_set) {
        owner_thread = pthread_self();
        owner_thread_set = 1;
    }
    job->id = 40;
    job->delay_only = 1;
    job->handle = ashe_io_safe_register_current(http_cancel, http_poll, job);
    if (job->handle == 0) abort();
    return 40;
}

int64_t ashe_http_admission_summary(void) {
    int admitted = 0;
    int rejected = 0;
    int invalid = 0;
    for (size_t index = 0; index < job_count; ++index) {
        HttpJob *job = &jobs[index];
        if (job->start_status == 0) {
            admitted++;
        } else if (job->start_status == -2) {
            rejected++;
        } else {
            invalid++;
        }
    }
    return (int64_t)admitted * 10000 + (int64_t)rejected * 100 + invalid;
}

int64_t ashe_http_result_code(int64_t id) {
    if (id <= 0 || id > (int64_t)(sizeof(jobs) / sizeof(jobs[0]))) abort();
    return jobs[id - 1].result_code;
}

int64_t ashe_http_status(int64_t id) {
    if (id <= 0 || id > (int64_t)(sizeof(jobs) / sizeof(jobs[0]))) abort();
    return jobs[id - 1].status;
}

int64_t ashe_http_body_matches(int64_t id) {
    if (id <= 0 || id > (int64_t)(sizeof(jobs) / sizeof(jobs[0]))) abort();
    HttpJob *job = &jobs[id - 1];
    return job->body_length == sizeof(HTTP_BODY) - 1 &&
           memcmp(job->body, HTTP_BODY, sizeof(HTTP_BODY) - 1) == 0;
}

int64_t ashe_http_wrong_thread_count(void) { return wrong_thread_count; }
int64_t ashe_http_poll_count(void) { return poll_count; }
int64_t ashe_http_elapsed_us(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return benchmark_clock_started ? elapsed_microseconds(benchmark_wall_started, now) : 0;
}
int64_t ashe_http_cpu_us(void) {
    struct timespec now;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &now);
    return benchmark_clock_started ? elapsed_microseconds(benchmark_cpu_started, now) : 0;
}

int64_t ashe_http_release_handles(void) {
    for (size_t index = 0; index < sizeof(jobs) / sizeof(jobs[0]); ++index) {
        HttpJob *job = &jobs[index];
        if (job->handle != 0) {
            if (ashe_io_safe_release(job->handle) != 0) abort();
            job->handle = 0;
            released_handle_count++;
        }
    }
    if (delay_job.handle != 0) {
        if (ashe_io_safe_release(delay_job.handle) != 0) abort();
        delay_job.handle = 0;
        released_handle_count++;
    }
    return released_handle_count;
}
