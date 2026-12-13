#define _POSIX_C_SOURCE 200809L

#include "common.h"

#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#if defined(__has_include)
#if __has_include(<sys/random.h>)
#include <sys/random.h>
#define PYDEV_HAVE_SYS_RANDOM 1
#endif
#endif

#ifndef O_NOFOLLOW
#define O_NOFOLLOW 0
#endif
#ifndef O_CLOEXEC
#define O_CLOEXEC 0
#endif

#define INITIAL_CAPACITY 4096U

const char *pydev_program = "pydev";

/* "PROGRAM: PATH: MESSAGE" with the path escaped for the terminal. */
static void report(const char *path, const char *message) {
    const unsigned char *cursor = (const unsigned char *)path;
    fprintf(stderr, "%s: ", pydev_program);
    for (; *cursor; ++cursor) {
        if (*cursor == '\\') fputs("\\\\", stderr);
        else if (*cursor >= 0x20U && *cursor <= 0x7eU) putc(*cursor, stderr);
        else fprintf(stderr, "\\x%02x", (unsigned)*cursor);
    }
    fprintf(stderr, ": %s\n", message);
}

static int same_file(const struct stat *before, const struct stat *after) {
    return before->st_dev == after->st_dev && before->st_ino == after->st_ino &&
           before->st_size == after->st_size &&
#if defined(__APPLE__)
           before->st_mtimespec.tv_sec == after->st_mtimespec.tv_sec &&
           before->st_mtimespec.tv_nsec == after->st_mtimespec.tv_nsec;
#else
           before->st_mtim.tv_sec == after->st_mtim.tv_sec &&
           before->st_mtim.tv_nsec == after->st_mtim.tv_nsec;
#endif
}

/* Read a regular file of at most MAX_INPUT_SIZE bytes. A final symbolic link
   is never followed, FIFOs and devices are refused without blocking, and the
   read fails if the file is replaced, grows or is modified meanwhile (same
   rules as rust/src/input.rs). */
int read_file_bounded(const char *path, char **data, size_t *length) {
    struct stat before, after;
    char *buffer = NULL;
    size_t capacity;
    size_t used = 0;
    int descriptor;

    if (!path || !data || !length) {
        errno = EINVAL;
        perror("read_file_bounded");
        return -1;
    }
    *data = NULL;
    *length = 0;
    descriptor = open(path, O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
    if (descriptor < 0) {
        report(path, errno == ELOOP ? "symbolic links are not followed" : strerror(errno));
        return -1;
    }
    if (fstat(descriptor, &before) != 0) {
        report(path, strerror(errno));
        close(descriptor);
        return -1;
    }
    if (!S_ISREG(before.st_mode)) {
        report(path, "unsupported input type (regular files only)");
        close(descriptor);
        return -1;
    }
    if (before.st_size < 0 || (uintmax_t)before.st_size > (uintmax_t)MAX_INPUT_SIZE) {
        report(path, "input exceeds 16777216-byte limit");
        close(descriptor);
        return -1;
    }
    capacity = before.st_size > 0 ? (size_t)before.st_size : INITIAL_CAPACITY;
    buffer = malloc(capacity + 1U);
    if (!buffer) {
        report(path, "out of memory");
        close(descriptor);
        return -1;
    }

    for (;;) {
        ssize_t count;
        if (used == capacity) {
            if (capacity == MAX_INPUT_SIZE) {
                unsigned char extra;
                do count = read(descriptor, &extra, 1); while (count < 0 && errno == EINTR);
                if (count != 0) {
                    report(path, count > 0 ? "input grew beyond the configured limit" : strerror(errno));
                    goto fail;
                }
                break;
            }
            {
                size_t grown_capacity = capacity > MAX_INPUT_SIZE / 2U
                    ? MAX_INPUT_SIZE
                    : capacity * 2U;
                char *grown = realloc(buffer, grown_capacity + 1U);
                if (!grown) {
                    report(path, "out of memory");
                    goto fail;
                }
                buffer = grown;
                capacity = grown_capacity;
            }
        }
        do count = read(descriptor, buffer + used, capacity - used);
        while (count < 0 && errno == EINTR);
        if (count > 0) used += (size_t)count;
        else if (count == 0) break;
        else {
            report(path, strerror(errno));
            goto fail;
        }
    }
    if (fstat(descriptor, &after) != 0) {
        report(path, strerror(errno));
        goto fail;
    }
    if (!same_file(&before, &after) || (uintmax_t)used != (uintmax_t)after.st_size) {
        report(path, "input changed while being read");
        goto fail;
    }
    if (close(descriptor) != 0) {
        report(path, strerror(errno));
        free(buffer);
        return -1;
    }
    buffer[used] = '\0';
    *data = buffer;
    *length = used;
    return 0;

fail:
    free(buffer);
    close(descriptor);
    return -1;
}

static int urandom_bytes(unsigned char *bytes, size_t length) {
    struct stat info;
    size_t offset = 0;
    int descriptor = open("/dev/urandom", O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
    if (descriptor < 0) return -1;
    if (fstat(descriptor, &info) != 0) {
        int saved = errno;
        close(descriptor);
        errno = saved;
        return -1;
    }
    if (!S_ISCHR(info.st_mode)) {
        close(descriptor);
        errno = EINVAL;
        return -1;
    }
    while (offset < length) {
        ssize_t count = read(descriptor, bytes + offset, length - offset);
        if (count > 0) offset += (size_t)count;
        else if (count < 0 && errno == EINTR) continue;
        else {
            int saved = count < 0 ? errno : EIO;
            close(descriptor);
            errno = saved;
            return -1;
        }
    }
    return close(descriptor);
}

int pydev_random_bytes(void *buffer, size_t length) {
    unsigned char *bytes = buffer;
#if defined(PYDEV_HAVE_SYS_RANDOM) && defined(__linux__)
    size_t offset = 0;
    while (offset < length) {
        ssize_t count = getrandom(bytes + offset, length - offset, 0);
        if (count > 0) offset += (size_t)count;
        else if (count < 0 && errno == EINTR) continue;
        else if (count < 0 && errno == ENOSYS && offset == 0) return urandom_bytes(bytes, length);
        else { if (count == 0) errno = EIO; return -1; }
    }
    return 0;
#elif defined(PYDEV_HAVE_SYS_RANDOM) && (defined(__APPLE__) || defined(__OpenBSD__) || defined(__FreeBSD__))
    while (length > 0) {
        size_t chunk = length < 256U ? length : 256U; /* getentropy limit */
        if (getentropy(bytes, chunk) != 0)
            return errno == ENOSYS ? urandom_bytes(bytes, length) : -1;
        bytes += chunk;
        length -= chunk;
    }
    return 0;
#else
    return urandom_bytes(bytes, length);
#endif
}

int parse_long(const char *text, long minimum, long maximum, long *value) {
    char *end;
    long parsed;
    errno = 0;
    parsed = strtol(text, &end, 10);
    if (errno || end == text || *end != '\0' || parsed < minimum || parsed > maximum)
        return -1;
    *value = parsed;
    return 0;
}
