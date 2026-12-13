"""Generate a post-quantum key pair with OpenSSL 3.5+ (default provider) in a new private directory.

The keys are written as private.pem (UNENCRYPTED) and public.pem, mode 0600, in a new owner-only
directory that must not already exist. Nothing existing is overwritten and there is no classical
fallback: if the algorithm is unavailable the command fails with status 2 and keeps any partial
output for inspection.
"""
import os
import stat
import subprocess
import sys

from pqcommon import ALGORITHMS, run, save
from pycommon import terminal_text, tool_parser, run_tool

NAME = "pqkey"


def main(argv=None):
    parser = tool_parser(NAME, "{ML-KEM-768|ML-KEM-1024|ML-DSA-65|ML-DSA-87} NEW_DIRECTORY", __doc__)
    parser.add_argument("algorithm", choices=ALGORITHMS, metavar="ALGORITHM", help="post-quantum algorithm")
    parser.add_argument("directory", metavar="NEW_DIRECTORY", help="directory to create (mode 0700)")
    args = parser.parse_args(argv)
    directory, key, data = None, None, bytearray()
    try:
        os.mkdir(args.directory, 0o700)
        directory = os.open(args.directory, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        info = os.fstat(directory)
        if info.st_uid != os.geteuid() or stat.S_IMODE(info.st_mode) & 0o077:
            raise ValueError('directory must be owner-only')
        data = run(['genpkey', '-provider', 'default', '-algorithm', args.algorithm])
        if not data:
            raise ValueError('empty key')
        save(directory,'private.pem',data)
        data[:] = b'\0' * len(data)
        key = os.open('private.pem',os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK,dir_fd=directory)
        info = os.fstat(key)
        if not stat.S_ISREG(info.st_mode) or info.st_size > 65536:
            raise ValueError('key must be a bounded regular file')
        data = run(['pkey','-provider','default','-pubout'],key)
        if not data:
            raise ValueError('empty public key')
        save(directory,'public.pem',data)
        print('Created private.pem (UNENCRYPTED, mode 0600) and public.pem. Protect and back up the private key.')
        return 0
    except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
        print(f'{NAME}: {terminal_text(exc)}\nKey creation incomplete; any newly created directory/files were retained for inspection. No existing files overwritten.', file=sys.stderr)
        return 2
    finally:
        data[:] = b'\0' * len(data)
        if key is not None:
            os.close(key)
        if directory is not None:
            os.close(directory)


if __name__ == '__main__':
    run_tool(main)
