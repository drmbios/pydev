#define _POSIX_C_SOURCE 200809L
#if defined(__APPLE__)
#define _DARWIN_C_SOURCE
#endif

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "cli.h"

#ifndef O_NOFOLLOW
#define O_NOFOLLOW 0
#endif
#ifndef O_CLOEXEC
#define O_CLOEXEC 0
#endif

#define MAX_TEXT_SIZE (1024U * 1024U)

int main(int argc, char **argv) {
    size_t length;
    size_t written = 0;
    int descriptor;
    int saved_error = 0;
    struct stat info;
    /* O_NONBLOCK: opening a FIFO with no reader fails (ENXIO) instead of hanging. */
    int flags = O_WRONLY | O_CREAT | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK;
    static const struct pydev_tool tool = {"write2file", "FILE TEXT",
        "Create or truncate the regular file FILE and write TEXT (at most 1 MiB) to it, without a "
        "trailing newline. A symbolic link in the final path component, FIFOs and devices are "
        "refused. New files get mode 0666 minus the umask."};

    pydev_cli_begin(&tool, argc, argv);
    if (argc != 3) pydev_usage(&tool);
    length = strlen(argv[2]);
    if (length > MAX_TEXT_SIZE) {
        pydev_usage_error(&tool, "text exceeds 1 MiB limit");
    }
    descriptor = open(argv[1], flags, 0666);
    if (descriptor < 0) {
        int error = errno;
        fputs("write2file: ", stderr);
        pydev_fputs_escaped(stderr, argv[1]);
        fprintf(stderr, ": %s\n", error == ELOOP ? "refusing to follow a symbolic link" : strerror(error));
        return 1;
    }
    /* Truncate only after confirming a regular file, so a device is never truncated. */
    if (fstat(descriptor, &info) != 0 || !S_ISREG(info.st_mode)) {
        fputs("write2file: ", stderr);
        pydev_fputs_escaped(stderr, argv[1]);
        fputs(": not a regular file\n", stderr);
        (void)close(descriptor);
        return 1;
    }
    if (ftruncate(descriptor, 0) != 0) saved_error = errno;
    while (!saved_error && written < length) {
        ssize_t count = write(descriptor, argv[2] + written, length - written);
        if (count > 0) written += (size_t)count;
        else if (count < 0 && errno == EINTR) continue;
        else {
            saved_error = count < 0 ? errno : EIO;
            break;
        }
    }
    if (close(descriptor) != 0 && !saved_error) saved_error = errno;
    if (saved_error) {
        fputs("write2file: ", stderr);
        pydev_fputs_escaped(stderr, argv[1]);
        fprintf(stderr, ": write failed: %s\n", strerror(saved_error));
        return 1;
    }
    printf("saved %zu bytes to ", length);
    pydev_fputs_escaped(stdout, argv[1]);
    putchar('\n');
    return fflush(stdout) == 0 && !ferror(stdout) ? 0 : 1;
}
