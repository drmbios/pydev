"""List entries in the standard per-user and system startup locations.

Covers XDG autostart, systemd units and cron.d on Linux; launch agents and daemons on macOS. Entry
contents are never read and symbolic links are never followed. Hidden entries are skipped, at most
100,000 entries are listed, and non-printable bytes are shown as '?'. A listing does not prove that
an entry is active or malicious. --json prints the list_startup_entries response instead.
"""

from __future__ import annotations

import json
import os
import platform
import stat
import sys
from pathlib import Path
from typing import List, Optional, Tuple

from pycommon import fail, question_marks, tool_parser, run_tool

NAME = "autostartx"
MAX_ENTRIES = 100_000


def labeled_locations(home: Optional[Path] = None) -> List[Tuple[str, Path]]:
    """The C edition's startup locations, in its order, with their labels."""
    if home is None:
        value = os.environ.get("HOME")
        home = Path(value) if value else None
    user: List[Tuple[str, Path]] = []
    if platform.system() == "Darwin":
        if home is not None:
            user.append(("user launch agents", home / "Library/LaunchAgents"))
        return user + [("system launch agents", Path("/Library/LaunchAgents")),
                       ("system launch daemons", Path("/Library/LaunchDaemons")),
                       ("apple launch agents", Path("/System/Library/LaunchAgents")),
                       ("apple launch daemons", Path("/System/Library/LaunchDaemons"))]
    if home is not None:
        user += [("desktop autostart", home / ".config/autostart"),
                 ("user systemd", home / ".config/systemd/user")]
    return user + [("system autostart", Path("/etc/xdg/autostart")),
                   ("systemd system", Path("/etc/systemd/system")),
                   ("cron", Path("/etc/cron.d"))]


def locations(home: Optional[Path] = None) -> List[Path]:
    return [path for _, path in labeled_locations(home)]


def inventory(home: Optional[Path] = None) -> List[Path]:
    """Non-hidden, non-symlink entries of every startup location (library helper)."""
    output: List[Path] = []
    for root in locations(home):
        try:
            with os.scandir(root) as entries:
                output.extend(Path(entry.path) for entry in entries
                              if not entry.name.startswith(".") and not entry.is_symlink())
        except OSError:
            continue
    return output[:MAX_ENTRIES]


def listing(home: Optional[Path] = None) -> Tuple[List[str], int]:
    """The C edition's text listing and the number of entries shown."""
    lines: List[str] = []
    total = 0
    for label, root in labeled_locations(home):
        try:
            if not stat.S_ISDIR(os.lstat(root).st_mode):
                continue
            entries = os.scandir(root)
        except OSError:
            continue
        lines.append(f"[{question_marks(label)}] {question_marks(root)}")
        with entries:
            for entry in entries:
                if total >= MAX_ENTRIES:
                    break
                if entry.name.startswith("."):
                    continue
                try:
                    is_link = stat.S_ISLNK(os.lstat(entry.path).st_mode)
                except OSError:
                    continue
                lines.append(f"  {question_marks(entry.name)}{' -> symlink' if is_link else ''}")
                total += 1
    return lines, total


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "[--json]", __doc__)
    parser.add_argument("--json", action="store_true", help="print the list_startup_entries JSON response")
    args = parser.parse_args(argv)
    if platform.system() not in ("Linux", "Darwin"):
        return fail(NAME, "startup locations are defined for Linux and macOS only")
    if args.json:
        from pydev_ai.contract import ResponseBuilder
        builder = ResponseBuilder("list_startup_entries")
        entries = []
        for item in inventory():
            evidence_id = builder.add_evidence("startup_entry", {"listed": True, "content_inspected": False}, str(item))
            entries.append({"path": str(item), "listed": True, "content_inspected": False, "malicious": None,
                            "evidence_id": evidence_id})
        builder.coverage.scanned = len(entries)
        print(json.dumps(builder.finish({"entries": entries,
                                         "interpretation": "listing does not prove an entry is active or malicious"}),
                         sort_keys=True))
        return 0
    lines, total = listing()
    if lines:
        print("\n".join(lines))
    if total >= MAX_ENTRIES:
        fail(NAME, "entry limit reached")
    if total == 0:
        print("No readable startup entries found.")
    return 0


if __name__ == "__main__":
    run_tool(main)
