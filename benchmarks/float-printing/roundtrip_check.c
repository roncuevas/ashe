/*
 * Correctness check for Ryu's d2s_buffered output on the vectors in doubles.bin.
 *
 * For every value it checks:
 *   1. the Ryu text parses back to the identical binary64 bit pattern;
 *   2. no string with one fewer significant digit parses back to that pattern
 *      (minimality);
 *   3. the Ryu digits equal the correctly rounded decimal at the same digit
 *      count (nearest), compared as canonical decimal digits and exponent, not
 *      as binary64 values, so distinct decimals are never merged.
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

/* Any decimal with `digits` significant digits that parses back to x must be
 * the truncated exact expansion of x (floor) or its successor (ceil): both
 * bracket x, and the round-trip interval is convex and contains x. The interval
 * is asymmetric at powers of two, so the nearest decimal alone is not enough.
 * %.800e prints the exact expansion of any binary64 value. */
static int shorter_round_trips(double x, int digits) {
    char exact[1024];
    snprintf(exact, sizeof exact, "%.800e", x);
    char m[1024]; int k = 0; int ex = 0;
    const char *p = exact; if (*p == '-') p++;
    for (; *p && *p != 'e'; p++) if (*p >= '0' && *p <= '9') m[k++] = *p;
    ex = atoi(p + 1);
    char floor_s[64]; char ceil_s[64];
    /* Floor: first `digits` digits; remainder decides whether ceil differs. */
    int nonzero_rest = 0;
    for (int i = digits; i < k; i++) if (m[i] != '0') { nonzero_rest = 1; break; }
    char head[64]; memcpy(head, m, (size_t)digits); head[digits] = 0;
    int sign = x < 0;
    snprintf(floor_s, sizeof floor_s, "%s%c.%se%d", sign ? "-" : "", head[0], digits > 1 ? head + 1 : "0", ex);
    if (digits == 1) snprintf(floor_s, sizeof floor_s, "%s%ce%d", sign ? "-" : "", head[0], ex);
    if (bits(strtod(floor_s, NULL)) == bits(x)) return 1;
    if (!nonzero_rest) return 0;
    /* Ceil: increment the `digits`-digit integer head. */
    char inc[64]; memcpy(inc, head, (size_t)digits); inc[digits] = 0;
    int e2 = ex; int carry = 1;
    for (int i = digits - 1; i >= 0 && carry; i--) {
        if (inc[i] == '9') { inc[i] = '0'; } else { inc[i]++; carry = 0; }
    }
    if (carry) { memmove(inc + 1, inc, (size_t)digits); inc[0] = '1'; inc[digits] = 0; e2 = ex + 1; }
    snprintf(ceil_s, sizeof ceil_s, "%s%c%s%se%d", sign ? "-" : "", inc[0],
             digits > 1 ? "." : "", digits > 1 ? inc + 1 : "", e2);
    return bits(strtod(ceil_s, NULL)) == bits(x);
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
        snprintf(buf, sizeof buf, "%.*e", rd.n - 1, x);
        if (!same(rd, canon(buf))) nearest_fail++;
    }
    fclose(in); fclose(ry);
    printf("values=%ld round_trip_failures=%ld minimality_failures=%ld nearest_failures=%ld\n",
           n, rt_fail, minimal_fail, nearest_fail);
    return (rt_fail || minimal_fail || nearest_fail) ? 1 : 0;
}
