# Command-line contract

Every pydev tool exists in three independent editions: C (`c/`, built to
`bin/c/NAME`), Python (`python/NAME.py`) and Rust (`rust/src/bin/NAME.rs`,
built to `rust/target/release/NAME`). All 96 commands follow the same contract.
`tests/test_cli_contract.sh` (run by `make parity` in CI) checks `--help` and
`--version` for every command; the shared CLI suite and the Python tests check
selected exit codes and error output.

## Standard options

| Option | Behaviour |
| --- | --- |
| `-h`, `--help` | Print `usage: NAME SYNOPSIS`, a description and the options to stdout; exit 0. Never reads stdin. |
| `-V`, `--version` | Print `NAME (pydev EDITION) VERSION`, for example `lsx (pydev rust) 2.0.0`; exit 0. |

The standard options are recognised as the first argument. The version comes
from one place per edition: `c/cli.h`, `python/pycommon.py` and
`rust/Cargo.toml`, all matching the top-level `VERSION` file.

## Exit status

| Status | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Runtime failure (`NAME: message` on stderr) |
| 2 | Usage error (usage line on stderr) |

Documented exceptions: `antivermis` returns 1 when it reports findings and 2
for invalid configuration or incomplete coverage; `sql` returns 3 when SQLite
support is not built in; `pqcheck` and `pqkey` return 2 when the OpenSSL
post-quantum backend is unavailable; `traceflow` returns the traced command's
status (128 + signal when it was killed).

## Output safety

- Untrusted text (file names, file contents, `/proc` and `/sys` data, utmp
  records, network replies, database values, header files) is escaped before
  printing: printable ASCII stays, a backslash becomes `\\` and every other
  byte becomes `\xNN`. Single-line views that historically used `?`
  (`linkscan`, `syswatch --sar`, `whoisx`) keep that convention.
- `readjson` and `rdr2dot0` reject invalid UTF-8 and print control characters
  inside strings as `\u00XX`.
- Write errors on stdout (for example a closed pipe) end the tool with a
  failure status instead of a crash.

## Input safety

- Input files are opened with `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, must be
  regular files, may not exceed 16 MiB and are rejected if their identity,
  size or modification time changes while they are read.
- Recursive scans (`antivermis`, `lsx`, `linkscan`) never follow symbolic links
  and cap entries, bytes and depth.
- Tools that run another program use a fixed absolute path or allowlist, an
  explicit argument vector and no shell.

## Editions at a glance

| | C | Python | Rust |
| --- | --- | --- | --- |
| Dependencies | libc; optional SQLite, libcurl | standard library | `libc` crate; optional SQLite |
| Memory safety | sanitizer CI (ASan, UBSan) | managed | safe Rust; `unsafe` only around libc calls, each with a `SAFETY` note |
| Overflow | explicit checks | arbitrary precision | `overflow-checks = true`, checked arithmetic |
| Lint | `-Wall -Wextra -Wpedantic -Wconversion -Wshadow` | `compileall` | `rustfmt`, `clippy -D warnings` |
