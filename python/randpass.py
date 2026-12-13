"""Generate a password of LENGTH (default 24) characters from a 67-symbol alphabet.

Characters are drawn uniformly with the operating system's CSPRNG from an alphabet without
look-alike characters. --quantum instead prints 32 random bytes as 64 lowercase hexadecimal
characters; it names a high-entropy mode and is not a quantum RNG.
"""

from __future__ import annotations

import secrets
import sys

from pycommon import tool_parser, run_tool

NAME = "randpass"
ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%_-+=?"


def generate(length: int = 24) -> str:
    if not 8 <= length <= 4096:
        raise ValueError("length must be between 8 and 4096")
    return "".join(secrets.choice(ALPHABET) for _ in range(length))


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "[LENGTH:8-4096|--quantum]", __doc__)
    parser.add_argument("--quantum", action="store_true", help="print 64 random hexadecimal characters")
    parser.add_argument("length", nargs="?", metavar="LENGTH", help="password length (default 24)")
    args = parser.parse_args(argv)
    if args.quantum:
        if args.length is not None:
            parser.error("--quantum takes no LENGTH")
        print(secrets.token_hex(32))
        return 0
    text = args.length
    if text is not None and (not text.isascii() or not text.isdigit() or len(text) > 20
                             or not 8 <= int(text) <= 4096):
        parser.error("LENGTH must be an integer from 8 to 4096, or --quantum")
    print(generate(24 if text is None else int(text)))
    return 0


if __name__ == "__main__":
    run_tool(main)
