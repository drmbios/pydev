"""Validate a JSON document from a bounded regular file and print it unchanged.

Nesting is limited to 128 levels; invalid JSON or invalid UTF-8 is rejected with exit status 1.
DEL and C1 control characters inside strings are shown as JSON escapes. --lines (a Python-edition
extension) instead validates and prints each non-blank line of a JSON Lines file.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

import jsonfmt
from pycommon import error_text, fail, read_bytes, tool_parser, run_tool

NAME = "rdr2dot0"


def _documents(data: bytes) -> list[bytes]:
    return [line for line in data.splitlines() if line.strip(b" \t\r\n")]


def read_json(path: Path, lines: bool = False) -> Any:
    """Load a JSON document, or a list of JSON Lines records when ``lines`` is set."""
    data = read_bytes(path)
    if not lines:
        jsonfmt.validate(data)
        return json.loads(data.decode("utf-8"))
    records = []
    for line in _documents(data):
        jsonfmt.validate(line)
        records.append(json.loads(line.decode("utf-8")))
    return records


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "[--lines] FILE", __doc__)
    parser.add_argument("--lines", action="store_true", help="read JSON Lines (one document per line)")
    parser.add_argument("file", help="bounded regular file holding one JSON document")
    args = parser.parse_args(argv)
    try:
        data = read_bytes(args.file)
    except (OSError, ValueError) as error:
        return fail(NAME, f"{args.file}: {error_text(error)}")
    try:
        documents = _documents(data) if args.lines else [data]
        output = b"".join(jsonfmt.render(document, pretty=False) for document in documents)
    except jsonfmt.JSONFormatError as error:
        return fail(NAME, error)
    sys.stdout.buffer.write(output)
    return 0


if __name__ == "__main__":
    run_tool(main)
