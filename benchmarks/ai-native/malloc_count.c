/* External allocation counter for AI-5.1 (macOS): interposes the allocator of
 * one process and writes "allocations bytes" to MALLOC_COUNT_OUT at exit. */
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>

static _Atomic unsigned long long calls, bytes;

static void note(size_t size) {
    atomic_fetch_add_explicit(&calls, 1, memory_order_relaxed);
    atomic_fetch_add_explicit(&bytes, size, memory_order_relaxed);
}

static void *count_malloc(size_t n) { note(n); return malloc(n); }
static void *count_calloc(size_t a, size_t b) { note(a * b); return calloc(a, b); }
static void *count_realloc(void *p, size_t n) { note(n); return realloc(p, n); }
static int count_memalign(void **p, size_t a, size_t n) { note(n); return posix_memalign(p, a, n); }

__attribute__((destructor)) static void report(void) {
    unsigned long long c = atomic_load(&calls), b = atomic_load(&bytes);
    const char *path = getenv("MALLOC_COUNT_OUT");
    FILE *out = path ? fopen(path, "w") : NULL;
    if (out) {
        fprintf(out, "%llu %llu\n", c, b);
        fclose(out);
    }
}

#define INTERPOSE(with, of) \
    __attribute__((used, section("__DATA,__interpose"))) static struct { const void *a, *b; } \
    interpose_##of = { (const void *)with, (const void *)of };

INTERPOSE(count_malloc, malloc)
INTERPOSE(count_calloc, calloc)
INTERPOSE(count_realloc, realloc)
INTERPOSE(count_memalign, posix_memalign)
