#include "common.h"
#include "cli.h"

#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static uint32_t crc32(const unsigned char *data, size_t length) {
    uint32_t crc = UINT32_C(0xffffffff);
    size_t i;

    for (i = 0; i < length; ++i) {
        unsigned bit;
        crc ^= data[i];
        for (bit = 0; bit < 8; ++bit) {
            uint32_t mask = (uint32_t)-(int32_t)(crc & UINT32_C(1));
            crc = (crc >> 1) ^ (UINT32_C(0xedb88320) & mask);
        }
    }
    return crc ^ UINT32_C(0xffffffff);
}

int main(int argc, char **argv) {
    int index;
    int status = 0;

    static const struct pydev_tool tool = {"checksum", "FILE...",
        "Print the CRC-32 (IEEE, reflected polynomial 0xedb88320) of each bounded regular file. "
        "CRC-32 detects accidental corruption only; it is not a cryptographic digest."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc < 2) pydev_usage(&tool);
    for (index = 1; index < argc; ++index) {
        char *data = NULL;
        size_t length = 0;
        if (read_file_bounded(argv[index], &data, &length) != 0) {
            status = 1;
            continue;
        }
        printf("%08" PRIx32 "  ", crc32((const unsigned char *)data, length));
        pydev_fputs_escaped(stdout, argv[index]);
        putchar('\n');
        free(data);
    }
    if (fflush(stdout) != 0 || ferror(stdout)) return 1;
    return status;
}
