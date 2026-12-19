#include <stdint.h>
#include <stdlib.h>
#include <string.h>

extern int32_t @@add@@(int64_t, int64_t, int64_t *);
extern int32_t @@scale@@(double, double, double *);
extern int32_t @@record@@(void);
extern int32_t @@zero@@(int64_t *);
extern int32_t @@panic_value@@(int64_t *);
extern int32_t @@panic_value_drop@@(int64_t *);
extern int32_t @@normalize@@(const uint8_t *, uint64_t, uint8_t **, uint64_t *);
extern void @@normalize@@_release(uint8_t *, uint64_t);
extern int32_t @@panic_text@@(const uint8_t *, uint64_t, uint8_t **, uint64_t *);
extern void @@panic_text@@_release(uint8_t *, uint64_t);
extern int32_t @@panic_text_drop@@(const uint8_t *, uint64_t, uint8_t **, uint64_t *);

int main(int argc, char **argv) {
    if (argc == 2 && strcmp(argv[1], "--panic-drop") == 0) {
        int64_t panic_value = 99;
        if (@@panic_value_drop@@(&panic_value) != 256 || panic_value != 0) return 22;
        const uint8_t panic_input[] = {'x'};
        uint8_t *panic_output = (uint8_t *)1;
        uint64_t panic_output_length = 1;
        if (@@panic_text_drop@@(panic_input, sizeof(panic_input), &panic_output, &panic_output_length) != 256) return 23;
        if (panic_output != NULL || panic_output_length != 0) return 24;
        return 0;
    }
    if (argc != 1) return 25;

    int64_t integer = 99;
    if (@@add@@(20, 22, &integer) != 0 || integer != 42) return 1;
    double floating = 0.0;
    if (@@scale@@(2.5, 4.0, &floating) != 0 || floating != 10.0) return 2;
    if (@@record@@() != 0) return 3;
    if (@@zero@@(&integer) != 0 || integer != 19) return 4;
    integer = 77;
    if (@@panic_value@@(&integer) != 256 || integer != 0) return 5;
    if (@@panic_value@@(NULL) != 1) return 6;

    const uint8_t nul_input[] = {' ', 'a', 0, 'b', ' '};
    uint8_t *output = NULL;
    uint64_t output_length = 0;
    if (@@normalize@@(nul_input, sizeof(nul_input), &output, &output_length) != 0) return 7;
    const uint8_t nul_expected[] = {'a', 0, 'b'};
    if (output_length != sizeof(nul_expected) || memcmp(output, nul_expected, sizeof(nul_expected)) != 0) return 8;
    @@normalize@@_release(output, output_length);

    const uint8_t unicode_input[] = {' ', 0xe2, 0x98, 0x83, ' '};
    output = NULL;
    output_length = 0;
    if (@@normalize@@(unicode_input, sizeof(unicode_input), &output, &output_length) != 0) return 9;
    const uint8_t unicode_expected[] = {0xe2, 0x98, 0x83};
    if (output_length != sizeof(unicode_expected) || memcmp(output, unicode_expected, sizeof(unicode_expected)) != 0) return 10;
    @@normalize@@_release(output, output_length);

    const uint8_t invalid_utf8[] = {0xff};
    output = (uint8_t *)1;
    output_length = 1;
    if (@@normalize@@(invalid_utf8, sizeof(invalid_utf8), &output, &output_length) != 2) return 11;
    if (output != NULL || output_length != 0) return 12;
    output = (uint8_t *)1;
    output_length = 1;
    if (@@normalize@@(NULL, 1, &output, &output_length) != 1) return 13;
    if (output != NULL || output_length != 0) return 14;
    if (@@normalize@@(NULL, 0, NULL, &output_length) != 1 || output_length != 0) return 15;
    output = (uint8_t *)1;
    if (@@normalize@@(NULL, 0, &output, NULL) != 1 || output != NULL) return 16;
    if (@@normalize@@(NULL, UINT64_MAX, &output, &output_length) != 3) return 17;
    output = (uint8_t *)1;
    output_length = 1;
    if (@@normalize@@(NULL, 0, &output, &output_length) != 0) return 18;
    if (output != NULL || output_length != 0) return 19;
    @@normalize@@_release(NULL, 0);

    output = (uint8_t *)1;
    output_length = 1;
    const uint8_t panic_input[] = {'x'};
    if (@@panic_text@@(panic_input, sizeof(panic_input), &output, &output_length) != 256) return 20;
    if (output != NULL || output_length != 0) return 21;
    return 0;
}
