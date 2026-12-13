#include "cli.h"

#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static void binary(uint64_t value) {
    char bits[65];
    size_t index = sizeof bits;
    bits[--index] = '\0';
    do { bits[--index] = (char)('0' + (value & 1U)); value >>= 1U; } while (value != 0U);
    printf("binary:  %s\n", &bits[index]);
}

static int digit_value(unsigned char character) {
    if (character >= '0' && character <= '9') return character - '0';
    if (character >= 'a' && character <= 'f') return character - 'a' + 10;
    if (character >= 'A' && character <= 'F') return character - 'A' + 10;
    return 99;
}

/* Strict unsigned 64-bit parser: decimal digits, 0x/0X hexadecimal, 0o/0O or
   a leading 0 octal, 0b/0B binary. No whitespace, sign or suffix is accepted
   (strtoumax skips leading spaces and wraps "-1"), and overflow is an error. */
static int parse_unsigned(const char *text, uint64_t *value) {
    unsigned base = 10U;
    uint64_t result = 0;
    if (text[0] == '0' && (text[1] == 'x' || text[1] == 'X')) { base = 16U; text += 2; }
    else if (text[0] == '0' && (text[1] == 'o' || text[1] == 'O')) { base = 8U; text += 2; }
    else if (text[0] == '0' && (text[1] == 'b' || text[1] == 'B')) { base = 2U; text += 2; }
    else if (text[0] == '0' && text[1] != '\0') { base = 8U; text += 1; }
    if (*text == '\0') return -1;
    for (; *text; ++text) {
        int digit = digit_value((unsigned char)*text);
        if ((unsigned)digit >= base) return -1;
        if (result > (UINT64_MAX - (uint64_t)digit) / base) return -1;
        result = result * base + (uint64_t)digit;
    }
    *value = result;
    return 0;
}

int main(int argc, char **argv) {
    uint64_t value;
    static const struct pydev_tool tool = {"numconv", "NUMBER",
        "Show an unsigned 64-bit integer in decimal, hexadecimal, octal and binary. NUMBER is "
        "decimal digits, or hexadecimal with a 0x prefix, octal with a 0o prefix or a leading 0, "
        "or binary with a 0b prefix. Whitespace, signs, negative and overflowing values are "
        "rejected."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc != 2) pydev_usage(&tool);
    if (argv[1][0] == '-') {
        fputs("numconv: negative values are not supported\n", stderr);
        return 2;
    }
    if (parse_unsigned(argv[1], &value) != 0) {
        fputs("numconv: invalid or overflowing integer: ", stderr);
        pydev_fputs_escaped(stderr, argv[1]);
        putc('\n', stderr);
        return 2;
    }
    printf("decimal: %" PRIu64 "\nhex:     0x%" PRIx64 "\noctal:   0%" PRIo64 "\n",
           value, value, value);
    binary(value);
    return fflush(stdout) == 0 && !ferror(stdout) ? 0 : 1;
}
