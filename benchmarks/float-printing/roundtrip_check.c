/*
 * Correctness check for Ryu's d2s_buffered output on the vectors in doubles.bin.
 *
 * For every value it checks:
 *   1. the Ryu text parses back to the identical binary64 bit pattern;
 *   2. no string with one fewer significant digit parses back to that pattern
 *      (minimality);
 *   3. the Ryu digits equal the nearest candidate among decimals with the same
 *      digit count that round-trip (ties to the even last digit), compared as
 *      canonical decimal digits and exponent, not as binary64 values.
 * Exits with status 1 if any check fails.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include "ryu/ryu.h"

static uint64_t bits(double x) { uint64_t b; memcpy(&b, &x, 8); return b; }

/* Canonical decimal: digits without leading/trailing zeros, and the position
 * of the decimal point relative to the first digit. Returns the digit count. */
typedef struct { char d[32]; int n; int point; int zero; } Decimal;

static Decimal canon(const char *s) {
    Decimal r; memset(&r, 0, sizeof r);
    const char *p = s; if (*p == '-') p++;
    int ip = 0, seen_point = 0, exp10 = 0;
    char raw[64]; int m = 0;
    for (; *p && *p != 'E' && *p != 'e'; p++) {
        if (*p == '.') { seen_point = 1; continue; }
        raw[m++] = *p;
        if (!seen_point) ip++;
    }
    if (*p) exp10 = atoi(p + 1);
    int lead = 0;
    while (lead < m && raw[lead] == '0') lead++;
    if (lead == m) { r.zero = 1; return r; }
    int point = ip - lead + exp10;
    int end = m;
    while (end > lead && raw[end - 1] == '0') end--;
    for (int i = lead; i < end; i++) r.d[r.n++] = raw[i];
    r.point = point;
    return r;
}

static int same(Decimal a, Decimal b) {
    if (a.zero || b.zero) return a.zero == b.zero;
    return a.n == b.n && a.point == b.point && memcmp(a.d, b.d, (size_t)a.n) == 0;
}

/* Bracketing candidates with `digits` significant digits: the truncated exact
 * expansion of x (floor) and its successor (ceil). Both are written to the
 * output strings as "[-]d.dddde<exp>". ceil is only meaningful when
 * *has_ceil is set (the expansion is not exact at `digits`). */
static void bracket(double x, int digits, char *floor_s, char *ceil_s, int *has_ceil) {
    /* %.800e prints the exact expansion of any binary64 value. */
    char exact[1024];
    snprintf(exact, sizeof exact, "%.800e", x);
    char m[1024]; int k = 0;
    const char *p = exact; if (*p == '-') p++;
    for (; *p && *p != 'e'; p++) if (*p >= '0' && *p <= '9') m[k++] = *p;
    int ex = atoi(p + 1);
    int sign = x < 0;
    char head[64]; memcpy(head, m, (size_t)digits); head[digits] = 0;
    int rest = 0;
    for (int i = digits; i < k; i++) if (m[i] != '0') { rest = 1; break; }
    if (digits > 1)
        snprintf(floor_s, 96, "%s%c.%se%d", sign ? "-" : "", head[0], head + 1, ex);
    else
        snprintf(floor_s, 96, "%s%ce%d", sign ? "-" : "", head[0], ex);
    *has_ceil = rest;
    if (!rest) { ceil_s[0] = 0; return; }
    char inc[64]; memcpy(inc, head, (size_t)digits); inc[digits] = 0;
    int e2 = ex, carry = 1;
    for (int i = digits - 1; i >= 0 && carry; i--) {
        if (inc[i] == '9') inc[i] = '0'; else { inc[i]++; carry = 0; }
    }
    if (carry) { memmove(inc + 1, inc, (size_t)digits); inc[0] = '1'; inc[digits] = 0; e2 = ex + 1; }
    if (digits > 1)
        snprintf(ceil_s, 96, "%s%c.%se%d", sign ? "-" : "", inc[0], inc + 1, e2);
    else
        snprintf(ceil_s, 96, "%s%ce%d", sign ? "-" : "", inc[0], e2);
}

/* Minimality: does any decimal with `digits` significant digits round-trip?
 * Any such decimal lies between floor and ceil (both bracket x), and the
 * round-trip interval is convex and contains x, so checking the two bracketing
 * candidates is exhaustive. */
static int shorter_round_trips(double x, int digits) {
    char f[96], c[96]; int has_ceil;
    bracket(x, digits, f, c, &has_ceil);
    if (bits(strtod(f, NULL)) == bits(x)) return 1;
    return has_ceil && bits(strtod(c, NULL)) == bits(x);
}

/* Nearest among round-tripping candidates with `digits` significant digits:
 * the correctly rounded decimal if it round-trips, otherwise the other bracket.
 * Ties between equally close candidates resolve to the even last digit, which
 * printf's correct rounding also does. Writes the expected candidate. */
static void expected_nearest(double x, int digits, char *out) {
    char f[96], c[96]; int has_ceil;
    bracket(x, digits, f, c, &has_ceil);
    char nearest[96];
    snprintf(nearest, sizeof nearest, "%.*e", digits - 1, x);
    if (!has_ceil) { strcpy(out, f); return; }
    int nearest_is_floor = same(canon(nearest), canon(f));
    const char *other = nearest_is_floor ? c : f;
    if (bits(strtod(nearest, NULL)) == bits(x)) strcpy(out, nearest);
    else strcpy(out, other);
}

int main(void) {
    FILE *in = fopen("doubles.bin", "rb");
    FILE *ry = fopen("ryu.txt", "r");
    if (!in || !ry) { fprintf(stderr, "missing doubles.bin or ryu.txt\n"); return 2; }
    double x; char line[64], buf[64];
    long n = 0, rt_fail = 0, minimal_fail = 0, nearest_fail = 0;
    while (fread(&x, 8, 1, in) == 1) {
        if (!fgets(line, sizeof line, ry)) { fprintf(stderr, "ryu.txt is short\n"); return 2; }
        line[strcspn(line, "\n")] = 0;
        n++;
        if (bits(strtod(line, NULL)) != bits(x)) rt_fail++;
        if (x == 0) continue;
        Decimal rd = canon(line);
        if (rd.n > 1 && shorter_round_trips(x, rd.n - 1)) minimal_fail++;
        char expected[96];
        expected_nearest(x, rd.n, expected);
        if (!same(rd, canon(expected))) nearest_fail++;
    }
    fclose(in); fclose(ry);
    printf("values=%ld round_trip_failures=%ld minimality_failures=%ld nearest_failures=%ld\n",
           n, rt_fail, minimal_fail, nearest_fail);
    return (rt_fail || minimal_fail || nearest_fail) ? 1 : 0;
}
