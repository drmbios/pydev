"""Print the resolution reported by clock_getres(2) for the system clocks.

Covers the realtime, monotonic, process-CPU and thread-CPU clocks. This is the operating system's
clock granularity, not scheduling latency.
"""

from __future__ import annotations

import sys
import time
from typing import Dict, Optional

from pycommon import tool_parser, run_tool

NAME = "clockres"
CLOCKS = (("realtime", "CLOCK_REALTIME"), ("monotonic", "CLOCK_MONOTONIC"),
          ("process-cpu", "CLOCK_PROCESS_CPUTIME_ID"), ("thread-cpu", "CLOCK_THREAD_CPUTIME_ID"))


def resolutions() -> Dict[str, Optional[float]]:
    """Clock name -> resolution in seconds (None when the clock is unavailable)."""
    result: Dict[str, Optional[float]] = {}
    for name, identifier in CLOCKS:
        clock = getattr(time, identifier, None)
        if clock is None:
            continue
        try:
            result[name] = time.clock_getres(clock)
        except OSError:
            result[name] = None
    return result


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "", __doc__)
    parser.parse_args(argv)
    failures = 0
    for name, value in resolutions().items():
        if value is None:
            print(f"{name:<12} unavailable")
            failures += 1
            continue
        nanoseconds = round(value * 1_000_000_000)
        print(f"{name:<12} {nanoseconds // 1_000_000_000}.{nanoseconds % 1_000_000_000:09d} seconds")
    return 0 if failures == 0 else 1


if __name__ == "__main__":
    run_tool(main)
