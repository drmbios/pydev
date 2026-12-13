"""Show a bounded regular file as offset, sixteen hexadecimal bytes and printable ASCII per line.

Non-printable bytes appear as '.'. At most MAX_BYTES bytes are shown; inputs over 16 MiB are
rejected.
"""

from __future__ import annotations

import sys

from pycommon import MAX_INPUT, error_text, fail, read_bytes, tool_parser, run_tool

NAME = "hexview"


def format_hex(data: bytes) -> str:
    rows = []
    for offset in range(0, len(data), 16):
        chunk = data[offset : offset + 16]
        cells = [f"{byte:02x} " for byte in chunk] + ["   "] * (16 - len(chunk))
        hexadecimal = "".join(cells[:8]) + " " + "".join(cells[8:])
        printable = "".join(chr(byte) if 32 <= byte < 127 else "." for byte in chunk)
        rows.append(f"{offset:08x}  {hexadecimal} |{printable}|")
    return "\n".join(rows)


def _bounded(text: str, minimum: int, maximum: int) -> int:
    if not text.isascii() or not text.isdigit() or len(text) > 20 or not minimum <= int(text) <= maximum:
        raise ValueError
    return int(text)


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, f"FILE [MAX_BYTES:1-{MAX_INPUT}]", __doc__)
    parser.add_argument("file", help="bounded regular file")
    parser.add_argument("max_bytes", nargs="?", metavar="MAX_BYTES", help="number of bytes to show")
    args = parser.parse_args(argv)
    try:
        limit = MAX_INPUT if args.max_bytes is None else _bounded(args.max_bytes, 1, MAX_INPUT)
    except ValueError:
        parser.error(f"MAX_BYTES must be an integer from 1 to {MAX_INPUT}")
    try:
        data = read_bytes(args.file, MAX_INPUT)
    except (OSError, ValueError) as error:
        return fail(NAME, f"{args.file}: {error_text(error)}")
    if data:
        print(format_hex(data[:limit]))
    if len(data) > limit:
        fail(NAME, f"output limited to {limit} of {len(data)} bytes")
    return 0


if __name__ == "__main__":
    run_tool(main)
