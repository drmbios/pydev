#include "quantum.h"
#include "cli.h"
#include <stdio.h>
int main(int argc, char **argv) {
    QCircuit circuit;
    static const struct pydev_tool tool = {"qasmcheck", "FILE",
        "Validate a restricted OpenQASM 2 circuit (regular file of at most 256 KiB, 1-20 qubits, at "
        "most 2,048 h/x/z/s/t/cx/cz gates, optional terminal `measure q -> c;`) and report its "
        "qubits, gate count, depth and whether qsim can simulate it. Invalid or over-budget input "
        "exits with status 2. See docs/QUANTUM.md."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc != 2) pydev_usage(&tool);
    if (q_load(argv[1],&circuit)) return 2;
    printf("qubits=%u gates=%u depth=%u simulator_supported=%s\n",circuit.qubits,
        circuit.count,circuit.depth,circuit.qubits <= Q_SIM_QUBITS ? "yes" : "no");
    return ferror(stdout) ? 1 : 0;
}
