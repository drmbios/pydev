"""Print the CRC-32 (IEEE, reflected polynomial 0xedb88320) of each bounded regular file.

CRC-32 detects accidental corruption only; it is not a cryptographic digest. File names are
escaped so control characters cannot reach the terminal.
"""

from __future__ import annotations

import sys
import zlib

from pycommon import error_text, fail, read_bytes, terminal_text, tool_parser, run_tool

NAME = "checksum"


def crc32_file(path: str) -> int:
    return zlib.crc32(read_bytes(path)) & 0xFFFFFFFF


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "FILE...", __doc__)
    parser.add_argument("files", nargs="+", metavar="FILE", help="bounded regular file")
    args = parser.parse_args(argv)
    status = 0
    for path in args.files:
        try:
            print(f"{crc32_file(path):08x}  {terminal_text(path)}")
        except (OSError, ValueError) as error:
            status = fail(NAME, f"{path}: {error_text(error)}")
    return status


if __name__ == "__main__":
    run_tool(main)
