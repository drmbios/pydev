"""Query a WHOIS server (default whois.iana.org, TCP port 43) for a domain name or IP address.

The query and server may contain only ASCII letters, digits, '.', '-' and ':' (at most 253
characters, starting with a letter or digit so a query cannot be read as a server-side option).
Connecting, sending and every read time out after 10 seconds, the response is limited to 4 MiB,
and bytes other than printable ASCII, tab, CR and LF are shown as '?'.
"""

from __future__ import annotations

import re
import socket
import sys
from typing import BinaryIO, Optional

from pycommon import error_text, fail, tool_parser, run_tool

NAME = "whoisx"
VALID = re.compile(r"[A-Za-z0-9][A-Za-z0-9.:-]{0,252}\Z")
RESPONSE_LIMIT = 4 * 1024 * 1024
TIMEOUT = 10
_SAFE = bytes(byte if 0x20 <= byte <= 0x7E or byte in (0x09, 0x0A, 0x0D) else 0x3F for byte in range(256))


def safe_bytes(data: bytes) -> bytes:
    """Replace every byte other than printable ASCII, tab, CR and LF with '?'."""
    return data.translate(_SAFE)


def query(name: str, server: str = "whois.iana.org", limit: int = RESPONSE_LIMIT,
          output: Optional[BinaryIO] = None) -> str:
    """Run one WHOIS query; streams filtered bytes to ``output`` when given, else returns them."""
    if not VALID.fullmatch(name) or not VALID.fullmatch(server):
        raise ValueError("invalid query or server")
    chunks, total = [], 0
    with socket.create_connection((server, 43), timeout=TIMEOUT) as connection:
        connection.settimeout(TIMEOUT)
        connection.sendall((name + "\r\n").encode("ascii"))
        while True:
            chunk = connection.recv(4096)
            if not chunk:
                break
            total += len(chunk)
            if total > limit:
                raise ValueError("response limit exceeded")
            if output is not None:
                output.write(safe_bytes(chunk))
            else:
                chunks.append(chunk)
    return safe_bytes(b"".join(chunks)).decode("ascii")


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, "[--server HOST] DOMAIN_OR_IP", __doc__)
    parser.add_argument("--server", default="whois.iana.org", help="WHOIS server (default whois.iana.org)")
    parser.add_argument("name", metavar="DOMAIN_OR_IP", help="domain name or IP address to look up")
    args = parser.parse_args(argv)
    if not VALID.fullmatch(args.name) or not VALID.fullmatch(args.server):
        parser.error("invalid query or server")
    try:
        query(args.name, args.server, output=sys.stdout.buffer)
    except ValueError as error:
        return fail(NAME, error)
    except OSError as error:
        return fail(NAME, f"cannot connect to {args.server}: {error_text(error)}")
    finally:
        sys.stdout.flush()
    return 0


if __name__ == "__main__":
    run_tool(main)
