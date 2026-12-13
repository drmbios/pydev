"""Guess a secret code of four distinct digits drawn from the operating system's random source.

After each guess you are told how many digits are in the right place and how many are misplaced.
ATTEMPTS (default 8, 1-100) is the number of guesses allowed; exits 0 when the code is found and
1 otherwise. Input lines longer than 62 characters are rejected.
"""

from __future__ import annotations

import random
import secrets
import sys
from typing import Optional, TextIO, Tuple

from pycommon import tool_parser, run_tool

NAME = "codebreaker"
CODE_LENGTH = 4
MAX_LINE = 62


def generate_code(rng: Optional[random.Random] = None) -> str:
    return "".join((rng or secrets.SystemRandom()).sample("0123456789", CODE_LENGTH))


def score_guess(code: str, guess: str) -> Tuple[int, int]:
    exact = sum(expected == actual for expected, actual in zip(code, guess))
    common = sum(min(code.count(digit), guess.count(digit)) for digit in set(guess))
    return exact, common - exact


def valid_guess(guess: str) -> bool:
    return len(guess) == CODE_LENGTH and all(digit in "0123456789" for digit in guess)


def play(attempts: int = 8, code: Optional[str] = None, stream: Optional[TextIO] = None) -> Optional[bool]:
    """Run a game; True when solved, False when out of attempts, None when input ended."""
    source = sys.stdin if stream is None else stream
    target_code = code or generate_code()
    used = 0
    while used < attempts:
        sys.stdout.write("Guess the 4-digit code: ")
        sys.stdout.flush()
        line = source.readline(MAX_LINE + 2)
        if not line:
            return None
        if len(line.rstrip("\r\n")) > MAX_LINE:
            while line and not line.endswith("\n"):
                line = source.readline(4096)
            print("Input too long.")
            continue
        guess = line.rstrip("\r\n")
        if not valid_guess(guess):
            print("Enter exactly four digits.")
            continue
        used += 1
        if guess == target_code:
            print(f"Unlocked in {used} attempt(s)!")
            return True
        exact, misplaced = score_guess(target_code, guess)
        print(f"{exact} exact, {misplaced} misplaced; {attempts - used} left.")
    print(f"Game over. The code was {target_code}.")
    return False


def _attempts(text: str) -> int:
    if not text.isascii() or not text.isdigit() or not 1 <= int(text) <= 100:
        raise ValueError
    return int(text)


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "[ATTEMPTS:1-100]", __doc__)
    parser.add_argument("attempts", nargs="?", help="number of guesses allowed (default 8)")
    parser.add_argument("--attempts", dest="attempts_option", metavar="N",
                        help="same as ATTEMPTS (Python-edition alias)")
    args = parser.parse_args(argv)
    if args.attempts is not None and args.attempts_option is not None:
        parser.error("give ATTEMPTS only once")
    text = args.attempts if args.attempts is not None else args.attempts_option
    try:
        attempts = 8 if text is None else _attempts(text)
    except ValueError:
        parser.error("ATTEMPTS must be an integer from 1 to 100")
    result = play(attempts)
    if result is None:
        sys.stdout.flush()
        print("input ended", file=sys.stderr)
        return 1
    return 0 if result else 1


if __name__ == "__main__":
    run_tool(main)
