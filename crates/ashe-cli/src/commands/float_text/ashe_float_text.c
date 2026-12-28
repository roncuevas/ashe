/*
 * Ashe textual layout for binary32 and binary64 (docs/FLOAT64_TEXT_FORMAT.md).
 *
 * Digits come from the vendored Ryu cores (ryu/ryu_d2s.c for Float64 and
 * ryu/ryu_f2s.c for Float32); this file owns the textual layout shared by both
 * widths: decimal point, signed zero, special values, scientific notation
 * thresholds, and the exponent form. It never calls printf or reads the locale.
 *
 * ashe_float64_text and ashe_float32_text return pointers into thread-local
 * buffers that stay valid until the next call of the same function on the same
 * thread. The generated code copies the text immediately (into stdout or an
 * owned String).
 */

#include <math.h>
#include <stdlib.h>
#include <string.h>

/* Each translation unit defines exactly one of ASHE_FLOAT_TEXT_BINARY64 or
 * ASHE_FLOAT_TEXT_BINARY32 before this file, which selects its entry point. The
 * Ryu unit of that width is concatenated in the same translation unit. */

/* Vendored Ryu entry points. Declared again so this file also compiles alone. */
int ashe_ryu_d2s_buffered_n(double value, char *result);
int ashe_ryu_f2s_buffered_n(float value, char *result);

/* The layout never exceeds 48 bytes for either width (sign, up to 17 digits,
 * decimal point, and the scientific exponent). */
#define ASHE_FLOAT_TEXT_CAPACITY 48

/* Classifies NaN, infinities, and signed zeros; returns NULL for finite nonzero
 * values. Widening a float to double is exact, so this only classifies and does
 * not change the printed value. */
static const char *float_special_text(double value) {
    if (isnan(value)) {
        return "nan";
    }
    if (isinf(value)) {
        return value < 0 ? "-inf" : "inf";
    }
    if (value == 0) {
        return signbit(value) ? "-0.0" : "0.0";
    }
    return NULL;
}

/* Lays out Ryu's `[-]d[.ddd]E[+-]exp` text as Ashe's textual form in `out`.
 * Shared by both widths: only the digit source differs. */
static const char *format_shortest(const char *shortest, char *out) {
    char *o = out;
    const char *p = shortest;
    int negative = 0;
    if (*p == '-') {
        negative = 1;
        p++;
    }
    /* Ryu emits at most 17 significant digits for binary64 and 9 for binary32. */
    char digits[20];
    int count = 0;
    int integer_digits = 0;
    int seen_point = 0;
    for (; *p && *p != 'E'; p++) {
        if (*p == '.') {
            seen_point = 1;
            continue;
        }
        digits[count++] = *p;
        if (!seen_point) {
            integer_digits++;
        }
    }
    int exponent = 0;
    if (*p == 'E') {
        exponent = (int)strtol(p + 1, NULL, 10);
    }
    /* Drop leading zeros (they move the point) and trailing zeros. */
    int lead = 0;
    while (lead < count && digits[lead] == '0') {
        lead++;
    }
    int point = integer_digits - lead + exponent;
    int end = count;
    while (end > lead && digits[end - 1] == '0') {
        end--;
    }
    int n = end - lead;
    const char *d = digits + lead;

    if (negative) {
        *o++ = '-';
    }
    int scientific_exponent = point - 1;
    if (scientific_exponent < -4 || scientific_exponent >= 16) {
        /* d[.ddd]e[+-]XX, at least two exponent digits. */
        *o++ = d[0];
        if (n > 1) {
            *o++ = '.';
            memcpy(o, d + 1, (size_t)(n - 1));
            o += n - 1;
        }
        *o++ = 'e';
        *o++ = scientific_exponent < 0 ? '-' : '+';
        int magnitude = scientific_exponent < 0 ? -scientific_exponent : scientific_exponent;
        if (magnitude >= 100) {
            *o++ = (char)('0' + magnitude / 100);
        }
        *o++ = (char)('0' + (magnitude / 10) % 10);
        *o++ = (char)('0' + magnitude % 10);
    } else if (point <= 0) {
        /* 0.000ddd */
        *o++ = '0';
        *o++ = '.';
        for (int i = 0; i < -point; i++) {
            *o++ = '0';
        }
        memcpy(o, d, (size_t)n);
        o += n;
    } else if (point >= n) {
        /* ddd000.0 */
        memcpy(o, d, (size_t)n);
        o += n;
        for (int i = 0; i < point - n; i++) {
            *o++ = '0';
        }
        *o++ = '.';
        *o++ = '0';
    } else {
        /* ddd.ddd */
        memcpy(o, d, (size_t)point);
        o += point;
        *o++ = '.';
        memcpy(o, d + point, (size_t)(n - point));
        o += n - point;
    }
    *o = '\0';
    return out;
}

#if defined(ASHE_FLOAT_TEXT_BINARY64)
const char *ashe_float64_text(double value) {
    static _Thread_local char out[ASHE_FLOAT_TEXT_CAPACITY];
    char shortest[32];
    const char *special = float_special_text(value);
    if (special != NULL) {
        return special;
    }
    /* d2s_buffered_n returns the length and does not terminate the string. */
    int length = ashe_ryu_d2s_buffered_n(value, shortest);
    shortest[length] = '\0';
    return format_shortest(shortest, out);
}

#endif

#if defined(ASHE_FLOAT_TEXT_BINARY32)
const char *ashe_float32_text(float value) {
    static _Thread_local char out[ASHE_FLOAT_TEXT_CAPACITY];
    char shortest[32];
    const char *special = float_special_text((double)value);
    if (special != NULL) {
        return special;
    }
    /* f2s_buffered_n returns the length and does not terminate the string. */
    int length = ashe_ryu_f2s_buffered_n(value, shortest);
    shortest[length] = '\0';
    return format_shortest(shortest, out);
}
#endif
