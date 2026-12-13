# pydev: C, Python and Rust tools

32 small Linux-style command-line tools, each written three times: in pure
C11, in standard-library Python and in Rust. The three editions are
independent implementations of the same tools with the same core arguments,
output, exit codes and safety limits. None wraps another. One shared CLI test
suite checks the C and Rust binaries, a Python test suite checks the Python
edition, and a contract test checks `--help` and `--version` for all 96
commands.

The editions differ in a few documented places: some Python tools add options
such as `--json` (`autostartx`, `syswatch`) or `--lines` (`rdr2dot0`), the
Python `antivermis` checks a smaller rule set (see the
[rule inventory](docs/ANTIVERMIS_RULES.md)), and only the C edition (when built
with libcurl) and the Python edition can download signature updates.

The [quantum-host and post-quantum guide](docs/QUANTUM.md) covers the five
quantum and post-quantum tools, OpenSSL requirements, safe key handling and
circuit examples.

## Sections

| Section | Folder | Build output | Run a tool | Dependencies |
| --- | --- | --- | --- | --- |
| C | [`c/`](c) | `bin/c/NAME` | `bin/c/lsx -S .` | C11 compiler; optional SQLite, libcurl |
| Python | [`python/`](python) | none (interpreted) | `python3 python/lsx.py -S .` | Python 3.9+ standard library only |
| Rust | [`rust/`](rust) | `rust/target/release/NAME` | `rust/target/release/lsx -S .` | Rust 1.97 (pinned); the `libc` crate only; optional SQLite |

The AI toolkit (`python/pydev_ai`, JSON collectors and a read-only MCP server)
lives in the Python section; see [AI toolkit](docs/AI_TOOLKIT.md),
[MCP setup](docs/MCP.md) and the [response schema](docs/schema/response-1.0.json).

## One command-line contract for every edition

Every tool in every edition behaves the same way ([details](docs/CLI.md)):

- `NAME --help` (`-h`) prints usage and a description to stdout and exits 0.
- `NAME --version` (`-V`) prints `NAME (pydev c|python|rust) 2.0.0` and exits 0.
- A usage error prints the usage line to stderr and exits 2.
- A runtime error prints `NAME: message` to stderr and exits 1, except where a
  tool documents its own codes (`antivermis`: 1 = findings, 2 = incomplete scan).
- File names, file contents, `/proc` data, network replies and database values
  are escaped before they reach the terminal, so they cannot inject escape codes.
- Input files are opened without following symbolic links, must be regular
  files no larger than 16 MiB, and are rejected if they change while being read.

## Requirements

- A C11 compiler (`cc`, GCC, or Clang) and a POSIX system (Linux, macOS, or BSD;
  CI tests Linux only)
- Python 3.9+ for the Python edition; Python 3.10+ for optional MCP support
- Rust 1.97 with `cargo` for the Rust edition; `rust/rust-toolchain.toml` pins
  this version, and `rustup` installs it automatically
- SQLite 3 development library for full `sql` support in C and Rust (optional)
- OpenSSL 3.5+ executable for post-quantum key generation (optional)

## Build and test

```sh
make              # C edition -> bin/c/
make rust         # Rust edition -> rust/target/release/
make check-all    # every edition: shared CLI suite, unit tests, lint, CLI contract
make c-check      # C edition only
make python-check # Python edition only
make rust-check   # Rust edition only (plus `make rust-lint` for rustfmt and clippy)
make sanitize     # C edition under AddressSanitizer and UBSan
```

For example, the same scan in each edition:

```sh
bin/c/antivermis --db signatures.hsb ~/Downloads
python3 python/antivermis.py --db signatures.hsb ~/Downloads
rust/target/release/antivermis --db signatures.hsb ~/Downloads
```

## Tools

- `pqcheck` — inventory local OpenSSL KEM and signature algorithms
- `pqkey ALGORITHM NEW_DIRECTORY` — generate ML-KEM or ML-DSA keys without overwrite
- `qasmcheck FILE` — validate/count a bounded, documented OpenQASM 2 subset
- `qsim FILE` — ideal CPU statevector simulation, up to 10 qubits and 2,048 gates
- `qbudget QUBITS` — estimate complex128 statevector payload memory without allocation
- `cntr FILE` — case-insensitive ASCII letter frequencies
- `codebreaker [ATTEMPTS]` — four-digit code game
- `parser_html FILE` — extract quoted `href` values
- `qpipper {search|install} PACKAGE` — shell-free pip launcher
- `readjson FILE` / `rdr2dot0 FILE` — bounded JSON viewers (formatted / as written)
- `sql DATABASE {list|add NAME ANSWER}` — SQLite-backed answer store
- `contacts FILE.vcf` — vCard contact summary (replaces the vague `test.py` name)
- `ttt` — two-player tic-tac-toe
- `write2file FILE TEXT` — bounded text writer
- `checksum FILE...` — CRC-32 checksums for integrity comparisons
- `hexview FILE [MAX_BYTES]` — bounded hexadecimal and ASCII file view
- `stringsx FILE [MIN_LENGTH]` — extract printable strings from binary files
- `randpass [LENGTH|--quantum]` — unbiased passwords or a 256-bit OS-random hex secret
- `syscallx NUMBER...` — translate Linux x86-64 syscall numbers into readable explanations
- `lsx [-aSr] [PATH]` — list entries with numeric permissions and recursive real sizes
- `traceflow COMMAND [ARG...]` — trace syscall and child-process dependencies as a tree (Linux x86-64)
- `syswatch [--interval SEC] [--count N] [--log DIR] | --sar TEXT_FILE` — combined CPU, memory, load, disk, and network dashboard (Linux)
- `sessionx [--terminate USER [--confirm]]` — list login sessions and owned processes, with guarded termination (Linux)
- `procexp [PID]` — process explorer with ownership, memory, threads, executable, and descriptor counts (Linux)
- `coreinfo` — hardware, kernel, CPU, page-size, and physical-memory summary
- `clockres` — show the resolution of available POSIX system clocks
- `numconv NUMBER` — safely convert decimal, hexadecimal, octal, and binary integers
- `linkscan FILE [ROOT]` — find every hard link sharing a file's device and inode
- `autostartx` — inventory standard Linux and macOS startup locations without executing entries
- `whoisx [--server HOST] NAME` — bounded WHOIS client with DNS and socket timeouts
- `antivermis [OPTIONS] PATH...` — read-only malware, miner, persistence, and rootkit-indicator scanner

`syscallx` reads the host's Linux x86-64 `unistd_64.h` table when available,
giving it coverage of the syscalls supported by the installed kernel headers.
Its built-in core table keeps common numbers such as `2` (`open`) available on
development machines that do not ship Linux headers.

`lsx` prints permissions as octal numbers such as `700` and `755`, classifies
entry types, and totals directory contents recursively using B/KB/MB/GB/TB/PB
units. Use `-a` for hidden entries, `-S` for largest-first sorting, and `-r` to
reverse the order. Symbolic links are measured but never followed.

`traceflow` launches and traces a command, follows fork/vfork/clone/exec events,
and renders syscall activity beneath each child process. It deliberately does
not attach to arbitrary running processes. `syswatch` reads bounded Linux
`/proc` metrics, draws terminal bars, and can append separate `cpu.csv`,
`memory.csv`, `network.csv`, `disk.csv`, and `load.csv` files. Use
`syswatch --sar FILE` to safely view exported text from `sar`; binary sysstat
archives must first be converted with the system `sar` command.

`sessionx` shows interactive logins and processes owned by each account. A
termination request is a dry run unless `--confirm` is supplied. It always
refuses root, PID 1, and itself, and rechecks process ownership immediately
before sending SIGTERM. `procexp` provides a compact process inventory and
detailed PID view while intentionally omitting environment variables, which
often contain API keys and other secrets.

The Python `traceflow.py` edition uses the host's `strace` command on Linux;
the C and Rust editions use native `ptrace` tracing. Linux `/proc` is required
by all three editions of `syswatch`, `sessionx`, and `procexp`. Other Python
tools use only the standard library.

## Unix utility-suite mapping

The project provides Unix-native equivalents inspired by the troubleshooting
categories in the Sysinternals Suite and NirSoft utility catalog. They are not
copies of Windows APIs or user interfaces:

| Windows utility family | pydev terminal equivalent |
| --- | --- |
| Process Monitor / ProcDump | `traceflow`, `syswatch` |
| Process Explorer / PsList | `procexp`, `sessionx` |
| Coreinfo / ClockRes | `coreinfo`, `clockres` |
| Hex2dec | `numconv` |
| FindLinks / Disk Usage | `linkscan`, `lsx` |
| Autoruns | `autostartx` |
| Whois | `whoisx` |
| Strings / file inspection | `stringsx`, `hexview`, `checksum` |
| Threat hunting | `antivermis` |

Credential and password-recovery utilities are intentionally excluded: pydev
does not extract browser passwords, wireless keys, authentication tokens, or
operating-system credential stores.

## Antivermis threat scanner

`antivermis` is a read-only threat-hunting scanner for Linux and macOS.
The C and Rust editions apply the full rule set below; the Python edition
checks the EICAR test file, signatures, miner strings and executables in
temporary storage.
It streams regular files through SHA-256, optionally checks a local signature
database, and reports explainable indicators such as compound Stratum/miner
strings, download-and-execute scripts, risky executables in temporary storage,
set-id or world-writable executables, unsafe persistence entries, and non-empty
Linux loader-preload configuration.

```sh
bin/c/antivermis ~/Downloads /tmp
bin/c/antivermis --system
bin/c/antivermis --db signatures.txt ~/Downloads
bin/c/antivermis --check-update https://trusted.example/antivermis.manifest signatures.txt
bin/c/antivermis --update-db https://trusted.example/antivermis.manifest signatures.txt
```

Signature database lines contain a 64-character SHA-256 digest, whitespace,
and a short label. Antivermis also accepts ClamAV-compatible SHA-256 hash lines
in `HashString:FileSize:MalwareName` format, including `*` for unknown size.
The harmless standard EICAR anti-malware test file is recognized without an
external database. Scans default to 100,000 files, 32 MiB per file, 1 GiB total,
64 directory levels, and 10,000 findings. `--max-files N` and
`--max-bytes MiB` can lower or raise selected limits within hard ceilings.
Symlinks, FIFOs, devices, and sockets are never followed or read.

Database updates use a small, explicit manifest rather than downloading malware
samples. Remote updates must use HTTPS; `file://` URLs are accepted for
offline testing. Antivermis limits manifests to 64 KiB and databases to 16 MiB, verifies
the database SHA-256, parses it before installation, and atomically replaces a
regular destination with a user-only (`0600`) file. There is no project-operated
signature feed yet: “latest” means the version published by the manifest URL you
choose and trust. A manifest has this format:

```text
ANTIVERMIS-MANIFEST 1
version 2026.08.19.1
database https://trusted.example/antivermis-signatures.hsb
sha256 64-lowercase-or-uppercase-hexadecimal-characters
```

The manifest itself is not cryptographically signed, so TLS and the manifest
publisher are part of the trust boundary. A compromised publisher could replace
both the database and its checksum. Full ClamAV feeds are not accepted directly;
the downloaded text must fit Antivermis's bounded SHA-256 formats and 4,096-record
limit. Builds without libcurl retain all scanning features and report the updater
as unavailable through `--update-capability`. The Rust edition has no HTTP
client and always behaves like the C build without libcurl.

Exit status `0` means a complete scan with no findings, `1` means findings were
reported, and `2` means invalid configuration or incomplete coverage caused by
errors or limits. Antivermis does not delete, quarantine, kill, upload hashes,
read credential stores, or promise that a machine is clean. Kernel rootkits can
hide evidence from user-space tools; rootkit rules therefore report indicators
for manual verification rather than definitive infection claims.

Antivermis scans raw regular files only. It does not unpack ZIP, TAR, disk-image,
or application-container formats, so compressed EICAR variants and malware
inside archives require a separately sandboxed archive scanner. This avoids
archive recursion and decompression-bomb risks in the small privileged-adjacent
codebase.

### Validation references

- [EICAR anti-malware test file](https://www.eicar.org/download-anti-malware-testfile/):
  the standard harmless file is recognized as `AV-TEST-001` by its SHA-256
  digest; the test string is assembled only inside the temporary test directory.
- [ClamAV hash-signature documentation](https://docs.clamav.net/manual/Signatures/HashSignatures.html):
  Antivermis accepts SHA-256 `HashString:FileSize:MalwareName` records and
  validates exact sizes or the documented `*` unknown-size marker.
- [MITRE ATT&CK T1496 Resource Hijacking](https://attack.mitre.org/techniques/T1496/):
  miner findings require combined evidence such as a Stratum endpoint plus
  miner/execution indicators, rather than classifying a filename or port alone.
- [YARA rules](https://virustotal.github.io/yara/): Antivermis does not yet
  parse YARA rules. Use a dedicated YARA or ClamAV deployment when logical
  signatures, archive decomposition, normalization, or maintained threat feeds
  are required.

The build automatically detects SQLite's header and library together. When
they are unavailable, every other tool still builds and `sql --backend`
explains that SQLite support is disabled. Run `make check-no-sqlite` to verify
the fallback build explicitly. The updater similarly auto-detects libcurl; run
`make check-no-curl` to verify the signature-scanner fallback without it.

## What changed

- Removed device-specific `/sdcard/qpython` paths and made every input explicit.
- Reworked the Python programs into import-safe, testable command-line apps.
- Added native C11 implementations with strict compiler warnings.
- Completed the Codebreaker and tic-tac-toe game logic.
- Replaced unsafe SQL construction with prepared statements.
- Replaced the obsolete in-process pip API and shell execution with `execvp`.
- Added bounded HTML, JSON, text, and vCard readers.
- Added checksum, binary inspection, string extraction, and secure password tools.
- Added syscall translation and recursive numeric-permission directory listing.
- Added dependency-tree syscall tracing, unified system monitoring, guarded
  session management, and Sysinternals-style process inspection.
- Added cross-platform hardware, clock, numeric-conversion, hard-link,
  autostart, and WHOIS utilities.
- Added `antivermis` with streaming SHA-256 signatures and bounded,
  explainable threat indicators plus opt-in, hash-verified database updates.
- Added repeatable functional, oversized-input, and injection-resistance tests.
- Added an independent Rust edition of all 32 tools and one command-line
  contract for all 96 commands (2.0.0).

See [CHANGELOG.md](CHANGELOG.md) for the dated development history.

## Safety and resource limits

Report vulnerabilities privately using the [security policy](SECURITY.md).
The [security review](docs/SECURITY_REVIEW.md) (October and December 2026)
records the applied GitHub controls, fixes, and remaining limitations.

Security limits:

- File readers reject inputs larger than 16 MiB.
- File readers reject FIFOs and other blocking special inputs.
- JSON nesting is capped at 128 levels.
- JSON is grammar-validated before output and formatted output is capped at 64 MiB.
- Interactive input and database fields have explicit limits.
- `qpipper` runs an allowlisted absolute Python interpreter path directly (never `PATH`, never a shell).
- `write2file` refuses symbolic-link targets and closes descriptors on every path.
- Runtime process scans and trace tracking have hard entry limits.
- Monitoring logs refuse symbolic-link files and are created with user-only permissions.
- Session termination is dry-run by default and cannot target root, PID 1, or the caller.
- `antivermis` never follows symlinks or reads special files, revalidates opened
  objects, and caps per-file, total-byte, recursion, signature, and finding work.
- The sanitizer target checks address, leak, and undefined-behavior errors where
  supported by the host compiler.

Run `make check-all` for every edition's tests and `make sanitize` for the
instrumented C memory-safety build. Build artifacts are ignored by Git;
`make clean` removes the C binaries in `bin/c`, and `cargo clean` in `rust/`
removes the Rust build output.

## License

Licensed under the repository's [Apache License 2.0](LICENSE).
