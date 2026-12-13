#include "common.h"
#include "cli.h"

#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>

#define DEFAULT_MINIMUM 4L
#define MAXIMUM_MINIMUM 4096L

int main(int argc, char **argv) {
    char *data = NULL;
    size_t length = 0;
    size_t start = 0;
    size_t index = 0;
    long minimum = DEFAULT_MINIMUM;

    static const struct pydev_tool tool = {"stringsx", "FILE [MIN_LENGTH:1-4096]",
        "Print every run of at least MIN_LENGTH (default 4) printable ASCII bytes (0x20-0x7e) found "
        "in a bounded regular file, one run per line. Inputs over 16 MiB are rejected."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc < 2 || argc > 3) pydev_usage(&tool);
    if (argc == 3 && parse_long(argv[2], 1, MAXIMUM_MINIMUM, &minimum) != 0)
        pydev_usage_error(&tool, "MIN_LENGTH must be an integer from 1 to 4096");
    if (read_file_bounded(argv[1], &data, &length) != 0) return 1;

    while (index <= length) {
        if (index < length && isprint((unsigned char)data[index])) {
            ++index;
            continue;
        }
        if (index - start >= (size_t)minimum) {
            if (fwrite(data + start, 1, index - start, stdout) != index - start || putchar('\n') == EOF) {
                perror("stringsx: stdout");
                free(data);
                return 1;
            }
        }
        ++index;
        start = index;
    }
    free(data);
    return fflush(stdout) == 0 && !ferror(stdout) ? 0 : 1;
}
