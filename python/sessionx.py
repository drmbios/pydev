"""List interactive login sessions and cautiously terminate one user's processes (Linux).

Without arguments, list interactive login sessions (utmp) and the processes of each session's
user. With --terminate USER, list that user's processes and show which would receive SIGTERM;
nothing is signalled unless --confirm is also given. root, PID 1 and sessionx itself are always
refused, and ownership is checked again just before each signal. At most 131072 processes are
scanned. Values read from utmp and /proc are escaped before they are printed.
"""

from __future__ import annotations

import os
import pwd
import signal
import struct
import sys
from typing import List, Optional, Tuple

from pycommon import fail, terminal_text, tool_parser, run_tool

NAME = "sessionx"
MAX_PROCESSES = 131_072
UTMP_PATHS = ("/run/utmp", "/var/run/utmp")
UTMP_LIMIT = 4 * 1024 * 1024
USER_PROCESS = 7
# glibc struct utmp on Linux (384 bytes): type, pid, line, id, user, host, exit, session, tv, addr.
_UTMP = struct.Struct("<hxxi32s4s32s256shhiii16s20x")


def _cstring(raw: bytes) -> bytes:
    return raw.split(b"\0", 1)[0]


def sessions(path: Optional[str] = None) -> List[Tuple[bytes, bytes, bytes]]:
    """(user, tty, host) of every USER_PROCESS record in the utmp file."""
    for candidate in ([path] if path else UTMP_PATHS):
        try:
            with open(candidate, "rb") as stream:
                data = stream.read(UTMP_LIMIT)
        except OSError:
            continue
        records = []
        for offset in range(0, len(data) - _UTMP.size + 1, _UTMP.size):
            kind, _pid, line, _ident, user, host, *_rest = _UTMP.unpack_from(data, offset)
            if kind == USER_PROCESS:
                records.append((_cstring(user), _cstring(line), _cstring(host)))
        return records
    return []


def _uid_of(pid: int) -> Optional[int]:
    try:
        return os.stat(f"/proc/{pid}").st_uid
    except OSError:
        return None


def _command(pid: int) -> bytes:
    try:
        with open(f"/proc/{pid}/comm", "rb") as stream:
            return stream.read(256).split(b"\n", 1)[0].rstrip(b"\r")
    except OSError:
        return b""


def _signal(pid: int, uid: int) -> str:
    """Send SIGTERM after re-checking ownership; a pidfd pins the process where available."""
    opener = getattr(os, "pidfd_open", None)
    sender = getattr(signal, "pidfd_send_signal", None)
    descriptor = None
    try:
        if opener and sender:
            try:
                descriptor = opener(pid)
            except OSError:
                descriptor = None
        if _uid_of(pid) != uid:
            return " skipped=ownership-changed"
        if descriptor is not None:
            sender(descriptor, signal.SIGTERM)
        else:
            os.kill(pid, signal.SIGTERM)
        return " sent=SIGTERM"
    except OSError as error:
        return f" error={terminal_text(error.strerror or error)}"
    finally:
        if descriptor is not None:
            os.close(descriptor)


def walk_processes(uid: int, terminate: bool = False, confirmed: bool = False) -> int:
    try:
        names = os.listdir("/proc")
    except OSError as error:
        return fail(NAME, f"/proc: {error.strerror or error}")
    seen = failures = 0
    for name in names:
        if seen >= MAX_PROCESSES:
            break
        if not (name.isascii() and name.isdigit()) or not 1 <= int(name) <= 2_147_483_647:
            continue
        pid = int(name)
        seen += 1
        if _uid_of(pid) != uid:
            continue
        command = _command(pid)
        line = f"  pid={pid} command={terminal_text(command) if command else '?'}"
        if terminate:
            if pid in (1, os.getpid()):
                line += " protected"
            elif not confirmed:
                line += " would-send=SIGTERM"
            else:
                outcome = _signal(pid, uid)
                failures += outcome != " sent=SIGTERM"
                line += outcome
        print(line)
    if seen >= MAX_PROCESSES:
        fail(NAME, "process scan limit reached")
    return 1 if failures else 0


def list_sessions() -> int:
    records = sessions()
    for user, tty, host in records:
        try:
            account = pwd.getpwnam(user.decode("utf-8", "surrogateescape"))
        except (KeyError, ValueError):
            account = None
        print(f"user={terminal_text(user)} tty={terminal_text(tty)} host={terminal_text(host)} "
              f"uid={'known' if account else 'unknown'}")
        if account:
            walk_processes(account.pw_uid)
    if not records:
        print("No interactive login sessions found.")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "[--terminate USER [--confirm]]", __doc__)
    parser.add_argument("--terminate", metavar="USER", help="list (and with --confirm, signal) USER's processes")
    parser.add_argument("--confirm", action="store_true", help="actually send SIGTERM")
    args = parser.parse_args(argv)
    if args.confirm and args.terminate is None:
        parser.error("--confirm requires --terminate")
    if not sys.platform.startswith("linux"):
        return fail(NAME, "supported on Linux only")
    if args.terminate is None:
        return list_sessions()
    try:
        account = pwd.getpwnam(args.terminate)
    except (KeyError, ValueError):
        return fail(NAME, f"unknown user: {args.terminate}")
    if account.pw_uid == 0:
        return fail(NAME, "refusing to terminate root processes")
    print(f"user={terminal_text(account.pw_name)} uid={account.pw_uid} mode={'SIGTERM' if args.confirm else 'dry-run'}")
    return walk_processes(account.pw_uid, terminate=True, confirmed=args.confirm)


if __name__ == "__main__":
    run_tool(main)
