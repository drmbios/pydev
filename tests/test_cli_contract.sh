#!/bin/sh
# Uniform command-line contract shared by the C, Python and Rust editions:
#   NAME --help     -> exit 0, "usage: NAME ..." on stdout
#   NAME --version  -> exit 0, "NAME (pydev EDITION) VERSION" on stdout
# Selected exit codes for usage and runtime errors are checked by tests/test_cli_tools.sh
# (C and Rust) and tests/test_python_cli.py (Python).
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
version=$(cat "$root/VERSION")
tools=$(make -s -C "$root" --no-print-directory print-tools)
python=${PYTHON:-python3}
failures=0

check() {
    edition=$1; name=$2; shift 2
    help=$(timeout 10 "$@" --help </dev/null 2>/dev/null) || { echo "FAIL $edition $name --help exit status" >&2; failures=$((failures + 1)); return; }
    printf '%s\n' "$help" | head -n 1 | grep -q "^usage: $name" || { echo "FAIL $edition $name --help output" >&2; failures=$((failures + 1)); }
    out=$(timeout 10 "$@" --version </dev/null 2>/dev/null) || { echo "FAIL $edition $name --version exit status" >&2; failures=$((failures + 1)); return; }
    test "$out" = "$name (pydev $edition) $version" || { echo "FAIL $edition $name --version: $out" >&2; failures=$((failures + 1)); }
}

count=0
for name in $tools; do
    count=$((count + 1))
    check c "$name" "$root/bin/c/$name"
    check rust "$name" "$root/rust/target/release/$name"
    check python "$name" "$python" "$root/python/$name.py"
done

test "$count" -eq 32 || { echo "expected 32 tools, found $count" >&2; exit 1; }
test "$failures" -eq 0 || { echo "$failures CLI contract failure(s)" >&2; exit 1; }
echo "CLI contract passed for $count tools in 3 editions"
