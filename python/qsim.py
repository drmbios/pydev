"""Print the ideal computational-basis probabilities of a restricted OpenQASM 2 circuit.

The circuit is accepted as by qasmcheck, with at most 10 qubits; one row is printed per basis
state with bit order q[n-1]..q[0]. This is a small CPU statevector simulator: no hardware, noise
or shots are modelled. Invalid or over-budget input exits with status 2. See docs/QUANTUM.md.
"""
import math
import sys

from pycommon import fail, tool_parser, run_tool
from quantum import load, SIM_QUBITS

NAME = "qsim"

def simulate(n, gates):
    if not 1 <= n <= SIM_QUBITS or len(gates) > 2048:
        raise ValueError("simulation limit: 10 qubits, 2048 gates")
    state = [0j] * (1 << n)
    state[0] = 1+0j
    r = 1 / math.sqrt(2)
    for name, qa, qb in gates:
        a, b = 1 << qa, 1 << qb
        for i in range(len(state)):
            if name in ('cx', 'cz'):
                if i & a:
                    if name == 'cz':
                        if i & b:
                            state[i] = -state[i]
                    elif not i & b:
                        state[i], state[i|b] = state[i|b], state[i]
            elif name in ('h', 'x'):
                if not i & a:
                    u, v = state[i], state[i|a]
                    state[i], state[i|a] = ((u+v)*r, (u-v)*r) if name == 'h' else (v,u)
            elif i & a:
                state[i] *= {'z': -1, 's': 1j, 't': complex(r,r)}[name]
    return [v.real*v.real + v.imag*v.imag for v in state]

def main(argv=None):
    parser = tool_parser(NAME, "FILE", __doc__)
    parser.add_argument("file", help="restricted OpenQASM 2 circuit")
    args = parser.parse_args(argv)
    try:
        n, gates, _ = load(args.file)
        probabilities = simulate(n, gates)
    except (OSError, ValueError, UnicodeError) as exc:
        return fail(NAME, exc, 2)
    print('# ideal probabilities; bit order q[n-1]..q[0]; no hardware/noise/shots')
    for i, p in enumerate(probabilities):
        print(f'{i:0{n}b} {p:.12f}')
    return 0


if __name__ == '__main__':
    run_tool(main)
