"""Show an unsigned 64-bit integer in decimal, hexadecimal, octal and binary.

NUMBER is read like C strtoumax with base 0: a 0x/0X prefix means hexadecimal, a leading 0 means
octal, otherwise decimal. Negative and overflowing values are rejected.
"""

from __future__ import annotations

import re
import sys

from pycommon import fail, tool_parser, run_tool

NAME = "numconv"
_FORMS = ((re.compile(r"[+]?0[xX]([0-9A-Fa-f]+)"), 16), (re.compile(r"[+]?(0[0-7]*)"), 8),
          (re.compile(r"[+]?([1-9][0-9]*)"), 10))


def convert(text: str) -> dict[str, str]:
    if text.startswith("-"):
        raise ValueError("negative values are not supported")
    stripped = text.lstrip(" \t\n\x0b\x0c\r")
    for pattern, base in _FORMS:
        match = pattern.fullmatch(stripped)
        if match:
            value = int(match.group(1), base)
            break
    else:
        raise ValueError(f"invalid or overflowing integer: {text}")
    if value > (1 << 64) - 1:
        raise OverflowError(f"invalid or overflowing integer: {text}")
    return {"decimal": str(value), "hex": f"0x{value:x}", "octal": f"0{value:o}", "binary": f"{value:b}"}


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "NUMBER", __doc__)
    parser.add_argument("number", metavar="NUMBER", help="unsigned integer (decimal, 0x hex or 0 octal)")
    args = parser.parse_args(argv)
    try:
        values = convert(args.number)
    except (ValueError, OverflowError) as error:
        return fail(NAME, error, 2)
    for name, value in values.items():
        print(f"{name + ':':<8} {value}")
    return 0


if __name__ == "__main__":
    run_tool(main)
