"""List a directory (or one path) with octal permissions, entry type and recursive apparent size.

Symbolic links are never followed. -a includes hidden entries, -S sorts largest first, -r
reverses the selected order. Recursion is bounded to 64 levels and 1,000,000 entries per listed
item; a directory listing is bounded to 100,000 entries. Names are escaped so control characters
cannot reach the terminal; '*' marks a size that may be incomplete.
"""

from __future__ import annotations

import os
import stat
import sys
from pathlib import Path
from typing import List, Tuple

from pycommon import error_text, fail, terminal_text, tool_parser, run_tool

NAME = "lsx"
MAX_SCAN_DEPTH = 64
MAX_SCAN_ENTRIES = 1_000_000
MAX_LIST_ENTRIES = 100_000
HEADER = ("PERM  TYPE           SIZE   NAME", "----  ------ ------------   ----")

Row = Tuple[str, int, str, int, bool]  # name, mode, type, apparent size, incomplete


class _Scan:
    def __init__(self) -> None:
        self.entries = 0
        self.incomplete = False


def human_size(size: int) -> str:
    value = float(size)
    units = ("B", "KB", "MB", "GB", "TB", "PB")
    unit = 0
    while value >= 1024 and unit + 1 < len(units):
        value /= 1024
        unit += 1
    return f"{size} B" if unit == 0 else f"{value:.2f} {units[unit]}"


def _apparent(path: str, info: os.stat_result, depth: int, state: _Scan) -> int:
    if not stat.S_ISDIR(info.st_mode):
        return info.st_size
    if depth >= MAX_SCAN_DEPTH or state.entries >= MAX_SCAN_ENTRIES:
        state.incomplete = True
        return 0
    total = 0
    try:
        with os.scandir(path) as children:
            for child in children:
                state.entries += 1
                if state.entries > MAX_SCAN_ENTRIES:
                    state.incomplete = True
                    break
                try:
                    child_info = os.lstat(child.path)
                except OSError:
                    state.incomplete = True
                    continue
                total += _apparent(child.path, child_info, depth + 1, state)
    except OSError:
        state.incomplete = True
    return total


def real_size(path: Path) -> int:
    """Apparent size of ``path``: its own size, or the sum of a directory's contents."""
    return _apparent(os.fspath(path), os.lstat(path), 0, _Scan())


def type_name(mode: int) -> str:
    for test, label in ((stat.S_ISDIR, "DIR"), (stat.S_ISREG, "FILE"), (stat.S_ISLNK, "LINK"),
                        (stat.S_ISCHR, "CHAR"), (stat.S_ISBLK, "BLOCK"), (stat.S_ISFIFO, "FIFO"),
                        (stat.S_ISSOCK, "SOCKET")):
        if test(mode):
            return label
    return "OTHER"


def _row(name: str, path: str, info: os.stat_result) -> Row:
    state = _Scan()
    size = _apparent(path, info, 0, state)
    return name, info.st_mode, type_name(info.st_mode), size, state.incomplete


def _sort(rows: List[Row], size_sort: bool, reverse: bool) -> None:
    if size_sort:
        rows.sort(key=lambda row: (-row[3], os.fsencode(row[0])), reverse=reverse)
    else:
        rows.sort(key=lambda row: os.fsencode(row[0]), reverse=reverse)


def _directory_rows(path: str, hidden: bool) -> Tuple[List[Row], int]:
    rows: List[Row] = []
    status = 0
    try:
        with os.scandir(path) as entries:
            for entry in entries:
                if not hidden and entry.name.startswith("."):
                    continue
                if len(rows) == MAX_LIST_ENTRIES:
                    fail(NAME, f"directory exceeds {MAX_LIST_ENTRIES}-entry listing limit")
                    status = 1
                    break
                try:
                    info = os.lstat(entry.path)
                except OSError as error:
                    fail(NAME, f"{entry.path}: {error_text(error)}")
                    status = 1
                    continue
                rows.append(_row(entry.name, entry.path, info))
    except OSError as error:
        fail(NAME, f"{path}: {error_text(error)}")
        status = 1
    return rows, status


def list_entries(path: Path, hidden: bool = False, reverse: bool = False, size_sort: bool = False) -> List[Row]:
    """Rows for a directory's entries (or the path itself), sorted like the listing."""
    text = os.fspath(path)
    info = os.lstat(text)
    if stat.S_ISDIR(info.st_mode):
        rows, _ = _directory_rows(text, hidden)
    else:
        rows = [_row(os.path.basename(text.rstrip("/")) or text, text, info)]
    _sort(rows, size_sort, reverse)
    return rows


def format_row(row: Row) -> str:
    name, mode, kind, size, incomplete = row
    permissions = stat.S_IMODE(mode)
    perm = f"{permissions:04o}" if permissions > 0o777 else f"{permissions:03o} "
    return f"{perm}  {kind:<6} {human_size(size):>12}{'*' if incomplete else ' '}  {terminal_text(name)}"


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "[-aSr] [PATH]", __doc__)
    parser.add_argument("-a", action="store_true", help="include hidden entries")
    parser.add_argument("-S", action="store_true", help="sort largest first")
    parser.add_argument("-r", action="store_true", help="reverse the selected order")
    parser.add_argument("path", nargs="?", default=".", help="directory or path to list (default .)")
    args = parser.parse_args(argv)
    try:
        info = os.lstat(args.path)
    except OSError as error:
        return fail(NAME, f"{args.path}: {error_text(error)}")
    if stat.S_ISDIR(info.st_mode):
        rows, status = _directory_rows(args.path, args.a)
    else:
        name = args.path.rsplit("/", 1)[-1] or args.path
        rows = [_row(name, args.path, info)]
        status = int(rows[0][4])
    _sort(rows, args.S, args.r)
    print("\n".join(HEADER + tuple(format_row(row) for row in rows)))
    if status and stat.S_ISDIR(info.st_mode):
        print("* Some sizes may be incomplete due to limits or read errors.", file=sys.stderr)
    return status


if __name__ == "__main__":
    run_tool(main)
