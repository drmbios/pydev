# Security review — 2026-10-04

The public repository had no security policy. Authenticated inspection also
found secret scanning, push protection, CodeQL, automated security updates,
and private vulnerability reporting disabled, an unprotected default branch,
and write-enabled default Actions tokens.

## Applied repository settings

- Secret scanning and secret push protection enabled; the initial alert query
  returned no detected secrets. This is not proof that all secret formats were
  detected.
- Vulnerability alerts and Dependabot security updates enabled.
- CodeQL default setup enabled with extended queries for C/C++, Python, and
  Actions. Its initial analysis completed successfully and reported four alerts.
- Private vulnerability reporting enabled.
- Default Actions token reduced to read access; Actions cannot approve PRs.
- `master` requires a pull request, an up-to-date branch, passing `test` CI,
  dependency review, all three CodeQL analysis jobs, and resolved conversations.
  Protection also applies to administrators;
  force pushes and deletion are disallowed. No second-person review is required
  because this is a single-maintainer repository.

## Initial CodeQL triage

| Alert | Finding | Review |
| --- | --- | --- |
| 1 | Game answer printed by `codebreaker.py` | Expected Mastermind behavior; not a credential. |
| 2 | C Antivermis pathname check/open race | Recursive child access now uses pinned directory descriptors and `openat`, with opened identity checks. |
| 3 | C SAR input pathname check/open race | Replaced with nonblocking open followed by descriptor validation and byte-bounded reads. |
| 4 | Login metadata printed by `sessionx` | Expected local administration output; no remote transfer or secret values. |

The configured GitHub token can read code-scanning alerts but GitHub rejected
alert dismissal with HTTP 403. Alerts 1 and 4 remain open pending maintainer
triage. Code fixes for 2 and 3 require review/merge and a default-branch rescan;
their existence on a feature branch does not close the default-branch alerts.

## Verification and limits

The local C functional suite and AddressSanitizer/UndefinedBehaviorSanitizer
suite passed, as did 33 Python tests including 13 new security regressions.
GitHub CI also passed its Linux build, Python regressions, real MCP stdio
integration, dependency fallback builds, and sanitizer suite on PR #8.
Leak detection availability depends on the sanitizer runtime; successful tests
are not a guarantee of no memory leaks, races, or undiscovered vulnerabilities.

Dependency updates and dependency review are configured in this branch and
take effect according to GitHub's default-branch workflow rules after merging.
See [SECURITY.md](../SECURITY.md) for operating limits, including the remaining
pathname-traversal race boundary and heuristic preview redaction.

## December 2026 three-edition review

The 2.0.0 work added a Rust edition and reviewed the C and Python editions
tool by tool against it. Every finding listed in `CHANGELOG.md` under
2.0.0 was fixed and is covered by the shared CLI suite, the CLI contract test,
Python regression tests (including `tests/test_python_cli.py`, which feeds
escape sequences through file names and contents) and the C sanitizer build.
One reported issue (a possible unsigned wrap in the Antivermis byte budget)
was examined and found unreachable, because every accepted read keeps the
running total within the budget.

Known limits that remain: the Antivermis update manifest is not signed (TLS
and the publisher are the trust boundary); the Rust edition has no HTTPS
updater; the Python Antivermis checks a smaller rule set than C and Rust (see
[ANTIVERMIS_RULES.md](ANTIVERMIS_RULES.md)); the Python edition creates `write2file` outputs with mode `0600`
while C and Rust use `0666` minus the umask; CI covers Linux only.
