// Decomposes the cost of building the string "user <i>" one million times.
// Each variant adds or removes one mechanism of Ashe's current lowering.
//   clang -O2 string_cost.c -o string_cost && ./string_cost <variant>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { N = 1000000 };
typedef struct { long length; char *data; long references; } Descriptor;
static Descriptor *all[N];

static Descriptor *make(char *data, long length) {
    Descriptor *d = malloc(sizeof *d);
    if (!d) abort();
    *d = (Descriptor){length, data, 1};
    return d;
}
static Descriptor *wrap(const char *text) {
    size_t length = strlen(text);
    char *copy = malloc(length + 1);
    if (!copy) abort();
    memcpy(copy, text, length + 1);
    return make(copy, (long)length);
}
static void release(Descriptor *d) { free(d->data); free(d); }

// 0: what Ashe emits today: asprintf, copy, descriptor, memory stream, descriptor.
static Descriptor *current(long i) {
    char *buffer = 0, *number = 0;
    size_t size = 0;
    FILE *stream = open_memstream(&buffer, &size);
    if (!stream) abort();
    fwrite("user ", 1, 5, stream);
    if (asprintf(&number, "%lld", (long long)i) < 0) abort();
    Descriptor *part = wrap(number);
    free(number);
    fwrite(part->data, 1, (size_t)part->length, stream);
    release(part);
    fclose(stream);
    return make(buffer, (long)size);
}
// 1: keep the stream, format the number without heap allocations.
static Descriptor *stream_only(long i) {
    char *buffer = 0;
    size_t size = 0;
    FILE *stream = open_memstream(&buffer, &size);
    if (!stream) abort();
    fwrite("user ", 1, 5, stream);
    char number[24];
    int n = snprintf(number, sizeof number, "%lld", (long long)i);
    fwrite(number, 1, (size_t)n, stream);
    fclose(stream);
    return make(buffer, (long)size);
}
// 2: no stream: stack buffer, then exact data allocation plus descriptor.
static Descriptor *stack_buffer(long i) {
    char buffer[64];
    int n = snprintf(buffer, sizeof buffer, "user %lld", (long long)i);
    char *data = malloc((size_t)n + 1);
    if (!data) abort();
    memcpy(data, buffer, (size_t)n + 1);
    return make(data, n);
}
static int digits(char *end, long i) {
    char *p = end;
    unsigned long v = i < 0 ? 0ul - (unsigned long)i : (unsigned long)i;
    do *--p = (char)('0' + v % 10); while (v /= 10);
    if (i < 0) *--p = '-';
    return (int)(end - p);
}
// 3: as 2, with direct digit conversion instead of snprintf.
static Descriptor *direct_digits(long i) {
    char number[24];
    int n = digits(number + 24, i);
    char *data = malloc((size_t)n + 6);
    if (!data) abort();
    memcpy(data, "user ", 5);
    memcpy(data + 5, number + 24 - n, (size_t)n);
    data[n + 5] = 0;
    return make(data, n + 5);
}
// 4: as 3, with header and bytes in one allocation.
static Descriptor *one_allocation(long i) {
    char number[24];
    int n = digits(number + 24, i);
    Descriptor *d = malloc(sizeof *d + (size_t)n + 6);
    if (!d) abort();
    char *data = (char *)(d + 1);
    memcpy(data, "user ", 5);
    memcpy(data + 5, number + 24 - n, (size_t)n);
    data[n + 5] = 0;
    *d = (Descriptor){n + 5, data, 1};
    return d;
}

int main(int argc, char **argv) {
    Descriptor *(*build[])(long) = {current, stream_only, stack_buffer, direct_digits, one_allocation};
    int variant = argc > 1 ? atoi(argv[1]) : 0;
    long found = 0, bytes = 0;
    for (long i = 0; i < N; i++) all[i] = build[variant](i);
    for (long i = 0; i < N; i++) {
        if (all[i]->length == 8 && !memcmp(all[i]->data, "user 777", 8)) found += i;
        bytes += all[i]->length;
    }
    for (long i = 0; i < N; i++) {
        if (variant == 4) free(all[i]); else release(all[i]);
    }
    printf("%ld %ld\n", found, bytes);
}
