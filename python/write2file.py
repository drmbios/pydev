"""Create or truncate FILE and write TEXT (at most 1 MiB) to it, without a trailing newline.

A symbolic link in the final path component is refused. New files are created with mode 0600
(owner read/write only) in the Python edition.
"""

from __future__ import annotations

import os
import sys
from pathlib import Path

from pycommon import error_text, fail, terminal_text, tool_parser, run_tool

NAME = "write2file"
MAX_TEXT_SIZE = 1024 * 1024


def write_text(path: Path, text: str) -> int:
    """Write ``text`` as UTF-8 without following a final symlink; returns the byte count."""
    data = text.encode("utf-8", "surrogateescape")
    if len(data) > MAX_TEXT_SIZE:
        raise ValueError("text exceeds 1 MiB limit")
    flags = os.O_WRONLY | os.O_CREAT | os.O_TRUNC | getattr(os, "O_CLOEXEC", 0) | getattr(os, "O_NOFOLLOW", 0)
    descriptor = os.open(path, flags, 0o600)
    try:
        view = memoryview(data)
        while view:
            amount = os.write(descriptor, view)
            if amount <= 0:
                raise OSError("short write")
            view = view[amount:]
    finally:
        os.close(descriptor)
    return len(data)


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "FILE TEXT", __doc__)
    parser.add_argument("file", help="file to create or truncate")
    parser.add_argument("text", help="text to write")
    args = parser.parse_args(argv)
    if len(args.text.encode("utf-8", "surrogateescape")) > MAX_TEXT_SIZE:
        return fail(NAME, "text exceeds 1 MiB limit", 2)
    try:
        written = write_text(Path(args.file), args.text)
    except OSError as error:
        return fail(NAME, f"{args.file}: {error_text(error)}")
    print(f"saved {written} bytes to {terminal_text(args.file)}")
    return 0


if __name__ == "__main__":
    run_tool(main)
