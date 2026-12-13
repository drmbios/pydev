"""List processes from Linux /proc, or show one PID in detail; environment values are never read.

The list shows PID, parent, owner, state, resident memory, threads and name; one PID adds its
executable and open descriptor count. At most 131072 processes are listed. Values read from /proc
are escaped so control characters cannot reach the terminal. --json (a Python-edition extension)
prints the pydev_ai list_processes or inspect_process response instead.
"""

from __future__ import annotations

import json
import os
import pwd
import re
import sys
from typing import Dict, List, Optional

from pycommon import fail, terminal_text, tool_parser, run_tool

NAME = "procexp"
MAX_PROCESSES = 131_072
HEADER = "PID     PPID    USER         S     RSS       THR NAME"
STATUS_LIMIT = 64 * 1024
_FIELDS = {
    b"Name": re.compile(rb"Name:\s*(\S{1,255})"),
    b"State": re.compile(rb"State:\s*(\S)"),
    b"PPid": re.compile(rb"PPid:\s*([+-]?\d+)"),
    b"VmRSS": re.compile(rb"VmRSS:\s*(\d+) kB"),
    b"Threads": re.compile(rb"Threads:\s*(\d+)"),
    b"Uid": re.compile(rb"Uid:\s*(\d+)"),
}


def read_status(pid: int) -> Optional[Dict[bytes, bytes]]:
    """Fields of /proc/PID/status, or None when Name, State, PPid or Uid is missing."""
    try:
        with open(f"/proc/{pid}/status", "rb") as stream:
            text = stream.read(STATUS_LIMIT)
    except OSError:
        return None
    fields: Dict[bytes, bytes] = {}
    for line in text.split(b"\n"):
        for key, pattern in _FIELDS.items():
            match = pattern.match(line)
            if match:
                fields[key] = match.group(1)
                break
    if not all(key in fields for key in (b"Name", b"State", b"PPid", b"Uid")):
        return None
    return fields


def _owner(uid: int) -> str:
    try:
        return pwd.getpwuid(uid).pw_name
    except (KeyError, OverflowError):
        return str(uid)


def describe(pid: int, detailed: bool = False) -> Optional[List[str]]:
    fields = read_status(pid)
    if fields is None:
        return None
    lines = ["{:<7} {:<7} {:<12} {} {:>10} KB {:>5} {}".format(
        pid, int(fields[b"PPid"]), terminal_text(_owner(int(fields[b"Uid"]))),
        terminal_text(fields[b"State"]), int(fields.get(b"VmRSS", b"0")),
        int(fields.get(b"Threads", b"0")), terminal_text(fields[b"Name"]))]
    if detailed:
        try:
            lines.append(f"  executable: {terminal_text(os.readlink(f'/proc/{pid}/exe'))}")
        except OSError:
            pass
        try:
            descriptors = len(os.listdir(f"/proc/{pid}/fd"))
        except OSError:
            descriptors = 0
        lines.append(f"  open descriptors: {descriptors}")
        lines.append("  note: environment values are intentionally hidden")
    return lines


def _pid(text: str) -> Optional[int]:
    if not text.isascii() or not text.isdigit() or len(text) > 10:
        return None
    value = int(text)
    return value if 1 <= value <= 2_147_483_647 else None


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "[PID]", __doc__)
    parser.add_argument("pid", nargs="?", metavar="PID", help="process to show in detail")
    parser.add_argument("--json", action="store_true", help="print the pydev_ai JSON response")
    parser.add_argument("--interval", type=float, default=1.0, help="--json sampling interval in seconds")
    parser.add_argument("--limit", type=int, default=256, help="--json maximum number of processes")
    args = parser.parse_args(argv)
    pid = None
    if args.pid is not None:
        pid = _pid(args.pid)
        if pid is None:
            return fail(NAME, "invalid PID", 2)
    if args.json:
        from pydev_ai.collectors import inspect_process, list_processes
        response = inspect_process(pid, args.interval) if pid else list_processes(args.interval, args.limit)
        print(json.dumps(response, sort_keys=True))
        return 0 if response["status"] != "failure" else 2
    if not sys.platform.startswith("linux"):
        return fail(NAME, "supported on Linux only")
    if pid is not None:
        print(HEADER)
        lines = describe(pid, detailed=True)
        if lines is None:
            return fail(NAME, f"PID {pid} is unavailable")
        print("\n".join(lines))
        return 0
    try:
        names = os.listdir("/proc")
    except OSError as error:
        return fail(NAME, f"/proc: {error}")
    print(HEADER)
    seen = 0
    for name in names:
        if seen >= MAX_PROCESSES:
            break
        if name.isascii() and name.isdigit():
            seen += 1
            lines = describe(int(name))
            if lines:
                print(lines[0])
    return 0


if __name__ == "__main__":
    run_tool(main)
