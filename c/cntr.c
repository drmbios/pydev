#include "common.h"
#include "cli.h"
#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    char *text;
    size_t length, i;
    unsigned long counts[26] = {0};
    static const struct pydev_tool tool = {"cntr", "FILE",
        "Count case-insensitive ASCII letter frequencies in a bounded regular file."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc != 2) pydev_usage(&tool);
    if (read_file_bounded(argv[1], &text, &length)) return 1;
    for (i = 0; i < length; ++i) {
        unsigned char ch = (unsigned char)text[i];
        if (isalpha(ch)) counts[tolower(ch) - 'a']++;
    }
    for (i = 0; i < 26; ++i) printf("%c %lu\n", (int)('a' + i), counts[i]);
    free(text);
    return fflush(stdout) == 0 && !ferror(stdout) ? 0 : 1;
}
