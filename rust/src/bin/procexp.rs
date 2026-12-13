//! Read-only Linux process explorer; environment values are never displayed.

use pydev::cli::Tool;

const TOOL: Tool = Tool {
    name: "procexp",
    usage: "[PID]",
    about: "List processes from Linux /proc (PID, parent, owner, state, resident memory, threads \
            and name), or show one PID in detail with its executable and open descriptor count. \
            Environment values are never read or displayed. At most 131072 processes are listed.",
};

const HEADER: &str = "PID     PPID    USER         S     RSS       THR NAME";

/// Fields of `/proc/PID/status` used by the listing.
#[derive(Debug, PartialEq)]
struct Status {
    name: Vec<u8>,
    state: u8,
    ppid: i64,
    rss_kb: u64,
    threads: u32,
    uid: u32,
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

/// The text after `key` (e.g. `b"Name:"`) with leading whitespace skipped,
/// as the `"Key: "` prefix of a `sscanf` format would match it.
fn after_key<'a>(line: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let rest = line.strip_prefix(key)?;
    let start = rest
        .iter()
        .position(|&byte| !is_space(byte))
        .unwrap_or(rest.len());
    rest.get(start..)
}

/// The leading run of non-whitespace bytes (`%s`), possibly empty.
fn token(text: &[u8]) -> &[u8] {
    let end = text
        .iter()
        .position(|&byte| is_space(byte))
        .unwrap_or(text.len());
    text.get(..end).unwrap_or_default()
}

/// Leading optional sign and decimal digits, as `%ld`; `None` without digits or on overflow.
fn signed(text: &[u8]) -> Option<i64> {
    let (negative, digits) = match text.first() {
        Some(b'-') => (true, text.get(1..)?),
        Some(b'+') => (false, text.get(1..)?),
        _ => (false, text),
    };
    let magnitude = unsigned(digits)?;
    let value = i64::try_from(magnitude).ok()?;
    Some(if negative { -value } else { value })
}

/// Leading decimal digits, as `%llu`; `None` without digits or on overflow.
fn unsigned(text: &[u8]) -> Option<u64> {
    let end = text
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(text.len());
    let digits = text.get(..end)?;
    if digits.is_empty() {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// Parse `/proc/PID/status`; Name, State, PPid and Uid are required.
fn parse_status(data: &[u8]) -> Option<Status> {
    let mut name: Option<Vec<u8>> = None;
    let mut state: Option<u8> = None;
    let mut ppid: Option<i64> = None;
    let mut uid: Option<u32> = None;
    let (mut rss_kb, mut threads) = (0u64, 0u32);
    for line in data.split(|&byte| byte == b'\n') {
        if let Some(value) = after_key(line, b"Name:")
            .map(token)
            .filter(|value| !value.is_empty())
        {
            name = Some(value.iter().take(255).copied().collect());
        } else if let Some(&value) = after_key(line, b"State:").and_then(|rest| rest.first()) {
            state = Some(value);
        } else if let Some(value) = after_key(line, b"PPid:").and_then(signed) {
            ppid = Some(value);
        } else if let Some(value) = after_key(line, b"VmRSS:").and_then(unsigned) {
            rss_kb = value;
        } else if let Some(value) = after_key(line, b"Threads:").and_then(unsigned) {
            threads = u32::try_from(value).unwrap_or(u32::MAX);
        } else if let Some(value) = after_key(line, b"Uid:").and_then(unsigned) {
            uid = Some(u32::try_from(value).ok()?);
        }
    }
    Some(Status {
        name: name?,
        state: state?,
        ppid: ppid?,
        rss_kb,
        threads,
        uid: uid?,
    })
}

/// Parse a PID operand: digits only, 1..=2147483647.
fn parse_pid(text: &str) -> Option<i32> {
    pydev::cli::parse_range(text, 1, 2_147_483_647).and_then(|value| i32::try_from(value).ok())
}

/// One listing row, every untrusted field escaped.
fn format_row(pid: i32, status: &Status, user: &[u8]) -> String {
    let user = pydev::text::escape_bytes(user.get(..user.len().min(63)).unwrap_or_default());
    format!(
        "{pid:<7} {:<7} {user:<12} {} {:>10} KB {:>5} {}",
        status.ppid,
        pydev::text::escape_bytes(&[status.state]),
        status.rss_kb,
        status.threads,
        pydev::text::escape_bytes(&status.name)
    )
}

#[cfg(target_os = "linux")]
mod explorer {
    use super::*;
    use std::ffi::CStr;
    use std::io::{self, BufWriter, Read, StdoutLock, Write};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;

    const MAX_PROCESSES: u32 = 131_072;
    const STATUS_LIMIT: u64 = 1024 * 1024;
    const EXECUTABLE_LIMIT: usize = 4095;
    const PASSWD_BUFFER_LIMIT: usize = 1 << 20;

    type Out<'a> = BufWriter<StdoutLock<'a>>;

    fn emit(out: &mut Out<'_>, text: std::fmt::Arguments<'_>) {
        if out.write_fmt(text).is_err() {
            std::process::exit(1);
        }
    }

    /// Account name for `uid`, or `None` when there is no such account.
    fn user_name(uid: libc::uid_t) -> Option<Vec<u8>> {
        // SAFETY: sysconf has no preconditions.
        let suggested = unsafe { libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX) };
        let mut size = usize::try_from(suggested)
            .unwrap_or(1024)
            .clamp(1024, PASSWD_BUFFER_LIMIT);
        loop {
            let mut buffer = vec![0u8; size];
            // SAFETY: passwd is plain old data; the all-zero pattern is valid.
            let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
            let mut result: *mut libc::passwd = std::ptr::null_mut();
            // SAFETY: every pointer refers to live storage of the stated size.
            let code = unsafe {
                libc::getpwuid_r(
                    uid,
                    &mut entry,
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                    &mut result,
                )
            };
            if code == libc::ERANGE && size < PASSWD_BUFFER_LIMIT {
                size = size.saturating_mul(2).min(PASSWD_BUFFER_LIMIT);
                continue;
            }
            if code != 0 || result.is_null() || entry.pw_name.is_null() {
                return None;
            }
            // SAFETY: on success pw_name points to a NUL-terminated string inside `buffer`.
            return Some(unsafe { CStr::from_ptr(entry.pw_name) }.to_bytes().to_vec());
        }
    }

    fn read_status(pid: i32) -> Option<Status> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(format!("/proc/{pid}/status"))
            .ok()?;
        let mut data = Vec::new();
        file.take(STATUS_LIMIT).read_to_end(&mut data).ok()?;
        parse_status(&data)
    }

    fn count_fds(pid: i32) -> u32 {
        std::fs::read_dir(format!("/proc/{pid}/fd")).map_or(0, |entries| {
            entries.fold(0u32, |count, entry| {
                if entry.is_ok() {
                    count.saturating_add(1)
                } else {
                    count
                }
            })
        })
    }

    /// Print one process; `false` when its status is unavailable.
    fn print_process(out: &mut Out<'_>, pid: i32, detailed: bool) -> bool {
        let Some(status) = read_status(pid) else {
            return false;
        };
        let user = user_name(status.uid).unwrap_or_else(|| status.uid.to_string().into_bytes());
        emit(out, format_args!("{}\n", format_row(pid, &status, &user)));
        if !detailed {
            return true;
        }
        if let Ok(target) = std::fs::read_link(format!("/proc/{pid}/exe")) {
            let bytes = target.as_os_str().as_bytes();
            let bytes = bytes
                .get(..bytes.len().min(EXECUTABLE_LIMIT))
                .unwrap_or_default();
            emit(
                out,
                format_args!("  executable: {}\n", pydev::text::escape_bytes(bytes)),
            );
        }
        emit(
            out,
            format_args!("  open descriptors: {}\n", count_fds(pid)),
        );
        emit(
            out,
            format_args!("  note: environment values are intentionally hidden\n"),
        );
        true
    }

    fn finish(out: &mut Out<'_>) {
        if out.flush().is_err() {
            std::process::exit(1);
        }
    }

    pub fn run(args: Vec<String>) -> i32 {
        let mut out = BufWriter::new(io::stdout().lock());
        match args.as_slice() {
            [operand] => {
                let pid = parse_pid(operand).unwrap_or_else(|| TOOL.usage_error("invalid PID"));
                emit(&mut out, format_args!("{HEADER}\n"));
                if !print_process(&mut out, pid, true) {
                    finish(&mut out);
                    TOOL.fail(format!("PID {pid} is unavailable"));
                }
            }
            [] => {
                let directory = std::fs::read_dir("/proc")
                    .unwrap_or_else(|error| TOOL.fail(format!("/proc: {error}")));
                emit(&mut out, format_args!("{HEADER}\n"));
                let mut seen: u32 = 0;
                for entry in directory {
                    if seen >= MAX_PROCESSES {
                        break;
                    }
                    let Ok(entry) = entry else { continue };
                    let name = entry.file_name();
                    let bytes = name.as_bytes();
                    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
                        continue;
                    }
                    if let Some(pid) = name.to_str().and_then(|text| text.parse::<i32>().ok()) {
                        let _ = print_process(&mut out, pid, false);
                    }
                    seen += 1;
                }
            }
            _ => TOOL.usage(),
        }
        finish(&mut out);
        0
    }
}

#[cfg(target_os = "linux")]
fn main() {
    let args = TOOL.string_args();
    std::process::exit(explorer::run(args));
}

#[cfg(not(target_os = "linux"))]
fn main() {
    let _ = TOOL.args();
    TOOL.fail("supported on Linux only");
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &[u8] = b"Name:\tbash\nUmask:\t0022\nState:\tS (sleeping)\nPPid:\t42\n\
Uid:\t1000\t1000\t1000\t1000\nVmRSS:\t   5120 kB\nThreads:\t3\n";

    #[test]
    fn parses_status() {
        let status = parse_status(SAMPLE).expect("complete status");
        assert_eq!(
            status,
            Status {
                name: b"bash".to_vec(),
                state: b'S',
                ppid: 42,
                rss_kb: 5120,
                threads: 3,
                uid: 1000
            }
        );
        assert_eq!(parse_status(b"Name:\tx\nState:\tR\nPPid:\t0\n"), None);
        assert_eq!(parse_status(b""), None);
    }

    #[test]
    fn escapes_rows() {
        let mut status = parse_status(SAMPLE).expect("complete status");
        status.name = b"evil\x1b[2J".to_vec();
        let row = format_row(7, &status, b"user\x07");
        assert!(row.starts_with("7       42      user\\x07     S       5120 KB     3 "));
        assert!(row.ends_with("evil\\x1b[2J"));
    }

    #[test]
    fn parses_numbers_and_pids() {
        assert_eq!(signed(b"-5 x"), Some(-5));
        assert_eq!(signed(b"x"), None);
        assert_eq!(unsigned(b"99999999999999999999999"), None);
        assert_eq!(parse_pid("1"), Some(1));
        assert_eq!(parse_pid("0"), None);
        assert_eq!(parse_pid("2147483648"), None);
        assert_eq!(parse_pid(" 1"), None);
    }
}
