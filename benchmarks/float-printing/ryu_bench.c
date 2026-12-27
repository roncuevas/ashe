#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "ryu/ryu.h"

static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }

/* libc alternative: smallest precision whose %.Pg text round-trips via strtod. */
static int libc_shortest(double x, char *out) {
    for (int p = 1; p <= 17; p++) {
        char buf[64];
        snprintf(buf, sizeof buf, "%.*g", p, x);
        if (strtod(buf, NULL) == x) { strcpy(out, buf); return p; }
    }
    snprintf(out, 64, "%.17g", x);
    return 17;
}

int main(int argc, char **argv) {
    const char *mode = argc > 1 ? argv[1] : "dump";
    FILE *in = fopen("doubles.bin", "rb");
    /* Read the whole vector file; capacity grows with the input, never fixed. */
    size_t cap = 1 << 20, n = 0;
    double *v = malloc(cap * sizeof *v);
    double x;
    while (fread(&x, sizeof x, 1, in) == 1) {
        if (n == cap) { cap *= 2; v = realloc(v, cap * sizeof *v); if (!v) return 2; }
        v[n++] = x;
    }
    fclose(in);
    char buf[64];
    if (strcmp(mode, "libc") == 0) {
        FILE *out = fopen("libc.txt", "w");
        for (size_t i = 0; i < n; i++) { libc_shortest(v[i], buf); fprintf(out, "%s\n", buf); }
        fclose(out);
        printf("libc dumped %zu\n", n);
        return 0;
    }
    if (strcmp(mode, "dump") == 0) {
        FILE *out = fopen("ryu.txt", "w");
        for (size_t i = 0; i < n; i++) { d2s_buffered(v[i], buf); fprintf(out, "%s\n", buf); }
        fclose(out);
        printf("dumped %zu\n", n);
        return 0;
    }
    /* Timed mode: ROUNDS interleaved rounds. Each round runs every candidate
     * over the same vectors; the candidate order rotates by round so no
     * candidate always runs first. Each loop converts into a reused buffer and
     * sums lengths; output files are not written here. */
    enum { CANDIDATES = 3, ROUNDS = 5 };
    static const char *names[CANDIDATES] = {"ryu_d2s", "printf_15g", "libc_shortest_loop"};
    double times[CANDIDATES][ROUNDS];
    volatile size_t sink = 0;
    for (int r = 0; r < ROUNDS; r++) {
        for (int k = 0; k < CANDIDATES; k++) {
            int c = (k + r) % CANDIDATES;
            double t0 = now();
            if (c == 0) {
                for (size_t i = 0; i < n; i++) { d2s_buffered(v[i], buf); sink += strlen(buf); }
            } else if (c == 1) {
                for (size_t i = 0; i < n; i++) { snprintf(buf, sizeof buf, "%.15g", v[i]); sink += strlen(buf); }
            } else {
                for (size_t i = 0; i < n; i++) { libc_shortest(v[i], buf); sink += strlen(buf); }
            }
            times[c][r] = now() - t0;
        }
    }
    printf("n=%zu rounds=%d (interleaved, rotating order) sink=%zu\n", n, ROUNDS, (size_t)sink);
    for (int c = 0; c < CANDIDATES; c++) {
        double sorted[ROUNDS];
        memcpy(sorted, times[c], sizeof sorted);
        for (int i = 1; i < ROUNDS; i++) for (int j = i; j > 0 && sorted[j - 1] > sorted[j]; j--) {
            double t = sorted[j]; sorted[j] = sorted[j - 1]; sorted[j - 1] = t;
        }
        printf("%-20s min=%.3fs median=%.3fs max=%.3fs\n", names[c], sorted[0], sorted[ROUNDS / 2], sorted[ROUNDS - 1]);
    }
    return 0;
}
