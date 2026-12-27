// macOS allocation counter. Prints "allocs=A frees=F reallocs=R bytes=B" to
// stderr at exit. Counts include the C library's own allocations.
//   clang -O2 -dynamiclib alloc_count.c -o alloc_count.dylib
//   DYLD_INSERT_LIBRARIES=./alloc_count.dylib ./program
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static atomic_long allocs, frees, reallocs, bytes;

static void *count_malloc(size_t n) { allocs++; bytes += n; return malloc(n); }
static void *count_calloc(size_t c, size_t n) { allocs++; bytes += c * n; return calloc(c, n); }
static void *count_realloc(void *p, size_t n) {
    if (p) reallocs++; else allocs++;
    bytes += n;
    return realloc(p, n);
}
static void count_free(void *p) { if (p) frees++; free(p); }

#define INTERPOSE(new, old) \
    __attribute__((used, section("__DATA,__interpose"))) \
    static const struct { const void *a, *b; } i_##old = { (const void *)new, (const void *)old };
INTERPOSE(count_malloc, malloc)
INTERPOSE(count_calloc, calloc)
INTERPOSE(count_realloc, realloc)
INTERPOSE(count_free, free)

__attribute__((destructor)) static void report(void) {
    char line[160];
    int n = snprintf(line, sizeof line, "allocs=%ld frees=%ld reallocs=%ld bytes=%ld\n",
                     (long)allocs, (long)frees, (long)reallocs, (long)bytes);
    write(2, line, (size_t)n);
}
