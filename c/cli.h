#ifndef PYDEV_CLI_H
#define PYDEV_CLI_H

/* Uniform command-line contract shared by every C tool (header-only so that
   tools which do not link common.c can use it too):
     NAME --help / -h     usage, description and options on stdout, exit 0
     NAME --version / -V  "NAME (pydev c) VERSION" on stdout, exit 0
     usage errors         usage line on stderr, exit 2
   plus the terminal-safe escaping used for every untrusted string. */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PYDEV_VERSION "2.0.0"

struct pydev_tool {
    const char *name;  /* command name, never argv[0] */
    const char *usage; /* synopsis without the command name */
    const char *about; /* one-paragraph description */
};

static inline void pydev_print_help(const struct pydev_tool *tool) {
    printf("usage: %s %s\n\n%s\n\n", tool->name, tool->usage, tool->about);
    puts("  -h, --help     show this help and exit");
    puts("  -V, --version  show the version and exit");
}

/* Handle --help/--version when given as the first argument. Never reads stdin. */
static inline void pydev_cli_begin(const struct pydev_tool *tool, int argc, char **argv) {
#ifdef PYDEV_COMMON_H
    pydev_program = tool->name; /* prefix for messages printed by common.c */
#endif
    if (argc < 2 || !argv[1]) return;
    if (!strcmp(argv[1], "-h") || !strcmp(argv[1], "--help")) {
        pydev_print_help(tool);
        exit(fflush(stdout) == 0 && !ferror(stdout) ? 0 : 1);
    }
    if (!strcmp(argv[1], "-V") || !strcmp(argv[1], "--version")) {
        printf("%s (pydev c) %s\n", tool->name, PYDEV_VERSION);
        exit(fflush(stdout) == 0 && !ferror(stdout) ? 0 : 1);
    }
}

/* Render bytes so that no control character, escape sequence or invalid
   UTF-8 reaches the terminal: printable ASCII is kept, a backslash becomes
   "\\" and every other byte becomes "\xNN" (same as rust/src/text.rs). */
static inline void pydev_fwrite_escaped(FILE *output, const void *data, size_t length) {
    const unsigned char *bytes = data;
    size_t index;
    for (index = 0; index < length; ++index) {
        unsigned char byte = bytes[index];
        if (byte == '\\') fputs("\\\\", output);
        else if (byte >= 0x20U && byte <= 0x7eU) putc(byte, output);
        else fprintf(output, "\\x%02x", (unsigned)byte);
    }
}

static inline void pydev_fputs_escaped(FILE *output, const char *text) {
    pydev_fwrite_escaped(output, text ? text : "", text ? strlen(text) : 0U);
}

enum { PYDEV_LINE_OK = 0, PYDEV_LINE_EOF = -1, PYDEV_LINE_LONG = 1, PYDEV_LINE_NUL = 2 };

/* Read one line of at most size - 2 bytes (without its newline) into buffer.
   Unlike fgets, a NUL byte cannot hide the newline: the whole line is always
   consumed, and an over-long line or one containing NUL is reported as such
   (PYDEV_LINE_LONG / PYDEV_LINE_NUL) instead of leaking into the next read. */
static inline int pydev_read_line(FILE *input, char *buffer, size_t size) {
    size_t used = 0;
    int character, status = PYDEV_LINE_OK, any = 0;
    if (size < 2U) return PYDEV_LINE_EOF;
    while ((character = getc(input)) != EOF) {
        any = 1;
        if (character == '\n') break;
        if (status != PYDEV_LINE_OK) continue;
        if (character == '\0') status = PYDEV_LINE_NUL;
        else if (used + 2U > size) status = PYDEV_LINE_LONG;
        else buffer[used++] = (char)character;
    }
    buffer[used] = '\0';
    return any ? status : PYDEV_LINE_EOF;
}

/* Print the bare usage line on stderr and exit with status 2. */
static inline _Noreturn void pydev_usage(const struct pydev_tool *tool) {
    fprintf(stderr, "usage: %s %s\n", tool->name, tool->usage);
    exit(2);
}

/* Report a usage error (message is escaped) and exit with status 2. */
static inline _Noreturn void pydev_usage_error(const struct pydev_tool *tool, const char *message) {
    fprintf(stderr, "%s: ", tool->name);
    pydev_fputs_escaped(stderr, message);
    fprintf(stderr, "\nusage: %s %s\nTry '%s --help' for more information.\n",
            tool->name, tool->usage, tool->name);
    exit(2);
}

#endif
