#include "common.h"
#include "cli.h"
#include <errno.h>
#include <stdio.h>
#include <string.h>

/* Uniform value in [0, range) from the OS CSPRNG by rejection sampling; no
   time/pid fallback and no LCG. Returns -1 if the random source fails. */
static int random_below(unsigned range) {
    const unsigned limit = 256U - (256U % range);
    for (;;) {
        unsigned char byte;
        if (pydev_random_bytes(&byte, 1U) != 0) return -1;
        if (byte < limit) return (int)(byte % range);
    }
}

static int make_code(char code[5]) {
    char digits[] = "0123456789";
    size_t i;
    for (i = 0; i < 4; ++i) {
        int offset = random_below(10U - (unsigned)i);
        size_t pick;
        if (offset < 0) return -1;
        pick = i + (size_t)offset;
        { char tmp = digits[i]; digits[i] = digits[pick]; digits[pick] = tmp; }
        code[i] = digits[i];
    }
    code[4] = '\0';
    return 0;
}

static int valid_guess(const char *guess) {
    size_t i;
    if (strlen(guess) != 4) return 0;
    for (i = 0; i < 4; ++i) if (guess[i] < '0' || guess[i] > '9') return 0;
    return 1;
}

int main(int argc, char **argv) {
    char code[5], input[64];
    long attempts = 8, used = 0;
    static const struct pydev_tool tool = {"codebreaker", "[ATTEMPTS:1-100]",
        "Guess a secret code of four distinct digits drawn from the operating system's random "
        "source. After each guess you are told how many digits are in the right place and how many "
        "are misplaced. ATTEMPTS (default 8) is the number of guesses allowed; exits 0 when the "
        "code is found and 1 otherwise."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc > 2) pydev_usage(&tool);
    if (argc == 2 && parse_long(argv[1], 1, 100, &attempts))
        pydev_usage_error(&tool, "ATTEMPTS must be an integer from 1 to 100");
    if (make_code(code) != 0) {
        fprintf(stderr, "codebreaker: operating-system random source unavailable: %s\n", strerror(errno));
        return 1;
    }
    while (used < attempts) {
        int exact = 0, common = 0, seen[10] = {0};
        int status;
        size_t i;
        fputs("Guess the 4-digit code: ", stdout); fflush(stdout);
        status = pydev_read_line(stdin, input, sizeof input);
        if (status == PYDEV_LINE_EOF) { fputs("codebreaker: input ended\n", stderr); return 1; }
        if (status == PYDEV_LINE_LONG) { puts("Input too long."); continue; }
        if (status == PYDEV_LINE_NUL) { puts("Input contains a NUL byte."); continue; }
        input[strcspn(input, "\r")] = '\0';
        if (!valid_guess(input)) { puts("Enter exactly four digits."); continue; }
        used++;
        if (!strcmp(input, code)) { printf("Unlocked in %ld attempt(s)!\n", used); return 0; }
        for (i = 0; i < 4; ++i) {
            if (input[i] == code[i]) exact++;
            if (!seen[input[i] - '0']) {
                int a = 0, b = 0; size_t j;
                seen[input[i] - '0'] = 1;
                for (j = 0; j < 4; ++j) { a += input[j] == input[i]; b += code[j] == input[i]; }
                common += a < b ? a : b;
            }
        }
        printf("%d exact, %d misplaced; %ld left.\n", exact, common - exact, attempts - used);
    }
    printf("Game over. The code was %s.\n", code);
    return 1;
}
