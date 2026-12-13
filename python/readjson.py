"""Validate a JSON document from a bounded regular file and pretty-print it with two-space indentation.

Nesting is limited to 128 levels and formatted output to 64 MiB; invalid JSON or invalid UTF-8 is
rejected with exit status 1. DEL and C1 control characters inside strings are shown as JSON escapes.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

import jsonfmt
from pycommon import error_text, fail, read_bytes, tool_parser, run_tool

NAME = "readjson"


def read_json(path: Path) -> Any:
    """Load a bounded, strictly validated JSON document (library helper)."""
    data = read_bytes(path)
    jsonfmt.validate(data)
    return json.loads(data.decode("utf-8"))


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "FILE", __doc__)
    parser.add_argument("file", help="bounded regular file holding one JSON document")
    args = parser.parse_args(argv)
    try:
        data = read_bytes(args.file)
    except (OSError, ValueError) as error:
        return fail(NAME, f"{args.file}: {error_text(error)}")
    try:
        output = jsonfmt.render(data, pretty=True)
    except jsonfmt.JSONFormatError as error:
        return fail(NAME, error)
    sys.stdout.buffer.write(output)
    return 0


if __name__ == "__main__":
    run_tool(main)
