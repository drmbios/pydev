"""Print the value of every href attribute found inside a tag of a bounded HTML file.

One value per line, skipping <!-- comments -->. Values are escaped so control characters cannot
reach the terminal; the number of links found is reported on stderr. The scanner follows the C
edition: tags anywhere, quoted '>' honoured, scanning stops at an unterminated tag or comment.
"""

from __future__ import annotations

import sys
from typing import List, Union

from pycommon import error_text, fail, read_bytes, terminal_text, tool_parser, run_tool

NAME = "parser_html"
MAX_LINKS = 1_000_000
_C_SPACE = b" \t\n\x0b\x0c\r"


def _tag_end(html: bytes, start: int) -> int:
    quote = 0
    for index in range(start, len(html)):
        byte = html[index]
        if quote:
            if byte == quote:
                quote = 0
        elif byte in (0x22, 0x27):
            quote = byte
        elif byte == 0x3E:
            return index
    return -1


def _parse_tag(tag: bytes) -> List[bytes]:
    end = len(tag)
    found: List[bytes] = []
    position = 1
    while position < end and tag[position] in _C_SPACE:
        position += 1
    if position < end and tag[position] in b"/!?":
        position += 1
    while position < end and tag[position] not in _C_SPACE and tag[position] != 0x3E:
        position += 1
    while position < end:
        iteration_start = position
        while position < end and (tag[position] in _C_SPACE or tag[position] == 0x2F):
            position += 1
        if position >= end or tag[position] == 0x3E:
            break
        name_start = position
        while position < end and tag[position] not in _C_SPACE and tag[position] not in b"=/>":
            position += 1
        name = tag[name_start:position]
        while position < end and tag[position] in _C_SPACE:
            position += 1
        if position < end and tag[position] == 0x3D:
            position += 1
            while position < end and tag[position] in _C_SPACE:
                position += 1
            quote = tag[position] if position < end and tag[position] in (0x22, 0x27) else 0
            if quote:
                position += 1
            value_start = position
            if quote:
                while position < end and tag[position] != quote:
                    position += 1
            else:
                while position < end and tag[position] not in _C_SPACE and tag[position] != 0x3E:
                    position += 1
            value = tag[value_start:position]
            if quote and position < end:
                position += 1
            if name.lower() == b"href":
                found.append(value.split(b"\0", 1)[0])
        if position == iteration_start:
            position += 1
    return found


def extract_link_bytes(html: bytes) -> List[bytes]:
    """Return every href value in document order (raw bytes)."""
    links: List[bytes] = []
    position = 0
    length = len(html)
    while position < length:
        position = html.find(b"<", position)
        if position < 0:
            break
        if html.startswith(b"<!--", position):
            # Like the C edition's strstr(), the search stops at a NUL byte.
            nul = html.find(b"\0", position + 4)
            close = html.find(b"-->", position + 4, length if nul < 0 else nul)
            if close < 0:
                break
            position = close + 3
            continue
        end = _tag_end(html, position + 1)
        if end < 0:
            break
        links.extend(_parse_tag(html[position:end]))
        if len(links) > MAX_LINKS:
            raise ValueError("link limit exceeded")
        position = end + 1
    return links


def extract_links(html: Union[str, bytes]) -> List[str]:
    """Library helper: href values decoded as UTF-8 (undecodable bytes replaced)."""
    data = html.encode("utf-8") if isinstance(html, str) else html
    return [link.decode("utf-8", "replace") for link in extract_link_bytes(data)]


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "FILE", __doc__)
    parser.add_argument("file", help="bounded regular HTML file")
    args = parser.parse_args(argv)
    try:
        links = extract_link_bytes(read_bytes(args.file))
    except (OSError, ValueError) as error:
        return fail(NAME, f"{args.file}: {error_text(error)}")
    for link in links:
        print(terminal_text(link))
    sys.stdout.flush()
    print(f"{NAME}: {len(links)} link(s) found", file=sys.stderr)
    return 0


if __name__ == "__main__":
    run_tool(main)
