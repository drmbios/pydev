"""Count case-insensitive ASCII letter frequencies in a bounded regular file."""

from __future__ import annotations

import string
import sys
from collections import Counter
from typing import Dict

from pycommon import error_text, fail, read_bytes, tool_parser, run_tool

NAME = "cntr"


def count_letters(text: str) -> Dict[str, int]:
    """Case-sensitive counts for every ASCII letter (library helper)."""
    counts = Counter(text)
    return {letter: counts[letter] for letter in string.ascii_letters}


def count_folded(data: bytes) -> Dict[str, int]:
    """Case-insensitive ASCII letter counts, as printed by every edition."""
    counts = Counter(data.lower())
    return {letter: counts[ord(letter)] for letter in string.ascii_lowercase}


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "FILE", __doc__)
    parser.add_argument("file", help="bounded regular file to inspect")
    args = parser.parse_args(argv)
    try:
        data = read_bytes(args.file)
    except (OSError, ValueError) as error:
        return fail(NAME, f"{args.file}: {error_text(error)}")
    for letter, count in count_folded(data).items():
        print(letter, count)
    return 0


if __name__ == "__main__":
    run_tool(main)
