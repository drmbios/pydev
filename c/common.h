#ifndef PYDEV_COMMON_H
#define PYDEV_COMMON_H

#include <stddef.h>

#define MAX_INPUT_SIZE (16U * 1024U * 1024U)

/* Command name used as the prefix of messages printed by common.c. */
extern const char *pydev_program;

int read_file_bounded(const char *path, char **data, size_t *length);
/* Fill buffer with bytes from the operating system's CSPRNG (getrandom or
   getentropy where available, otherwise /dev/urandom opened with O_CLOEXEC).
   Returns 0, or -1 with errno set; never falls back to a weaker source. */
int pydev_random_bytes(void *buffer, size_t length);
int parse_long(const char *text, long minimum, long maximum, long *value);

#endif
