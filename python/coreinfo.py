"""Show the host's kernel, architecture, logical CPU count, page size, processor model and memory.

--json prints the get_system_info response (schema 1.0) instead. This inspects the classical host
only. Values read from the system are escaped so control characters cannot reach the terminal.
"""

from __future__ import annotations

import json
import os
import platform
import sys
from typing import Optional

from pycommon import fail, terminal_text, tool_parser, run_tool

NAME = "coreinfo"
PROC_LIMIT = 1024 * 1024


def information() -> dict[str, str]:
    """Library helper used by pydev_ai.collectors.get_system_info."""
    page = os.sysconf("SC_PAGE_SIZE") if hasattr(os, "sysconf") else 0
    memory = "unknown"
    try:
        memory = str(os.sysconf("SC_PHYS_PAGES") * page)
    except (ValueError, OSError):
        pass
    return {"system": platform.system(), "kernel": platform.release(), "architecture": platform.machine(),
            "cpu": platform.processor() or "unknown", "logical CPUs": str(os.cpu_count() or 0),
            "page bytes": str(page), "physical memory bytes": memory}


def _read_proc(path: str) -> Optional[bytes]:
    try:
        with open(path, "rb") as stream:
            return stream.read(PROC_LIMIT)
    except OSError:
        return None


def processor_model(cpuinfo: bytes) -> Optional[bytes]:
    """Text after the colon (leading space kept) of the first model name/Hardware line."""
    for line in cpuinfo.split(b"\n"):
        if (line.startswith(b"model name") or line.startswith(b"Hardware")) and b":" in line:
            return line.split(b":", 1)[1].rstrip(b"\r")
    return None


def memory_total(meminfo: bytes) -> Optional[int]:
    first = meminfo.split(b"\n", 1)[0].split()
    if len(first) >= 2 and first[0] == b"MemTotal:" and first[1].isdigit():
        return int(first[1]) * 1024
    return None


def _bytes_line(label: str, value: int) -> str:
    return f"{label:<16} {value} bytes ({value / (1024 ** 3):.2f} GiB)"


def report() -> list[str]:
    uname = os.uname()
    lines = [f"{'system':<16} {terminal_text(uname.sysname)} {terminal_text(uname.release)}",
             f"{'architecture':<16} {terminal_text(uname.machine)}"]
    processors = os.cpu_count() or 0
    if processors > 0:
        lines.append(f"{'logical-cpus':<16} {processors}")
    page = os.sysconf("SC_PAGE_SIZE") if hasattr(os, "sysconf") else 0
    if page > 0:
        lines.append(f"{'page-size':<16} {page} bytes")
    if sys.platform.startswith("linux"):
        model = processor_model(_read_proc("/proc/cpuinfo") or b"")
        if model is not None:
            lines.append(f"{'processor':<16}{terminal_text(model)}")
        total = memory_total(_read_proc("/proc/meminfo") or b"")
        if total is not None:
            lines.append(_bytes_line("physical-memory", total))
    return lines


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "[--json]", __doc__)
    parser.add_argument("--json", action="store_true", help="print the get_system_info JSON response")
    args = parser.parse_args(argv)
    if args.json:
        from pydev_ai.collectors import get_system_info
        print(json.dumps(get_system_info(), sort_keys=True))
        return 0
    try:
        print("\n".join(report()))
    except OSError as error:
        return fail(NAME, f"uname: {error}")
    return 0


if __name__ == "__main__":
    run_tool(main)
