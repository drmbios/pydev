"""Print the FN (name) and TEL (telephone) values of every BEGIN:VCARD ... END:VCARD block.

The bounded vCard file is followed by a summary line. Values are escaped so control characters
cannot reach the terminal. Exits with status 1 when the last vCard is not terminated.
"""

from __future__ import annotations

import sys
from typing import List, Tuple

from pycommon import error_text, fail, read_bytes, terminal_text, tool_parser, run_tool

NAME = "contacts"


def _begins(line: bytes, word: bytes) -> bool:
    return line[:len(word)].lower() == word.lower()


def scan(data: bytes) -> Tuple[List[Tuple[str, bytes]], int, int, bool]:
    """Scan like the C edition: entries ("name"/"phone", value), contacts, phones, unterminated."""
    data = data.split(b"\0", 1)[0]
    entries: List[Tuple[str, bytes]] = []
    contacts = phones = 0
    inside = False
    for raw in data.split(b"\n"):
        line = raw[:-1] if raw.endswith(b"\r") else raw
        if _begins(line, b"BEGIN:VCARD"):
            inside = True
        elif inside and _begins(line, b"END:VCARD"):
            contacts += 1
            inside = False
        elif inside and _begins(line, b"FN:"):
            entries.append(("name", line[3:]))
        elif inside and _begins(line, b"TEL") and b":" in line:
            entries.append(("phone", line.split(b":", 1)[1]))
            phones += 1
    return entries, contacts, phones, inside


def parse_contacts(text: str) -> list[dict[str, object]]:
    """Library helper: one {"name", "phones"} dictionary per terminated vCard."""
    result: list[dict[str, object]] = []
    current: dict[str, object] | None = None
    for raw in text.split("\0", 1)[0].split("\n"):
        line = raw[:-1] if raw.endswith("\r") else raw
        upper = line.upper()
        if upper.startswith("BEGIN:VCARD"):
            current = {"name": "(unnamed)", "phones": []}
        elif current is not None and upper.startswith("END:VCARD"):
            result.append(current)
            current = None
        elif current is not None and upper.startswith("FN:"):
            current["name"] = line[3:]
        elif current is not None and upper.startswith("TEL") and ":" in line:
            phones = current["phones"]
            if isinstance(phones, list):
                phones.append(line.split(":", 1)[1])
    if current is not None:
        raise ValueError("unterminated vCard")
    return result


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "FILE.vcf", __doc__)
    parser.add_argument("file", help="bounded regular vCard file")
    args = parser.parse_args(argv)
    try:
        data = read_bytes(args.file)
    except (OSError, ValueError) as error:
        return fail(NAME, f"{args.file}: {error_text(error)}")
    entries, contacts, phones, unterminated = scan(data)
    for kind, value in entries:
        print(terminal_text(value) if kind == "name" else f"  {terminal_text(value)}")
    print(f"Total contacts: {contacts}; phone numbers: {phones}")
    return 1 if unterminated else 0


if __name__ == "__main__":
    run_tool(main)
