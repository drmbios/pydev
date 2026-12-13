"""Validate a restricted OpenQASM 2 circuit and report its qubits, gate count and depth.

FILE must be a regular file of at most 256 KiB with 1-20 qubits, at most 2,048 h/x/z/s/t/cx/cz
gates and an optional terminal `measure q -> c;`. The report says whether qsim can simulate it.
Invalid or over-budget input exits with status 2. See docs/QUANTUM.md.
"""

import sys

from pycommon import fail, tool_parser, run_tool
from quantum import SIM_QUBITS, load

NAME = "qasmcheck"


def main(argv=None):
    parser = tool_parser(NAME, "FILE", __doc__)
    parser.add_argument("file", help="restricted OpenQASM 2 circuit")
    args = parser.parse_args(argv)
    try:
        n, gates, depth = load(args.file)
    except (OSError, ValueError, UnicodeError) as exc:
        return fail(NAME, exc, 2)
    print(f"qubits={n} gates={len(gates)} depth={depth} simulator_supported={'yes' if n <= SIM_QUBITS else 'no'}")
    return 0


if __name__ == '__main__':
    run_tool(main)
