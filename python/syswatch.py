"""Show CPU, memory, network, disk and load figures sampled from Linux /proc.

Samples are taken every SEC seconds (1-86400, default 1) for N samples (1-86400, default 1 in the
Python edition). --log appends CSV files to DIR, which must be a real directory, not a symbolic
link. --sar prints a saved sar text report (regular file up to 16 MiB, symbolic links refused) with
non-printable bytes replaced by '?'. --json (a Python-edition extension) prints the
sample_system_metrics response instead.
"""

from __future__ import annotations

import csv
import json
import os
import stat
import sys
import time
from pathlib import Path

from pycommon import error_text, fail, read_bytes, terminal_text, tool_parser, run_tool

NAME = "syswatch"
SYNOPSIS = "[--interval SEC] [--count N] [--log DIR] [--json] | --sar TEXT_FILE"
_SAR_SAFE = bytes(byte if 0x20 <= byte <= 0x7E or byte in (0x09, 0x0A) else 0x3F for byte in range(256))


def snapshot(interval: float = 1.0) -> dict:
    from pydev_ai.metrics import sample_system
    return sample_system(interval)


def show_sar(path: str) -> int:
    try:
        data = read_bytes(path)
    except (OSError, ValueError):
        return fail(NAME, "SAR input must be a regular text file up to 16 MiB")
    print(f"SAR report: {terminal_text(path)}")
    sys.stdout.flush()
    sys.stdout.buffer.write(data.translate(_SAR_SAFE))
    sys.stdout.buffer.flush()
    return 0


def open_log_directory(directory: Path) -> int:
    """Create (mode 0700) and open DIR without following a symbolic link."""
    try:
        os.mkdir(directory, 0o700)
    except FileExistsError:
        pass
    flags = os.O_RDONLY | getattr(os, "O_DIRECTORY", 0) | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_CLOEXEC", 0)
    try:
        handle = os.open(directory, flags)
    except OSError:
        raise ValueError("log target must be a real directory") from None
    if not stat.S_ISDIR(os.fstat(handle).st_mode):
        os.close(handle)
        raise ValueError("log target must be a real directory")
    return handle


def log_metrics(directory: Path, values: dict) -> None:
    """Append one row per metric; every file is opened relative to a no-follow directory handle."""
    handle = open_log_directory(directory)
    try:
        pairs = (("cpu", values["cpu"]["utilization_percent"]), ("memory", values["memory"]["used_bytes"]),
                 ("network", values["network_aggregate"]["rx_bytes_per_second"]
                  + values["network_aggregate"]["tx_bytes_per_second"]),
                 ("disk", sum(row["read_bytes_per_second"] + row["write_bytes_per_second"]
                              for row in values["disk_devices"])),
                 ("load", os.getloadavg()[0]))
        for name, value in pairs:
            descriptor = os.open(f"{name}.csv", os.O_WRONLY | os.O_APPEND | os.O_CREAT | getattr(os, "O_NOFOLLOW", 0)
                                 | getattr(os, "O_CLOEXEC", 0), 0o600, dir_fd=handle)
            if not stat.S_ISREG(os.fstat(descriptor).st_mode):
                os.close(descriptor)
                raise ValueError("log file must be a regular file")
            with os.fdopen(descriptor, "a", newline="") as stream:
                csv.writer(stream).writerow((int(time.time()), value))
    finally:
        os.close(handle)


def _bounded(parser, text: str) -> int:
    if not text.isascii() or not text.isdigit() or len(text) > 20 or not 1 <= int(text) <= 86_400:
        parser.error("invalid numeric option")
    return int(text)


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, SYNOPSIS, __doc__)
    parser.add_argument("--interval", default="1", metavar="SEC", help="seconds between samples (1-86400)")
    parser.add_argument("--count", default="1", metavar="N", help="number of samples (1-86400)")
    parser.add_argument("--log", type=Path, metavar="DIR", help="append CSV files to DIR")
    parser.add_argument("--sar", metavar="TEXT_FILE", help="print a saved sar text report")
    parser.add_argument("--json", action="store_true", help="print sample_system_metrics JSON responses")
    args = parser.parse_args(argv)
    if args.sar is not None:
        return show_sar(args.sar)
    interval, count = _bounded(parser, args.interval), _bounded(parser, args.count)
    try:
        if args.log:
            os.close(open_log_directory(args.log))
        for _ in range(count):
            values = snapshot(float(interval))
            if args.json:
                from pydev_ai.contract import ResponseBuilder
                builder = ResponseBuilder("sample_system_metrics")
                builder.warnings.extend(values.pop("warnings"))
                evidence_id = builder.add_evidence("sample_window", {"duration_seconds": values["sample_duration_seconds"]},
                                                   "monotonic clock")
                values["evidence_id"] = evidence_id
                print(json.dumps(builder.finish(values), sort_keys=True))
            else:
                print("CPU={:.2f}% Memory={:.2f}% Network_RX={:.0f}B/s Network_TX={:.0f}B/s".format(
                    values["cpu"]["utilization_percent"], values["memory"]["utilization_percent"],
                    values["network_aggregate"]["rx_bytes_per_second"], values["network_aggregate"]["tx_bytes_per_second"]))
            if args.log:
                log_metrics(args.log, values)
            sys.stdout.flush()
    except (OSError, RuntimeError, ValueError) as error:
        return fail(NAME, error_text(error))
    return 0


if __name__ == "__main__":
    run_tool(main)
