#include "common.h"
#include "cli.h"

#include <errno.h>
#include <stdio.h>
#include <string.h>

#define DEFAULT_LENGTH 24L
#define MAX_PASSWORD_LENGTH 4096L

static const char alphabet[] =
    "ABCDEFGHJKLMNPQRSTUVWXYZ"
    "abcdefghijkmnopqrstuvwxyz"
    "23456789"
    "!@#$%_-+=?";

/* OS CSPRNG (getrandom/getentropy, else /dev/urandom with O_CLOEXEC). */
static int fill_random(unsigned char *buffer, size_t length) {
    if (pydev_random_bytes(buffer, length) != 0) {
        fprintf(stderr, "randpass: random source failed: %s\n", strerror(errno));
        return -1;
    }
    return 0;
}

int main(int argc, char **argv) {
    char password[MAX_PASSWORD_LENGTH + 1];
    unsigned char random_bytes[256];
    const size_t alphabet_length = sizeof alphabet - 1U;
    const unsigned rejection_limit = 256U - (256U % (unsigned)alphabet_length);
    long requested = DEFAULT_LENGTH;
    size_t produced = 0;
    static const struct pydev_tool tool = {"randpass", "[LENGTH:8-4096|--quantum]",
        "Generate a password of LENGTH (default 24) characters drawn uniformly, by rejection "
        "sampling of operating-system random bytes (getrandom/getentropy, else /dev/urandom), from "
        "a 67-symbol alphabet without look-alike characters. --quantum instead prints 32 random "
        "bytes as 64 lowercase hexadecimal characters; it names a high-entropy mode and is not a "
        "quantum RNG."};
    pydev_cli_begin(&tool, argc, argv);

    if (argc == 2 && strcmp(argv[1], "--quantum") == 0) {
        if (fill_random(random_bytes,32U)) return 1;
        for (size_t i=0;i<32U;i++) printf("%02x",(unsigned)random_bytes[i]);
        putchar('\n');
        return ferror(stdout) ? 1 : 0;
    }
    if (argc > 2) pydev_usage(&tool);
    if (argc == 2 && parse_long(argv[1], 8, MAX_PASSWORD_LENGTH, &requested) != 0)
        pydev_usage_error(&tool, "LENGTH must be an integer from 8 to 4096");
    while (produced < (size_t)requested) {
        size_t index;
        if (fill_random(random_bytes, sizeof random_bytes) != 0) return 1;
        for (index = 0; index < sizeof random_bytes && produced < (size_t)requested; ++index) {
            if ((unsigned)random_bytes[index] < rejection_limit) {
                password[produced++] = alphabet[random_bytes[index] % alphabet_length];
            }
        }
    }
    password[produced] = '\0';
    if (puts(password) == EOF || fflush(stdout) != 0) {
        perror("randpass: stdout");
        return 1;
    }
    return 0;
}
