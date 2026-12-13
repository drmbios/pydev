#define _POSIX_C_SOURCE 200809L

#include "cli.h"

#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

/* Interpreters that may be run, in order of preference. PATH is never used,
   so a directory planted earlier in PATH cannot substitute python3. */
static const char *const interpreters[] = {
    "/usr/bin/python3", "/usr/local/bin/python3", "/opt/homebrew/bin/python3"
};

/* First allowlisted interpreter that is a regular executable file not
   writable by group or others (symbolic links are resolved by stat). */
static const char *find_interpreter(void) {
    size_t index;
    for (index = 0; index < sizeof interpreters / sizeof interpreters[0]; ++index) {
        struct stat info;
        if (stat(interpreters[index], &info) != 0 || !S_ISREG(info.st_mode)) continue;
        if (!(info.st_mode & (S_IXUSR | S_IXGRP | S_IXOTH)) || (info.st_mode & (S_IWGRP | S_IWOTH))) continue;
        return interpreters[index];
    }
    return NULL;
}

int main(int argc, char **argv) {
    char **args;
    char *install_args[7];
    char *search_args[8];
    const char *interpreter;
    static const struct pydev_tool tool = {"qpipper", "{search|install} PACKAGE",
        "Run `python3 -m pip index versions -- PACKAGE` (search) or `python3 -m pip install -- "
        "PACKAGE` (install). python3 is the first of /usr/bin/python3, /usr/local/bin/python3 and "
        "/opt/homebrew/bin/python3 that is a regular executable not writable by group or others; "
        "PATH is never searched and no shell is used. PACKAGE must be 1-512 bytes and must not "
        "start with '-'."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc != 3 || (strcmp(argv[1], "install") && strcmp(argv[1], "search"))) pydev_usage(&tool);
    if (strlen(argv[2]) == 0 || strlen(argv[2]) > 512 || argv[2][0] == '-')
        pydev_usage_error(&tool, "invalid package specification length");
    interpreter = find_interpreter();
    if (!interpreter) {
        fputs("qpipper: no trusted python3 interpreter found (/usr/bin, /usr/local/bin, /opt/homebrew/bin)\n", stderr);
        return 127;
    }
    install_args[0] = (char *)interpreter; install_args[1] = "-m"; install_args[2] = "pip";
    install_args[3] = "install"; install_args[4] = "--"; install_args[5] = argv[2]; install_args[6] = NULL;
    search_args[0] = (char *)interpreter; search_args[1] = "-m"; search_args[2] = "pip";
    search_args[3] = "index"; search_args[4] = "versions"; search_args[5] = "--";
    search_args[6] = argv[2]; search_args[7] = NULL;
    args = !strcmp(argv[1], "search") ? search_args : install_args;
    execv(interpreter, args);
    fprintf(stderr, "qpipper: %s: %s\n", interpreter, strerror(errno));
    return 127;
}
