#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "ryu/ryu.h"

static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec * 1e-9; }

/* libc alternative: smallest precision whose decimal text reads back exactly.
 * At each precision p, the correctly rounded candidate is tried first, then
 * its two neighbours in the last digit: the round-trip interval is asymmetric
 * at powers of two, so the nearest candidate alone can miss a shorter result.
 * Mantissa digits are D (p digits) and exponent E: value = D * 10^(E-p+1). */
static int format_candidate(const char *digits, int p, int exponent, char *out) {
    if (p > 1) return snprintf(out, 64, "%c.%se%d", digits[0], digits + 1, exponent);
    return snprintf(out, 64, "%ce%d", digits[0], exponent);
}

static int libc_shortest(double x, char *out) {
    for (int p = 1; p <= 17; p++) {
        char nearest[64];
        snprintf(nearest, sizeof nearest, "%.*e", p - 1, x);
        if (strtod(nearest, NULL) == x) { strcpy(out, nearest); return p; }
        /* Parse the nearest candidate's p digits and exponent. */
        char digits[24]; int k = 0; const char *q = nearest; if (*q == '-') q++;
        for (; *q && *q != 'e'; q++) if (*q >= '0' && *q <= '9') digits[k++] = *q;
        digits[k] = 0;
        int exponent = atoi(q + 1);
        int neg = x < 0;
        for (int dir = -1; dir <= 1; dir += 2) {
            char d[24]; memcpy(d, digits, (size_t)p + 1); d[p] = 0;
            int e = exponent; int carry = dir;
            for (int i = p - 1; i >= 0 && carry; i--) {
                int v = (d[i] - '0') + carry;
                if (v > 9) { d[i] = '0'; carry = 1; }
                else if (v < 0) { d[i] = '9'; carry = -1; }
                else { d[i] = (char)('0' + v); carry = 0; }
            }
            if (carry == 1) { memmove(d + 1, d, (size_t)p); d[0] = '1'; d[p] = 0; e += 1; }
            if (carry == -1) {  /* 10^(p-1) minus one: 99...9 one decade lower */
                memset(d, '9', (size_t)p); d[p] = 0; e -= 1;
            }
            char cand[64];
            format_candidate(d, p, e, cand);
            if (neg) { memmove(cand + 1, cand, strlen(cand) + 1); cand[0] = '-'; }
            if (strtod(cand, NULL) == x) { strcpy(out, cand); return p; }
        }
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
