"""Print every run of at least MIN_LENGTH (default 4) printable ASCII bytes (0x20-0x7e).

Runs are taken from a bounded regular file and printed one per line. Inputs over 16 MiB are
rejected.
"""

from __future__ import annotations

import re
import sys

from pycommon import error_text, fail, read_bytes, tool_parser, run_tool

NAME = "stringsx"


def strings(data: bytes, minimum: int = 4) -> list[str]:
    pattern = re.compile(rb"[\x20-\x7e]{%d,}" % minimum)
    return [match.group().decode("ascii") for match in pattern.finditer(data)]


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "FILE [MIN_LENGTH:1-4096]", __doc__)
    parser.add_argument("file", help="bounded regular file")
    parser.add_argument("minimum", nargs="?", metavar="MIN_LENGTH", help="shortest run to print")
    args = parser.parse_args(argv)
    text = args.minimum
    if text is not None and (not text.isascii() or not text.isdigit() or len(text) > 20
                             or not 1 <= int(text) <= 4096):
        parser.error("MIN_LENGTH must be an integer from 1 to 4096")
    try:
        data = read_bytes(args.file)
    except (OSError, ValueError) as error:
        return fail(NAME, f"{args.file}: {error_text(error)}")
    for value in strings(data, 4 if text is None else int(text)):
        print(value)
    return 0


if __name__ == "__main__":
    run_tool(main)
