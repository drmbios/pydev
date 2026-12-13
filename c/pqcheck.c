#include "pqcommon.h"
#include "cli.h"
#include <stdio.h>
int main(int argc, char **argv) {
    unsigned char data[PQ_OUTPUT]; size_t n;
    char *version[] = {"openssl","version",NULL};
    char *kem[] = {"openssl","list","-kem-algorithms","-provider","default",NULL};
    char *sig[] = {"openssl","list","-signature-algorithms","-provider","default",NULL};
    char **commands[] = {version,kem,sig};
    static const struct pydev_tool tool = {"pqcheck", "",
        "Show the local OpenSSL backend version and the KEM and signature algorithms of its default "
        "provider (look for ML-KEM / ML-DSA). This is an inventory, not a security certification. "
        "The executable is /usr/bin/openssl unless PYDEV_OPENSSL selects one of the documented "
        "allowlisted installations; each call is limited to 64 KiB of output and 10 seconds. "
        "Backend failures exit with status 2."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc != 1) pydev_usage(&tool);
    puts("# Local backend inventory, not a security certification. Look for ML-KEM / ML-DSA.");
    for (unsigned i=0;i<3;i++) {
        if (pq_run(commands[i],-1,data,&n)) return 2;
        for (size_t j=0;j<n;j++) {
            unsigned char c = data[j];
            putchar((c >= 32 && c < 127) || c=='\n' || c=='\t' ? c : '?');
        }
    }
    return ferror(stdout) ? 1 : 0;
}
