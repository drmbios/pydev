"""Store question-and-answer categories in an SQLite database and list them.

'add' inserts NAME with ANSWER or replaces the answer of an existing NAME (NAME at most 4096 bytes,
ANSWER at most 65536 bytes); 'list' prints every entry ordered by name. '--backend' reports the
linked SQLite version. Stored text is escaped before it is printed.
"""

from __future__ import annotations

import sqlite3
import sys
from contextlib import closing
from pathlib import Path
from typing import List, Tuple

from pycommon import fail, terminal_text, tool_parser, run_tool

NAME = "sql"
SYNOPSIS = "--backend\n       sql DATABASE list\n       sql DATABASE add NAME ANSWER"
MAX_NAME = 4096
MAX_ANSWER = 65536


def _connect(path: Path) -> sqlite3.Connection:
    connection = sqlite3.connect(str(path), timeout=3.0)
    connection.execute(
        """CREATE TABLE IF NOT EXISTS category (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE,
            answer TEXT NOT NULL
        )"""
    )
    return connection


def initialize_database(path: Path) -> None:
    with closing(_connect(path)) as connection:
        connection.commit()


def add_category(path: Path, name: str, answer: str) -> None:
    with closing(_connect(path)) as connection, connection:
        connection.execute(
            """INSERT INTO category (name, answer) VALUES (?, ?)
               ON CONFLICT(name) DO UPDATE SET answer = excluded.answer""",
            (name, answer),
        )


def list_categories(path: Path) -> List[Tuple[int, str, str]]:
    with closing(_connect(path)) as connection:
        return connection.execute(
            "SELECT id, name, answer FROM category ORDER BY name COLLATE NOCASE"
        ).fetchall()


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, SYNOPSIS, __doc__)
    parser.add_argument("--backend", action="store_true", help="show the SQLite library version")
    parser.add_argument("operands", nargs="*", metavar="DATABASE {list|add NAME ANSWER}")
    args = parser.parse_args(argv)
    operands = args.operands
    if args.backend:
        if operands:
            parser.error("--backend takes no operands")
        print(f"sqlite3 {sqlite3.sqlite_version}")
        return 0
    if not (len(operands) == 2 and operands[1] == "list") and not (len(operands) == 4 and operands[1] == "add"):
        parser.error("expected DATABASE list or DATABASE add NAME ANSWER")
    database = Path(operands[0])
    try:
        if operands[1] == "add":
            name, answer = operands[2], operands[3]
            if len(name.encode("utf-8", "surrogateescape")) > MAX_NAME or \
                    len(answer.encode("utf-8", "surrogateescape")) > MAX_ANSWER:
                return fail(NAME, "name or answer exceeds size limit", 2)
            add_category(database, name, answer)
            print(f"Saved: {terminal_text(name)}")
        else:
            for row_id, name, answer in list_categories(database):
                print(f"{row_id}: {terminal_text(name or '')} - {terminal_text(answer or '')}")
    except (sqlite3.Error, UnicodeError) as error:
        sys.stdout.flush()
        print(f"sqlite: {terminal_text(error)}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    run_tool(main)
