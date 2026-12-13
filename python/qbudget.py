"""Estimate the payload memory of a complex128 statevector for 1-50 qubits.

The estimate uses 16 bytes per amplitude and allocates nothing. Runtime overhead is excluded;
this is not a QPU resource estimate.
"""
import sys

from pycommon import tool_parser, run_tool
from quantum import number

NAME = "qbudget"


def main(argv=None):
    parser = tool_parser(NAME, "QUBITS:1-50", __doc__)
    parser.add_argument("qubits", metavar="QUBITS", help="number of qubits (1-50)")
    args = parser.parse_args(argv)
    try:
        n = number(args.qubits, 50)
        if not n:
            raise ValueError
    except ValueError:
        parser.error("QUBITS must be an integer from 1 to 50")
    size = 16 << n
    print(f'qubits={n} amplitudes={1 << n} statevector_bytes={size} GiB={size / 1073741824:.9f}')
    print('Complex128 statevector only; excludes runtime overhead. Not a QPU resource estimate.')
    return 0


if __name__ == '__main__':
    run_tool(main)
