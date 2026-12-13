"""Run pip's 'index versions' (search) or 'install' for one PACKAGE, without a shell.

The current Python interpreter runs '-m pip index versions -- PACKAGE' (search) or
'-m pip install -- PACKAGE' (install). PACKAGE must be 1-512 bytes and must not start with '-',
so it can never be read as a pip option.
"""

from __future__ import annotations

import subprocess
import sys

from pycommon import fail, tool_parser, run_tool

NAME = "qpipper"
ACTIONS = ("search", "install")


def validate(action: str, package: str) -> None:
    """The C edition's checks: known action, 1-512 bytes, no leading '-'."""
    if action not in ACTIONS:
        raise ValueError("unknown action")
    size = len(package.encode("utf-8", "surrogateescape"))
    if size == 0 or size > 512 or package.startswith("-"):
        raise ValueError("invalid package specification length")


def run_pip(action: str, package: str) -> int:
    validate(action, package)
    command = [sys.executable, "-m", "pip"]
    if action == "search":
        command.extend(["index", "versions", "--", package])
    else:
        command.extend(["install", "--", package])
    return subprocess.run(command, check=False).returncode


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "{search|install} PACKAGE", __doc__)
    parser.add_argument("action", choices=ACTIONS, help="search or install")
    parser.add_argument("package", metavar="PACKAGE", help="package name or install specifier")
    args = parser.parse_args(argv)
    try:
        validate(args.action, args.package)
    except ValueError as error:
        return fail(NAME, error, 2)
    try:
        return run_pip(args.action, args.package)
    except OSError as error:
        return fail(NAME, f"{sys.executable}: {error}", 127)


if __name__ == "__main__":
    run_tool(main)
