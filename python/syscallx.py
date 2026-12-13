"""Show the name and meaning of each Linux x86-64 syscall NUMBER (0-1048575).

Names come from '#define __NR_name number' lines of a bounded unistd_64.h header (--table, or the
system header when present) and fall back to a built-in table of the first syscalls. Names read
from a header are escaped before they are printed.
"""

from __future__ import annotations

import os
import platform
import re
import sys
from pathlib import Path
from typing import Dict, Optional, Tuple

from pycommon import error_text, fail, read_bytes, terminal_text, tool_parser, run_tool

NAME = "syscallx"
MAX_NUMBER = 1_048_575
MAX_SYSCALL_NAME = 127
DESCRIPTION_SIZE = 256
DEFAULT_TABLES = ("/usr/include/x86_64-linux-gnu/asm/unistd_64.h", "/usr/include/asm/unistd_64.h")
# Equivalent of the C edition's sscanf("#define __NR_%132s %ld") at the start of a line.
_DEFINE = re.compile(rb"#define[ \t\n\x0b\x0c\r]*__NR_[ \t\n\x0b\x0c\r]*([^ \t\n\x0b\x0c\r]{1,132})"
                     rb"[ \t\n\x0b\x0c\r]*([+-]?[0-9]+)")

X86_64_CORE = (
    "read", "write", "open", "close", "stat", "fstat", "lstat", "poll", "lseek", "mmap",
    "mprotect", "munmap", "brk", "rt_sigaction", "rt_sigprocmask", "rt_sigreturn", "ioctl",
    "pread64", "pwrite64", "readv", "writev", "access", "pipe", "select", "sched_yield", "mremap",
    "msync", "mincore", "madvise", "shmget", "shmat", "shmctl", "dup", "dup2", "pause",
    "nanosleep", "getitimer", "alarm", "setitimer", "getpid", "sendfile", "socket", "connect",
    "accept", "sendto", "recvfrom", "sendmsg", "recvmsg", "shutdown", "bind", "listen",
    "getsockname", "getpeername", "socketpair", "setsockopt", "getsockopt", "clone", "fork",
    "vfork", "execve", "exit", "wait4", "kill", "uname", "semget", "semop", "semctl", "shmdt",
    "msgget", "msgsnd", "msgrcv", "msgctl", "fcntl", "flock", "fsync", "fdatasync", "truncate",
    "ftruncate", "getdents", "getcwd", "chdir", "fchdir", "rename", "mkdir", "rmdir", "creat",
    "link", "unlink", "symlink", "readlink", "chmod", "fchmod", "chown", "fchown", "lchown",
    "umask", "gettimeofday", "getrlimit", "getrusage", "sysinfo",
)

CURATED = {
    0: "Read bytes from a file descriptor",
    1: "Write bytes to a file descriptor",
    2: "Open a file",
    3: "Close a file descriptor",
    4: "Get file information by path",
    5: "Get file information by descriptor",
    7: "Wait for activity on file descriptors",
    8: "Move a file descriptor's read or write position",
    9: "Map files or memory into a process",
    10: "Change memory access protections",
    11: "Remove a memory mapping",
    12: "Change the process data-segment boundary",
    16: "Control a device through a file descriptor",
    21: "Check access permissions for a path",
    22: "Create a one-way communication pipe",
    24: "Yield the processor to another task",
    32: "Duplicate a file descriptor",
    35: "Pause execution for a specified time",
    39: "Get the current process identifier",
    41: "Create a network socket",
    42: "Connect a socket to a remote address",
    43: "Accept an incoming socket connection",
    49: "Bind a socket to a local address",
    50: "Listen for incoming socket connections",
    56: "Create a process or thread",
    57: "Create a child process",
    59: "Replace the current process with a program",
    60: "Terminate the current process",
    61: "Wait for a process to change state",
    62: "Send a signal to a process",
    63: "Get operating-system and machine information",
    72: "Get or change file-descriptor properties",
    74: "Flush file data and metadata to storage",
    78: "Read directory entries",
    79: "Get the current working directory",
    80: "Change the current working directory",
    82: "Rename a filesystem entry",
    83: "Create a directory",
    84: "Remove an empty directory",
    87: "Remove a filesystem name",
    89: "Read the target of a symbolic link",
    90: "Change file permission bits",
    92: "Change file ownership",
    95: "Set the process file-creation permission mask",
}


def architecture_name() -> str:
    if sys.platform.startswith("linux") and platform.machine() in ("x86_64", "AMD64"):
        return "linux-x86_64"
    return "linux-x86_64-reference"


def generic_description(name: bytes) -> bytes:
    """The C edition's generated meaning: '_' as spaces, first byte upper-cased, bounded."""
    text = name.replace(b"_", b" ")
    text = text[:1].upper() + text[1:]
    return (b"Linux kernel operation: " + text)[:DESCRIPTION_SIZE - 1]


def header_lookup(table: bytes, wanted: int) -> Optional[bytes]:
    """Name defined for ``wanted`` in a unistd header; ValueError when it is too long."""
    table = table.split(b"\0", 1)[0]
    start = 0
    while start < len(table):
        match = _DEFINE.match(table, start)
        if match and int(match.group(2)) == wanted:
            name = match.group(1)
            if len(name) > MAX_SYSCALL_NAME:
                raise ValueError("syscall name exceeds internal limit")
            return name
        newline = table.find(b"\n", start)
        if newline < 0:
            break
        start = newline + 1
    return None


def load_table(path: Optional[Path] = None) -> Dict[int, Tuple[str, str]]:
    """Library helper: number -> (name, meaning) for the built-in and header-defined syscalls."""
    table = {number: (name, CURATED.get(number) or generic_description(name.encode()).decode())
             for number, name in enumerate(X86_64_CORE)}
    candidates = [path] if path else [Path(candidate) for candidate in DEFAULT_TABLES]
    for candidate in candidates:
        try:
            data = read_bytes(candidate).split(b"\0", 1)[0]
        except (OSError, ValueError):
            continue
        for line in data.splitlines():
            match = _DEFINE.match(line)
            if match and len(match.group(1)) <= MAX_SYSCALL_NAME:
                number = int(match.group(2))
                if 0 <= number <= MAX_NUMBER:
                    name = match.group(1)
                    table[number] = (name.decode("ascii", "replace"),
                                     CURATED.get(number) or generic_description(name).decode("ascii", "replace"))
        break
    return table


def find_default_table() -> Optional[str]:
    for path in DEFAULT_TABLES:
        if os.access(path, os.R_OK):
            return path
    return None


def describe(number: int, table: Optional[bytes]) -> str:
    """The C edition's three-line entry; KeyError when the number is unknown."""
    name = header_lookup(table, number) if table is not None else None
    if name is None:
        if number >= len(X86_64_CORE):
            raise KeyError(number)
        name = X86_64_CORE[number].encode()
    meaning = CURATED.get(number) or terminal_text(generic_description(name))
    return f"{number} [{architecture_name()}]\n  name: {terminal_text(name)}\n  meaning: {meaning}"


def _number(text: str) -> Optional[int]:
    if not text.isascii() or not text.isdigit() or len(text) > 20:
        return None
    value = int(text)
    return value if value <= MAX_NUMBER else None


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "[--table LINUX_UNISTD_HEADER] NUMBER...", __doc__)
    parser.add_argument("--table", metavar="LINUX_UNISTD_HEADER", help="unistd_64.h header to read names from")
    parser.add_argument("numbers", nargs="+", metavar="NUMBER", help="syscall number (0-1048575)")
    args = parser.parse_args(argv)
    table_path = args.table if args.table is not None else find_default_table()
    table = None
    if table_path is not None:
        try:
            table = read_bytes(table_path)
        except (OSError, ValueError) as error:
            return fail(NAME, f"{table_path}: {error_text(error)}")
    status = 0
    for text in args.numbers:
        number = _number(text)
        if number is None:
            fail(NAME, f"invalid syscall number: {text}")
            status = 2
            continue
        try:
            print(describe(number, table))
        except ValueError as error:
            fail(NAME, error)
            status = status or 1
        except KeyError:
            fail(NAME, f"syscall {number} is unknown for {architecture_name()}")
            status = status or 1
    return status


if __name__ == "__main__":
    run_tool(main)
