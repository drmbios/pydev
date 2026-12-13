#include "common.h"
#include "jsonfmt.h"
#include "cli.h"
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    char *text; size_t length; int result;
    static const struct pydev_tool tool = {"readjson", "FILE",
        "Validate a JSON document from a bounded regular file and pretty-print it with two-space indentation. Nesting is limited to 128 levels and formatted output to 64 MiB; invalid JSON or invalid UTF-8 is rejected with exit status 1."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc != 2) pydev_usage(&tool);
    if (read_file_bounded(argv[1], &text, &length)) return 1;
    result = print_json(text, length, 1);
    free(text);
    return result ? 1 : 0;
}
