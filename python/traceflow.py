"""Launch COMMAND as a traced child and print a tree of its system calls (Linux).

Shows system calls, return values, process creation, exec events and exit statuses, using strace
on a child that traceflow starts itself: existing processes are never attached to. Output is
bounded to 100,000 events and every value is escaped before it is printed. The exit status is the
traced command's (128 + signal number when it was killed).
"""

from __future__ import annotations

import argparse
import errno
import re
import shutil
import signal
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Dict, List, Tuple

from pycommon import fail, read_bytes, terminal_text, tool_parser, run_tool

NAME = "traceflow"
MAX_EVENTS = 100_000
MAX_PROCESSES = 4096
TRACE_LIMIT = 64 * 1024 * 1024
_CALL = re.compile(r"([a-z0-9_]+)\(.*\)\s+= (\S+)(?: (E[A-Z0-9]+))?")
_EXITED = re.compile(r"\+\+\+ exited with (\d+) \+\+\+")
_KILLED = re.compile(r"\+\+\+ killed by (SIG[A-Z0-9]+)")
_CREATORS = ("clone", "clone3", "fork", "vfork")


def _value(text: str, error_name: str | None) -> str:
    if error_name and text == "-1":
        number = getattr(errno, error_name, None)
        return str(-number) if number else f"-1 {error_name}"
    try:
        return str(int(text, 0))
    except ValueError:
        return text


def _events(lines: List[str], counter: List[int]) -> List[Tuple[str, str]]:
    events: List[Tuple[str, str]] = []
    for line in lines:
        counter[0] += 1
        if counter[0] > MAX_EVENTS:
            raise RuntimeError("trace event limit exceeded")
        line = line[:4096]
        exited, killed, call = _EXITED.match(line), _KILLED.match(line), _CALL.match(line)
        if exited:
            events.append(("exit", f"exited={exited.group(1)}"))
        elif killed:
            number = getattr(signal, killed.group(1), None)
            events.append(("exit", f"signal={int(number) if number else killed.group(1)}"))
        elif call:
            name, value = call.group(1), _value(call.group(2), call.group(3))
            events.append(("call", name))
            if name == "execve" and value == "0":
                events.append(("exec", ""))
            events.append(("return", value))
            if name in _CREATORS and value.isdigit():
                events.append(("child", value))
    return events


def render(command: str, root: int, processes: Dict[int, List[Tuple[str, str]]]) -> List[str]:
    """Depth-first tree in the C edition's notation."""
    lines = [f"pid={root} {terminal_text(command)}"]
    shown = set()
    stack = [(root, 0, 0)]
    while stack:
        pid, depth, position = stack.pop()
        shown.add(pid)
        events = processes.get(pid, [])
        indent = "  " * min(depth, 64)
        while position < len(events):
            kind, value = events[position]
            position += 1
            if kind == "call":
                lines.append(f"{indent}|- pid={pid} {terminal_text(value)}")
            elif kind == "return":
                lines.append(f"{indent}|  -> {terminal_text(value)}")
            elif kind == "exec":
                lines.append(f"{indent}+- pid={pid} exec")
            elif kind == "exit":
                lines.append(f"{indent}`- pid={pid} {value}")
            elif kind == "child":
                child = int(value)
                lines.append(f"{indent}+- pid={pid} created child={child}")
                if child in processes and child not in shown:
                    stack.append((pid, depth, position))
                    stack.append((child, depth + 1, 0))
                    break
    return lines


def trace(command: List[str]) -> Tuple[int, str]:
    tracer = shutil.which("strace")
    if not sys.platform.startswith("linux") or not tracer:
        raise RuntimeError("traceflow requires Linux and strace")
    with tempfile.TemporaryDirectory(prefix="traceflow-") as directory:
        prefix = str(Path(directory) / "trace")
        result = subprocess.run([tracer, "-f", "-ff", "-q", "-o", prefix, "--", *command],
                                check=False, timeout=600)
        files = sorted(Path(directory).glob("trace.*"), key=lambda path: int(path.suffix[1:] or 0))
        if len(files) > MAX_PROCESSES:
            raise RuntimeError("process limit reached")
        counter = [0]
        processes: Dict[int, List[Tuple[str, str]]] = {}
        for path in files:
            text = read_bytes(path, TRACE_LIMIT).decode("utf-8", "replace")
            processes[int(path.suffix[1:])] = _events(text.splitlines(), counter)
        children = {int(value) for events in processes.values() for kind, value in events if kind == "child"}
        roots = [pid for pid in processes if pid not in children]
        root = roots[0] if roots else (min(processes) if processes else 0)
        status = result.returncode if result.returncode >= 0 else 128 - result.returncode
        return status, "\n".join(render(command[0], root, processes))


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "COMMAND [ARG...]", __doc__)
    parser.add_argument("command", nargs=argparse.REMAINDER, metavar="COMMAND [ARG...]",
                        help="program to launch and trace")
    args = parser.parse_args(argv)
    if not args.command:
        parser.error("COMMAND is required")
    try:
        code, output = trace(args.command)
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        return fail(NAME, error)
    print(output)
    return code


if __name__ == "__main__":
    run_tool(main)
