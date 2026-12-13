"""Scan files and directories read-only for threat indicators; update the signature database.

Indicators are the EICAR test file, SHA-256 signatures from an optional database (plain
'HASH LABEL' lines or ClamAV-style 'HASH:SIZE:LABEL' lines), executables in temporary storage and
compound miner strings. Symbolic links and special files are skipped, never followed. Limits:
--max-files entries (default 100000, at most 1000000), --max-bytes MiB per file (default 32, at
most 64), 1 GiB in total, 64 directory levels and 10000 findings. --system also scans standard
persistence and temporary locations. Exit status: 0 no findings, 1 findings, 2 usage error,
failure or incomplete scan. Paths and labels are escaped before they are printed. No findings
does not prove that a file or host is safe.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import ssl
import stat
import sys
import tempfile
import urllib.request
import json
from dataclasses import dataclass, field
from pathlib import Path
from urllib.parse import urlparse
from pycommon import fail, read_bytes, terminal_text, tool_parser, run_tool

EICAR_SHA256 = "275a021bbfb6489e54d471899f7db9d1663fc695ec2fe2a2c4538aabf651fd0f"
MAX_DATABASE = 16 * 1024 * 1024
MAX_MANIFEST = 64 * 1024
MAX_SIGNATURES = 4096
LABEL_SIZE = 96  # labels hold at most LABEL_SIZE - 1 bytes, as in the C edition
MAX_DEPTH = 64
MAX_FINDINGS = 10_000


@dataclass(frozen=True)
class Signature:
    digest: str
    size: int | None
    label: str


@dataclass
class ScanResult:
    findings: list[tuple[str, Path, str]] = field(default_factory=list)
    files: int = 0
    bytes: int = 0
    errors: int = 0
    limited: bool = False


def parse_database(data: bytes) -> dict[str, list[Signature]]:
    """Parse a signature database exactly as the C edition does.

    Records are plain 'HASH LABEL' lines or ClamAV-style 'HASH:SIZE:LABEL' lines ('*' for any
    size); blank lines and '#' comments are skipped. Labels hold 1-95 bytes, at most 4096
    signatures are accepted, and duplicate hashes, NUL bytes and any other line (including an
    'ANTIVERMIS-SIGDB 1' header) are rejected.
    """
    if len(data) > MAX_DATABASE:
        raise ValueError("signature database exceeds 16 MiB")
    if b"\0" in data:
        raise ValueError("signature database contains binary NUL data")
    signatures: dict[str, list[Signature]] = {}
    count = 0
    for raw in data.split(b"\n"):
        line = raw.split(b"\r", 1)[0].lstrip(b" \t")
        if not line or line.startswith(b"#"):
            continue
        expected: int | None = None
        if line.find(b":") == 64:
            size_text, separator, label = line[65:].partition(b":")
            if not separator:
                raise ValueError("malformed ClamAV hash signature")
            if size_text != b"*":
                if not re.fullmatch(rb"\+?[0-9]{1,20}", size_text) or int(size_text) >= 1 << 64:
                    raise ValueError("invalid signature file size")
                expected = int(size_text)
            digest = line[:64]
        else:
            match = re.search(rb"[ \t]", line)
            if not match:
                raise ValueError("malformed signature line")
            digest, label = line[:match.start()], line[match.end():].lstrip(b" \t")
        if not re.fullmatch(rb"[0-9A-Fa-f]{64}", digest) or not 0 < len(label) < LABEL_SIZE \
                or count >= MAX_SIGNATURES:
            raise ValueError("invalid or excessive signature database")
        key = digest.decode("ascii").lower()
        if key in signatures:
            raise ValueError("duplicate signature hash")
        signatures[key] = [Signature(key, expected, label.decode("utf-8", "surrogateescape"))]
        count += 1
    return signatures


def load_database(path: Path | None) -> dict[str, list[Signature]]:
    if path is None: return {}
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_size > MAX_DATABASE: raise ValueError("database must be a bounded regular file")
    return parse_database(read_bytes(path, MAX_DATABASE))


def hash_file(path: Path, limit: int) -> tuple[str, bytes, int]:
    flags = os.O_RDONLY | getattr(os, "O_NONBLOCK", 0) | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_CLOEXEC", 0)
    descriptor = os.open(path, flags); digest = hashlib.sha256(); sample = bytearray(); total = 0
    try:
        before = os.fstat(descriptor)
        if not stat.S_ISREG(before.st_mode) or before.st_size > limit: raise ValueError("file exceeds scan limit")
        while chunk := os.read(descriptor, min(65_536, limit + 1 - total)):
            total += len(chunk)
            if total > limit: raise ValueError("file exceeds scan limit during read")
            digest.update(chunk)
            if len(sample) < 65_536: sample.extend(chunk[:65_536 - len(sample)])
        after = os.fstat(descriptor)
        if (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns) != (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns):
            raise OSError("file changed during scan")
        return digest.hexdigest(), bytes(sample), total
    finally: os.close(descriptor)


def scan(paths: list[Path], signatures: dict[str, list[Signature]], max_files: int = 100_000,
         max_file_bytes: int = 32 * 1024 * 1024, max_total: int = 1024 * 1024 * 1024) -> ScanResult:
    result = ScanResult(); stack = [(path, 0) for path in reversed(paths)]; entries = 0
    while stack:
        path, depth = stack.pop()
        entries += 1
        if entries > max_files: result.limited = True; break
        try: info = path.lstat()
        except OSError: result.errors += 1; continue
        if stat.S_ISLNK(info.st_mode) or not (stat.S_ISREG(info.st_mode) or stat.S_ISDIR(info.st_mode)): continue
        if stat.S_ISDIR(info.st_mode):
            if depth >= MAX_DEPTH: result.limited = True; continue
            try:
                children = []
                with os.scandir(path) as directory:
                    for entry in directory:
                        if len(children) + len(stack) + entries >= max_files: result.limited = True; break
                        if not entry.is_symlink(): children.append(Path(entry.path))
                stack.extend((child, depth + 1) for child in reversed(children))
            except OSError: result.errors += 1
            continue
        if result.files >= max_files or result.bytes + info.st_size > max_total: result.limited = True; break
        result.files += 1
        try: digest, sample, size = hash_file(path, min(max_file_bytes, max_total - result.bytes))
        except (OSError, ValueError): result.errors += 1; continue
        result.bytes += size
        if digest == EICAR_SHA256: result.findings.append(("AV-TEST-001", path, "harmless EICAR test signature"))
        for signature in signatures.get(digest, []):
            if signature.size is None or signature.size == size: result.findings.append(("AV-SIG-001", path, signature.label))
        lower = sample.lower()
        if b"stratum+tcp://" in lower and any(token in lower for token in (b"xmrig", b"minerd", b"donate-level")):
            result.findings.append(("AV-MINER-001", path, "compound miner/Stratum indicators"))
        if info.st_mode & stat.S_IXUSR and str(path).startswith(("/tmp/", "/var/tmp/", "/dev/shm/")):
            result.findings.append(("AV-PATH-001", path, "executable in temporary storage"))
        if len(result.findings) >= MAX_FINDINGS:
            del result.findings[MAX_FINDINGS:]
            result.limited = True
            break
    return result


class HTTPSRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, fp, code, message, headers, new_url):
        if urlparse(new_url).scheme != "https":
            raise ValueError("update redirects must remain HTTPS")
        return super().redirect_request(request, fp, code, message, headers, new_url)


def _download(url: str, limit: int) -> bytes:
    parsed = urlparse(url)
    if parsed.scheme not in ("https", "file") or any(ord(character) <= 32 or ord(character) == 127 for character in url):
        raise ValueError("update URL must use HTTPS or file:// without control characters")
    request = urllib.request.Request(url, headers={"User-Agent": "antivermis-python/1"})
    opener = urllib.request.build_opener(HTTPSRedirect(), urllib.request.HTTPSHandler(context=ssl.create_default_context()))
    with opener.open(request, timeout=60) as response:
        if urlparse(response.geturl()).scheme not in ("https", "file"): raise ValueError("unsafe update redirect")
        data = response.read(limit + 1)
    if len(data) > limit: raise ValueError("update exceeds size limit")
    return data


def parse_manifest(data: bytes) -> tuple[str, str, str]:
    if len(data) > MAX_MANIFEST or b"\0" in data: raise ValueError("invalid manifest")
    lines = [line for line in data.decode("ascii", "strict").splitlines() if line and not line.startswith("#")]
    if not lines or lines.pop(0) != "ANTIVERMIS-MANIFEST 1": raise ValueError("invalid manifest header")
    values = {}
    for line in lines:
        key, separator, value = line.partition(" ")
        if not separator or key in values or key not in ("version", "database", "sha256"): raise ValueError("invalid manifest field")
        values[key] = value
    if set(values) != {"version", "database", "sha256"}: raise ValueError("incomplete manifest")
    if not re.fullmatch(r"[A-Za-z0-9._+-]{1,63}", values["version"]): raise ValueError("invalid version")
    if not re.fullmatch(r"[0-9A-Fa-f]{64}", values["sha256"]): raise ValueError("invalid checksum")
    if urlparse(values["database"]).scheme not in ("https", "file") or any(ord(character) <= 32 or ord(character) == 127 for character in values["database"]):
        raise ValueError("invalid database URL")
    return values["version"], values["database"], values["sha256"].lower()


def update_database(manifest_url: str, destination: Path, check_only: bool = False) -> str:
    version, database_url, expected = parse_manifest(_download(manifest_url, MAX_MANIFEST))
    if urlparse(manifest_url).scheme == "https" and urlparse(database_url).scheme != "https":
        raise ValueError("remote manifests must reference an HTTPS database")
    try: current = hashlib.sha256(read_bytes(destination, MAX_DATABASE)).hexdigest() if destination.is_file() and not destination.is_symlink() else None
    except OSError: current = None
    if current == expected: return f"database is current (version {version})"
    if check_only: return f"database update available (version {version})"
    try:
        destination_info = destination.lstat()
        if not stat.S_ISREG(destination_info.st_mode): raise ValueError("destination must be a regular non-symlink file")
    except FileNotFoundError:
        pass
    database = _download(database_url, MAX_DATABASE)
    if hashlib.sha256(database).hexdigest() != expected: raise ValueError("downloaded database SHA-256 mismatch")
    parse_database(database)
    destination.parent.mkdir(parents=True, exist_ok=True)
    descriptor, temporary = tempfile.mkstemp(prefix=destination.name + ".tmp.", dir=destination.parent)
    try:
        os.fchmod(descriptor, 0o600)
        written = 0
        while written < len(database):
            amount = os.write(descriptor, database[written:])
            if amount <= 0: raise OSError("short database write")
            written += amount
        os.fsync(descriptor); os.close(descriptor); descriptor = -1
        os.replace(temporary, destination)
    finally:
        if descriptor >= 0: os.close(descriptor)
        try: os.unlink(temporary)
        except FileNotFoundError: pass
    return f"database updated to version {version}"


def system_paths() -> list[Path]:
    if __import__("platform").system() == "Darwin": return [Path("/Library/LaunchAgents"), Path("/Library/LaunchDaemons"), Path("/tmp")]
    return [Path("/etc/ld.so.preload"), Path("/etc/systemd/system"), Path("/etc/cron.d"), Path("/tmp"), Path("/dev/shm")]


NAME = "antivermis"
SYNOPSIS = ("[--json] [--db FILE] [--max-files N] [--max-bytes MiB] [--system] PATH...\n"
            "       antivermis --check-update MANIFEST_URL DATABASE\n"
            "       antivermis --update-db MANIFEST_URL DATABASE\n"
            "       antivermis --update-capability")


def main(argv: list[str] | None = None) -> int:
    parser = tool_parser(NAME, SYNOPSIS, __doc__)
    parser.add_argument("paths", nargs="*", metavar="PATH", help="file or directory to scan")
    parser.add_argument("--db", type=Path, metavar="FILE", help="signature database")
    parser.add_argument("--system", action="store_true", help="also scan standard persistence and temporary locations")
    parser.add_argument("--max-files", type=int, default=100_000, metavar="N", help="entry limit (1-1000000)")
    parser.add_argument("--max-bytes", type=int, default=32, metavar="MiB", help="per-file limit in MiB (1-64)")
    parser.add_argument("--json", action="store_true", help="print the scan_files JSON response")
    parser.add_argument("--check-update", nargs=2, metavar=("MANIFEST_URL", "DATABASE"), help="report whether an update exists")
    parser.add_argument("--update-db", nargs=2, metavar=("MANIFEST_URL", "DATABASE"), help="install a verified update")
    parser.add_argument("--update-capability", action="store_true", help="report the supported update transports")
    args = parser.parse_args(argv)
    if args.update_capability:
        print("https+file manifest updater available")
        return 0
    try:
        action = args.check_update or args.update_db
        if action:
            print(terminal_text(update_database(action[0], Path(action[1]), bool(args.check_update))))
            return 0
        paths = [Path(value) for value in args.paths] + (system_paths() if args.system else [])
        if not paths or not 1 <= args.max_files <= 1_000_000 or not 1 <= args.max_bytes <= 64:
            parser.error("invalid or missing scan paths/limits")
        if args.json:
            from pydev_ai.collectors import scan_files
            from pydev_ai.policy import RootPolicy
            roots = []
            for path_value in paths + ([args.db] if args.db else []):
                resolved = path_value.expanduser().resolve(strict=True)
                roots.append(str(resolved if resolved.is_dir() else resolved.parent))
            response = scan_files(RootPolicy(roots), [str(path) for path in paths], str(args.db) if args.db else None,
                                  args.max_files, args.max_bytes * 1024 * 1024)
            print(json.dumps(response, sort_keys=True))
            if response["status"] != "success": return 2
            return 1 if response["data"].get("finding_count", 0) else 0
        result = scan(paths, load_database(args.db), args.max_files, args.max_bytes * 1024 * 1024)
        for rule, path, evidence in result.findings:
            print(f"{rule} {terminal_text(path)}: {terminal_text(evidence)}")
        print(f"files={result.files} bytes={result.bytes} findings={len(result.findings)} errors={result.errors}")
        return 2 if result.limited or result.errors else 1 if result.findings else 0
    except (OSError, UnicodeError, ValueError) as error:
        return fail(NAME, error, 2)


if __name__ == "__main__":
    run_tool(main)
