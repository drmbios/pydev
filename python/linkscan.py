"""Print every path under SEARCH_ROOT that is a hard link to the same inode as FILE.

SEARCH_ROOT defaults to the current directory. Symbolic links are never followed; recursion is
bounded to 128 levels and 1,000,000 inspected entries. Non-printable bytes in paths are shown as
'?' (as in the C and Rust editions). Exits 0 when at least one match was found and 1 otherwise.
"""

from __future__ import annotations

import errno
import os
import stat
import sys
from pathlib import Path
from typing import Callable, List, Optional

from pycommon import error_text, fail, question_marks, tool_parser, run_tool

NAME = "linkscan"
MAX_DEPTH = 128
MAX_ENTRIES = 1_000_000
_TOLERATED = (errno.EACCES, errno.ENOENT)


class LimitExceeded(RuntimeError):
    pass


def _scan(root: str, wanted: os.stat_result, found: Callable[[str], None]) -> int:
    """Depth-first walk in directory order; returns the number of inspected entries."""
    visited = 0
    stack: List[tuple] = [(root, 0)]
    while stack:
        path, depth = stack.pop()
        if visited >= MAX_ENTRIES:
            raise LimitExceeded("entry limit reached")
        visited += 1
        try:
            info = os.lstat(path)
        except OSError as error:
            if error.errno in _TOLERATED:
                continue
            raise
        if (info.st_dev, info.st_ino) == (wanted.st_dev, wanted.st_ino):
            found(path)
        if not stat.S_ISDIR(info.st_mode) or depth >= MAX_DEPTH:
            continue
        try:
            with os.scandir(path) as entries:
                children = [os.path.join(path, entry.name) for entry in entries]
        except OSError as error:
            if error.errno in _TOLERATED:
                continue
            raise
        stack.extend((child, depth + 1) for child in reversed(children))
    return visited


def find_links(target: Path, root: Path) -> List[Path]:
    """Library helper: every path under ``root`` sharing ``target``'s inode."""
    matches: List[Path] = []
    _scan(os.fspath(root), os.lstat(target), lambda path: matches.append(Path(path)))
    return matches


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "FILE [SEARCH_ROOT]", __doc__)
    parser.add_argument("file", help="file whose hard links are wanted")
    parser.add_argument("root", nargs="?", default=".", metavar="SEARCH_ROOT", help="directory to search")
    args = parser.parse_args(argv)
    try:
        wanted = os.lstat(args.file)
    except OSError as error:
        return fail(NAME, f"{args.file}: {error_text(error)}")
    matches = 0

    def report(path: str) -> None:
        nonlocal matches
        matches += 1
        print(question_marks(path))

    try:
        visited = _scan(args.root, wanted, report)
    except LimitExceeded as error:
        return fail(NAME, error)
    except OSError as error:
        return fail(NAME, f"scan failed: {error_text(error)}")
    sys.stdout.flush()
    print(f"{NAME}: {matches} match(es), {visited} entries inspected", file=sys.stderr)
    return 0 if matches else 1


if __name__ == "__main__":
    run_tool(main)
