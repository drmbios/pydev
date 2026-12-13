"""Show the local OpenSSL backend version and the KEM and signature algorithms of its default provider.

Look for ML-KEM / ML-DSA. This is an inventory, not a security certification or proof of QPU
access. The executable is /usr/bin/openssl unless PYDEV_OPENSSL selects one of the documented
allowlisted installations; each call is limited to 64 KiB of output and 10 seconds, and
non-printable output bytes are shown as '?'. Backend failures exit with status 2.
"""
import subprocess
import sys

from pqcommon import run
from pycommon import fail, tool_parser, run_tool

NAME = "pqcheck"


def main(argv=None):
    parser = tool_parser(NAME, "", __doc__)
    parser.parse_args(argv)
    try:
        print('# Local backend inventory, not a security certification. Look for ML-KEM / ML-DSA.')
        for args in (['version'], ['list', '-kem-algorithms', '-provider', 'default'],
                     ['list', '-signature-algorithms', '-provider', 'default']):
            data = run(args)
            print(''.join(chr(c) if 32 <= c < 127 or c in (9, 10) else '?' for c in data), end='')
        return 0
    except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
        return fail(NAME, exc, 2)


if __name__ == '__main__':
    run_tool(main)
