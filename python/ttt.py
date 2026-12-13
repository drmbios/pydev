"""Play two-player tic-tac-toe.

Players X and O alternately type a cell number from 1 to 9 on standard input; lines longer than
62 characters are rejected. Exits with status 1 if input ends early.
"""

from __future__ import annotations

import sys
from typing import List, Optional

from pycommon import tool_parser, run_tool

NAME = "ttt"
MAX_LINE = 62

WINNING_LINES = (
    (0, 1, 2), (3, 4, 5), (6, 7, 8),
    (0, 3, 6), (1, 4, 7), (2, 5, 8),
    (0, 4, 8), (2, 4, 6),
)


def render(board: List[str]) -> str:
    """The board as the C edition draws it."""
    rows = []
    for start in (0, 3, 6):
        cells = [board[index] or str(index + 1) for index in range(start, start + 3)]
        rows.append(" " + " | ".join(cells) + " ")
    return "\n-----------\n".join(rows)


def winner(board: List[str]) -> Optional[str]:
    for first, second, third in WINNING_LINES:
        if board[first] and board[first] == board[second] == board[third]:
            return board[first]
    return None


def make_move(board: List[str], position: int, player: str) -> None:
    if position not in range(1, 10):
        raise ValueError("position must be from 1 to 9")
    if board[position - 1]:
        raise ValueError("that position is already occupied")
    board[position - 1] = player


def _position(line: str) -> Optional[int]:
    text = line.rstrip("\r\n").rstrip(" \t").lstrip(" \t\n\x0b\x0c\r")
    sign = text[:1] if text[:1] in "+-" else ""
    digits = text[len(sign):]
    if not digits or not digits.isascii() or not digits.isdigit() or len(digits) > 20:
        return None
    value = int(text)
    return value if 1 <= value <= 9 else None


def play() -> Optional[str]:
    """Play one game on stdin/stdout; returns the winner, '' for a draw, None if input ended."""
    board = [""] * 9
    player = "X"
    turns = 0
    while not winner(board) and turns < 9:
        print(render(board))
        sys.stdout.write(f"Player {player}, choose 1-9: ")
        sys.stdout.flush()
        line = sys.stdin.readline(MAX_LINE + 2)
        if not line:
            return None
        if len(line.rstrip("\n")) > MAX_LINE:
            while line and not line.endswith("\n"):
                line = sys.stdin.readline(4096)
            print("Invalid position: input is too long.")
            continue
        position = _position(line)
        if position is None:
            print("Invalid position.")
            continue
        if board[position - 1]:
            print("That position is occupied.")
            continue
        board[position - 1] = player
        turns += 1
        player = "O" if player == "X" else "X"
    print(render(board))
    result = winner(board)
    print(f"Player {result} wins!" if result else "It's a draw!")
    return result or ""


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "", __doc__)
    parser.parse_args(argv)
    if play() is None:
        sys.stdout.flush()
        print("input ended", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    run_tool(main)
