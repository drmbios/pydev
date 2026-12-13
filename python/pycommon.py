"""Shared bounded-file, terminal-safety and command-line helpers for the Python tools."""

from __future__ import annotations

import argparse
import os
import signal
import stat
import sys
from pathlib import Path
from typing import Callable, NoReturn

MAX_INPUT = 16 * 1024 * 1024
# Compiled-in constants: nothing is read at run time to build the version text.
PYDEV_VERSION = "2.0.0"
PYDEV_EDITION = "python"


def version_text(name: str) -> str:
    """Return the uniform ``NAME (pydev python) VERSION`` line."""
    return f"{name} (pydev {PYDEV_EDITION}) {PYDEV_VERSION}"


def _as_bytes(value: object) -> bytes:
    if isinstance(value, (bytes, bytearray, memoryview)):
        return bytes(value)
    if isinstance(value, os.PathLike):
        value = os.fspath(value)
        if isinstance(value, bytes):
            return value
    # surrogateescape restores the raw bytes of undecodable file names.
    return str(value).encode("utf-8", "surrogateescape")


def terminal_text(value: object) -> str:
    """Render untrusted text so no control sequence reaches a terminal.

    Matches rust/src/text.rs ``escape_bytes``: printable ASCII is kept, a
    backslash is doubled and every other byte of the UTF-8 (or raw) encoding
    becomes ``\\xNN``.
    """
    out = []
    for byte in _as_bytes(value):
        if byte == 0x5C:
            out.append("\\\\")
        elif 0x20 <= byte <= 0x7E:
            out.append(chr(byte))
        else:
            out.append(f"\\x{byte:02x}")
    return "".join(out)


def question_marks(value: object) -> str:
    """Replace every non-printable ASCII byte with '?' (the C editions' log/list convention)."""
    return "".join(chr(byte) if 0x20 <= byte <= 0x7E else "?" for byte in _as_bytes(value))


class ToolParser(argparse.ArgumentParser):
    """argparse parser whose error messages are terminal-safe."""

    def error(self, message: str) -> NoReturn:
        self.print_usage(sys.stderr)
        self.exit(2, f"{self.prog}: {terminal_text(message)}\n")


def tool_parser(name: str, synopsis: str, description: str, **kwargs: object) -> ToolParser:
    """Build the uniform parser: ``usage: NAME SYNOPSIS``, -h/--help and -V/--version."""
    parser = ToolParser(prog=name, usage=f"%(prog)s {synopsis}".rstrip(), description=description, **kwargs)
    parser.add_argument("-V", "--version", action="version", version=version_text(name),
                        help="show the version and exit")
    return parser


def run_tool(main: Callable[[], int]) -> NoReturn:
    """Script entry point: restore default SIGPIPE (like the C tools) and exit with main()'s status."""
    if hasattr(signal, "SIGPIPE"):
        signal.signal(signal.SIGPIPE, signal.SIG_DFL)
    sys.exit(main())


def fail(name: str, message: object, code: int = 1) -> int:
    """Print ``NAME: message`` (escaped) on stderr and return the exit status."""
    sys.stdout.flush()
    print(f"{name}: {terminal_text(message)}", file=sys.stderr)
    return code


def error_text(error: BaseException) -> str:
    """OS errors without the Python-specific ``[Errno N]`` prefix."""
    if isinstance(error, OSError) and error.strerror:
        return error.strerror
    return str(error)


def regular_file(path: str | os.PathLike[str], limit: int = MAX_INPUT) -> tuple[int, os.stat_result]:
    """Open a regular file without following its final symlink."""
    flags = os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_CLOEXEC", 0) | getattr(os, "O_NOFOLLOW", 0)
    descriptor = os.open(path, flags)
    try:
        info = os.fstat(descriptor)
        if not stat.S_ISREG(info.st_mode) or info.st_size > limit:
            raise ValueError(f"input must be a regular file no larger than {limit} bytes")
        return descriptor, info
    except Exception:
        os.close(descriptor)
        raise


def read_bytes(path: str | os.PathLike[str], limit: int = MAX_INPUT) -> bytes:
    descriptor, before = regular_file(path, limit)
    try:
        chunks: list[bytes] = []
        total = 0
        while True:
            chunk = os.read(descriptor, min(65_536, limit + 1 - total))
            if not chunk:
                break
            chunks.append(chunk)
            total += len(chunk)
            if total > limit:
                raise ValueError("input grew beyond the configured limit")
        after = os.fstat(descriptor)
        if (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns) != (
            after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns
        ):
            raise OSError("input changed while being read")
        return b"".join(chunks)
    finally:
        os.close(descriptor)


def safe_text(value: object) -> str:
    return str(value).encode("unicode_escape", "backslashreplace").decode("ascii")


def path_is_within(path: Path, parent: Path) -> bool:
    try:
        path.resolve().relative_to(parent.resolve())
        return True
    except (OSError, ValueError):
        return False
