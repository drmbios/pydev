#include "common.h"
#include "jsonfmt.h"
#include "cli.h"
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    char *text; size_t length; int result;
    static const struct pydev_tool tool = {"rdr2dot0", "FILE",
        "Validate a JSON document from a bounded regular file and print it unchanged. Nesting is limited to 128 levels; invalid JSON or invalid UTF-8 is rejected with exit status 1. Control characters inside strings are shown as JSON escapes."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc != 2) pydev_usage(&tool);
    if (read_file_bounded(argv[1], &text, &length)) return 1;
    result = print_json(text, length, 0);
    free(text);
    return result ? 1 : 0;
}
