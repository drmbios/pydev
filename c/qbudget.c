#include "quantum.h"
#include "cli.h"
#include <inttypes.h>
#include <stdio.h>
int main(int argc, char **argv) {
    unsigned n;
    uint64_t bytes;
    static const struct pydev_tool tool = {"qbudget", "QUBITS:1-50",
        "Estimate the payload memory of a complex128 statevector for 1-50 qubits (16 bytes per "
        "amplitude) without allocating it. Runtime overhead is excluded; this is not a QPU resource "
        "estimate."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc != 2) pydev_usage(&tool);
    if (q_number(argv[1],50U,&n) || !n) pydev_usage_error(&tool, "QUBITS must be an integer from 1 to 50");
    bytes = UINT64_C(16) << n;
    printf("qubits=%u amplitudes=%" PRIu64 " statevector_bytes=%" PRIu64 " GiB=%.9f\n",
        n,UINT64_C(1)<<n,bytes,(double)bytes/1073741824.0);
    puts("Complex128 statevector only; excludes runtime overhead. Not a QPU resource estimate.");
    return ferror(stdout) ? 1 : 0;
}
