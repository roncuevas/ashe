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
    size_t cap = 4000000; double *v = malloc(cap * sizeof *v); size_t n = 0;
    while (fread(&v[n], sizeof(double), 1, in) == 1) n++;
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
    volatile size_t sink = 0;
    double t0 = now();
    for (size_t i = 0; i < n; i++) { d2s_buffered(v[i], buf); sink += strlen(buf); }
    double t1 = now();
    for (size_t i = 0; i < n; i++) { snprintf(buf, sizeof buf, "%.15g", v[i]); sink += strlen(buf); }
    double t2 = now();
    for (size_t i = 0; i < n; i++) { libc_shortest(v[i], buf); sink += strlen(buf); }
    double t3 = now();
    printf("n=%zu ryu_d2s=%.3fs printf_15g=%.3fs libc_shortest_loop=%.3fs (sink=%zu)\n",
           n, t1 - t0, t2 - t1, t3 - t2, (size_t)sink);
    return 0;
}
