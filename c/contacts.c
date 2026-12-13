#include "common.h"
#include "cli.h"
#include <ctype.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int begins_ci(const char *line, size_t length, const char *word) {
    size_t i, n = strlen(word);
    if (length < n) return 0;
    for (i = 0; i < n; ++i)
        if (tolower((unsigned char)line[i]) != tolower((unsigned char)word[i])) return 0;
    return 1;
}

int main(int argc, char **argv) {
    char *text, *line, *next; size_t length, contacts = 0, phones = 0; int inside = 0;
    static const struct pydev_tool tool = {"contacts", "FILE.vcf",
        "Print the FN (name) and TEL (telephone) values of every BEGIN:VCARD ... END:VCARD block in a "
        "bounded vCard file, followed by a summary line. Values are escaped so control characters "
        "cannot reach the terminal. Exits with status 1 when the last vCard is not terminated."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc != 2) pydev_usage(&tool);
    if (read_file_bounded(argv[1], &text, &length)) return 1;
    (void)length;
    line = text;
    while (line && *line) {
        size_t n; next = strchr(line, '\n'); if (next) *next++ = '\0';
        n = strlen(line); if (n && line[n - 1] == '\r') line[--n] = '\0';
        if (begins_ci(line, n, "BEGIN:VCARD")) inside = 1;
        else if (inside && begins_ci(line, n, "END:VCARD")) { contacts++; inside = 0; }
        else if (inside && begins_ci(line, n, "FN:")) {
            pydev_fwrite_escaped(stdout, line + 3, n - 3U); putchar('\n');
        } else if (inside && begins_ci(line, n, "TEL")) {
            char *colon = memchr(line, ':', n);
            if (colon) {
                fputs("  ", stdout);
                pydev_fwrite_escaped(stdout, colon + 1, n - (size_t)(colon + 1 - line));
                putchar('\n'); phones++;
            }
        }
        line = next;
    }
    printf("Total contacts: %zu; phone numbers: %zu\n", contacts, phones);
    free(text);
    if (fflush(stdout) != 0 || ferror(stdout)) return 1;
    return inside ? 1 : 0;
}
