"""Bounded JSON validation and re-emission shared by readjson and rdr2dot0.

Port of c/jsonfmt.c and rust/src/jsonfmt.rs: a recursive-descent validator
limited to MAX_DEPTH nesting levels, followed by a re-scan of the validated
text that either copies it verbatim (compact) or re-indents it with two spaces
per level (pretty). As in the Rust edition the document must be valid UTF-8,
and DEL and the C1 control characters inside strings are written as the
equivalent ``\\u00XX`` escapes so they cannot act on a terminal.
"""

from __future__ import annotations

import re

MAX_DEPTH = 128
MAX_OUTPUT = 64 * 1024 * 1024

_SPACE = b" \t\r\n"
_C_SPACE = b" \t\n\x0b\x0c\r"
_C_SPACE_RUN = re.compile(rb"[ \t\n\x0b\x0c\r]*")
_STRING_BODY = re.compile(rb'[^"\\\x00-\x1f]*')
_NUMBER = re.compile(rb"-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?")
_HEX4 = re.compile(rb"[0-9A-Fa-f]{4}")
_CONTROL = re.compile(rb"\x7f|\xc2[\x80-\x9f]")


class JSONFormatError(ValueError):
    """The document is invalid or the output would exceed MAX_OUTPUT."""


class _Syntax(Exception):
    pass


class _Nesting(Exception):
    pass


class _Parser:
    def __init__(self, text: bytes) -> None:
        self.text = text
        self.position = 0

    def skip_space(self) -> None:
        text, position = self.text, self.position
        while position < len(text) and text[position] in _SPACE:
            position += 1
        self.position = position

    def string(self) -> None:
        text = self.text
        if text[self.position:self.position + 1] != b'"':
            raise _Syntax
        self.position += 1
        while True:
            self.position = _STRING_BODY.match(text, self.position).end()
            if self.position >= len(text):
                raise _Syntax
            byte = text[self.position]
            self.position += 1
            if byte == 0x22:  # closing quote
                return
            if byte != 0x5C:  # control character
                raise _Syntax
            escape = text[self.position:self.position + 1]
            self.position += 1
            if escape and escape in b'"\\/bfnrt':
                continue
            if escape != b"u" or not _HEX4.match(text, self.position):
                raise _Syntax
            self.position += 4

    def number(self) -> None:
        match = _NUMBER.match(self.text, self.position)
        if not match:
            raise _Syntax
        self.position = match.end()

    def compound(self, depth: int, closing: int, is_object: bool) -> None:
        if depth >= MAX_DEPTH:
            raise _Nesting
        self.position += 1
        self.skip_space()
        if self.position < len(self.text) and self.text[self.position] == closing:
            self.position += 1
            return
        while True:
            if is_object:
                self.string()
                self.skip_space()
                if self.text[self.position:self.position + 1] != b":":
                    raise _Syntax
                self.position += 1
                self.skip_space()
            self.value(depth + 1)
            self.skip_space()
            if self.position >= len(self.text):
                raise _Syntax
            byte = self.text[self.position]
            self.position += 1
            if byte == closing:
                return
            if byte != 0x2C:
                raise _Syntax
            self.skip_space()

    def value(self, depth: int) -> None:
        self.skip_space()
        if self.position >= len(self.text):
            raise _Syntax
        byte = self.text[self.position]
        if byte == 0x22:
            self.string()
        elif byte == 0x7B:
            self.compound(depth, 0x7D, True)
        elif byte == 0x5B:
            self.compound(depth, 0x5D, False)
        elif byte in b"tfn":
            for word in (b"true", b"false", b"null"):
                if self.text.startswith(word, self.position):
                    self.position += len(word)
                    return
            raise _Syntax
        else:
            self.number()


def validate(text: bytes) -> None:
    """Accept exactly one JSON value (surrounding whitespace allowed) as UTF-8."""
    parser = _Parser(text)
    try:
        parser.value(0)
    except _Nesting:
        raise JSONFormatError("JSON nesting limit exceeded") from None
    except _Syntax:
        parser.skip_space()
        raise JSONFormatError(f"invalid JSON syntax near byte {parser.position}") from None
    parser.skip_space()
    if parser.position != len(text):
        raise JSONFormatError(f"invalid JSON syntax near byte {parser.position}")
    try:
        text.decode("utf-8")
    except UnicodeDecodeError as error:
        raise JSONFormatError(f"invalid UTF-8 in JSON near byte {error.start}") from None


def _escape_controls(segment: bytes) -> bytes:
    return _CONTROL.sub(lambda match: b"\\u00%02x" % match.group()[-1], segment)


def _format(text: bytes, pretty: bool) -> bytes:
    out = bytearray()
    depth = 0
    index = 0
    length = len(text)
    previous = -1  # last non-space input byte outside string bodies
    while index < length:
        byte = text[index]
        if byte == 0x22:
            # Copy the whole (validated) string literal at once.
            end = index + 1
            while True:
                end = _STRING_BODY.match(text, end).end()
                if text[end] == 0x22:
                    break
                end += 2  # backslash and the escaped character
            out += _escape_controls(text[index:end + 1])
            index = end + 1
            previous = 0x22
            continue
        if byte not in _C_SPACE:
            significant = byte
        else:
            significant = previous
        if not pretty:
            out.append(byte)
            index += 1
        elif byte in (0x7B, 0x5B):
            closing = 0x7D if byte == 0x7B else 0x5D
            out.append(byte)
            depth += 1
            index += 1
            following = _C_SPACE_RUN.match(text, index).end()
            if following < length and text[following] != closing:
                out += b"\n" + b"  " * depth
        elif byte in (0x7D, 0x5D):
            opening = 0x7B if byte == 0x7D else 0x5B
            depth = max(depth - 1, 0)
            if previous not in (-1, opening):
                out += b"\n" + b"  " * depth
            out.append(byte)
            index += 1
        elif byte == 0x2C:
            out += b",\n" + b"  " * depth
            index += 1
        elif byte == 0x3A:
            out += b": "
            index += 1
        else:
            if byte not in _C_SPACE:
                out.append(byte)
            index += 1
        previous = significant
        if len(out) > MAX_OUTPUT:
            raise JSONFormatError(f"formatted output exceeds {MAX_OUTPUT}-byte limit")
    out.append(0x0A)
    if len(out) > MAX_OUTPUT:
        raise JSONFormatError(f"formatted output exceeds {MAX_OUTPUT}-byte limit")
    return bytes(out)


def render(text: bytes, pretty: bool) -> bytes:
    """Validate ``text`` and return it re-emitted with a trailing newline."""
    validate(text)
    return _format(text, pretty)
