//! List login sessions and cautiously terminate one user's processes.

use pydev::cli::Tool;

const TOOL: Tool = Tool {
    name: "sessionx",
    usage: "[--terminate USER [--confirm]]",
    about: "Without arguments, list interactive login sessions (utmpx) and the processes of each \
            session's user. With --terminate USER, list that user's processes and show which \
            would receive SIGTERM; nothing is signalled unless --confirm is also given. root, \
            PID 1 and sessionx itself are always refused, and ownership is checked again just \
            before each signal. At most 131072 processes are scanned.",
};

/// Bytes of a fixed-size C character array up to the first NUL.
fn c_field(field: &[libc::c_char]) -> Vec<u8> {
    field
        .iter()
        .map(|&value| value as u8)
        .take_while(|&byte| byte != 0)
        .collect()
}

/// First line of a `/proc/PID/comm` read, without the line terminator.
fn command_text(data: &[u8]) -> &[u8] {
    let end = data
        .iter()
        .position(|&byte| byte == b'\r' || byte == b'\n')
        .unwrap_or(data.len());
    data.get(..end).unwrap_or_default()
}

/// A `/proc` entry name that is a PID in 1..=2147483647.
fn pid_name(name: &[u8]) -> Option<libc::pid_t> {
    if name.is_empty() || !name.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let value: i64 = std::str::from_utf8(name).ok()?.parse().ok()?;
    if !(1..=2_147_483_647).contains(&value) {
        return None;
    }
    libc::pid_t::try_from(value).ok()
}

/// `strerror`-style text without Rust's " (os error N)" suffix.
fn os_message(code: i32) -> String {
    let text = std::io::Error::from_raw_os_error(code).to_string();
    match text.rfind(" (os error ") {
        Some(index) => text.get(..index).unwrap_or(&text).to_string(),
        None => text,
    }
}

#[cfg(target_os = "linux")]
mod sessions {
    use super::*;
    use pydev::text::escape_bytes;
    use std::ffi::{CStr, CString, OsString};
    use std::io::{self, BufWriter, Read, StdoutLock, Write};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    const MAX_PROCESSES: u32 = 131_072;
    const COMMAND_LIMIT: u64 = 255;
    const PASSWD_BUFFER_LIMIT: usize = 1 << 20;

    type Out<'a> = BufWriter<StdoutLock<'a>>;

    fn emit(out: &mut Out<'_>, text: std::fmt::Arguments<'_>) {
        if out.write_fmt(text).is_err() {
            std::process::exit(1);
        }
    }

    /// Look up an account by name: `(pw_name, pw_uid)`.
    fn account_by_name(name: &CStr) -> Option<(Vec<u8>, libc::uid_t)> {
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
            // SAFETY: every pointer refers to live storage of the stated size; `name` is NUL-terminated.
            let code = unsafe {
                libc::getpwnam_r(
                    name.as_ptr(),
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
            let account_name = unsafe { CStr::from_ptr(entry.pw_name) }.to_bytes().to_vec();
            return Some((account_name, entry.pw_uid));
        }
    }

    fn process_uid(pid: libc::pid_t) -> Option<libc::uid_t> {
        std::fs::metadata(format!("/proc/{pid}"))
            .ok()
            .map(|meta| meta.uid())
    }

    fn process_command(pid: libc::pid_t) -> Vec<u8> {
        let mut data = Vec::new();
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(format!("/proc/{pid}/comm"));
        if let Ok(file) = opened {
            let _ = file.take(COMMAND_LIMIT).read_to_end(&mut data);
        }
        command_text(&data).to_vec()
    }

    fn walk_processes(
        out: &mut Out<'_>,
        wanted: libc::uid_t,
        terminate: bool,
        confirmed: bool,
    ) -> i32 {
        let directory = match std::fs::read_dir("/proc") {
            Ok(directory) => directory,
            Err(error) => {
                let _ = out.flush();
                TOOL.warn(format!("/proc: {error}"));
                return 1;
            }
        };
        let self_pid = libc::pid_t::try_from(std::process::id()).unwrap_or(-1);
        let mut seen: u32 = 0;
        let mut failures: u32 = 0;
        for entry in directory {
            if seen >= MAX_PROCESSES {
                break;
            }
            let Ok(entry) = entry else { continue };
            let Some(pid) = pid_name(entry.file_name().as_bytes()) else {
                continue;
            };
            seen += 1;
            if process_uid(pid) != Some(wanted) {
                continue;
            }
            let command = process_command(pid);
            let shown = if command.is_empty() {
                "?".to_string()
            } else {
                escape_bytes(&command)
            };
            emit(out, format_args!("  pid={pid} command={shown}"));
            if !terminate {
                emit(out, format_args!("\n"));
                continue;
            }
            if pid == 1 || pid == self_pid {
                emit(out, format_args!(" protected\n"));
                continue;
            }
            if !confirmed {
                emit(out, format_args!(" would-send=SIGTERM\n"));
                continue;
            }
            // Revalidate ownership immediately before signaling to resist PID reuse.
            if process_uid(pid) != Some(wanted) {
                emit(out, format_args!(" skipped=ownership-changed\n"));
                failures += 1;
                continue;
            }
            // SAFETY: kill has no memory-safety preconditions; pid is a validated positive PID.
            if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
                let code = io::Error::last_os_error().raw_os_error().unwrap_or(0);
                emit(out, format_args!(" error={}\n", os_message(code)));
                failures += 1;
            } else {
                emit(out, format_args!(" sent=SIGTERM\n"));
            }
        }
        if seen >= MAX_PROCESSES {
            let _ = out.flush();
            TOOL.warn("process scan limit reached");
        }
        i32::from(failures > 0)
    }

    fn list_sessions(out: &mut Out<'_>) -> i32 {
        let mut count: u32 = 0;
        let mut records = Vec::new();
        // SAFETY: the utmpx iteration functions are used from this single thread only, and each
        // record is copied out before the next getutxent call can overwrite it.
        unsafe {
            libc::setutxent();
            loop {
                let record = libc::getutxent();
                if record.is_null() {
                    break;
                }
                let record = &*record;
                if record.ut_type != libc::USER_PROCESS {
                    continue;
                }
                records.push((
                    c_field(&record.ut_user),
                    c_field(&record.ut_line),
                    c_field(&record.ut_host),
                ));
                if records.len() >= MAX_PROCESSES as usize {
                    break;
                }
            }
            libc::endutxent();
        }
        for (user, line, host) in records {
            let account = CString::new(user.clone())
                .ok()
                .and_then(|name| account_by_name(&name));
            emit(
                out,
                format_args!(
                    "user={} tty={} host={} uid={}\n",
                    escape_bytes(&user),
                    escape_bytes(&line),
                    escape_bytes(&host),
                    if account.is_some() {
                        "known"
                    } else {
                        "unknown"
                    }
                ),
            );
            if let Some((_, uid)) = account {
                let _ = walk_processes(out, uid, false, false);
            }
            count += 1;
        }
        if count == 0 {
            emit(out, format_args!("No interactive login sessions found.\n"));
        }
        0
    }

    pub fn run(args: Vec<OsString>) -> i32 {
        let mut out = BufWriter::new(io::stdout().lock());
        let code = match args.as_slice() {
            [] => list_sessions(&mut out),
            [flag, user] if flag == "--terminate" => terminate(&mut out, user, false),
            [flag, user, confirm] if flag == "--terminate" && confirm == "--confirm" => {
                terminate(&mut out, user, true)
            }
            _ => TOOL.usage(),
        };
        if out.flush().is_err() {
            std::process::exit(1);
        }
        code
    }

    fn terminate(out: &mut Out<'_>, user: &OsString, confirmed: bool) -> i32 {
        let account = CString::new(user.clone().into_vec())
            .ok()
            .and_then(|name| account_by_name(&name));
        let Some((name, uid)) = account else {
            TOOL.fail(format!("unknown user: {}", user.to_string_lossy()))
        };
        if uid == 0 || name == b"root" || user == "root" {
            TOOL.fail("refusing to terminate root processes");
        }
        emit(
            out,
            format_args!(
                "user={} uid={uid} mode={}\n",
                escape_bytes(&name),
                if confirmed { "SIGTERM" } else { "dry-run" }
            ),
        );
        walk_processes(out, uid, true, confirmed)
    }
}

#[cfg(target_os = "linux")]
fn main() {
    let args = TOOL.args();
    std::process::exit(sessions::run(args));
}

#[cfg(not(target_os = "linux"))]
fn main() {
    let _ = TOOL.args();
    TOOL.fail("supported on Linux only");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pid_names() {
        assert_eq!(pid_name(b"1"), Some(1));
        assert_eq!(pid_name(b"2147483647"), Some(2_147_483_647));
        assert_eq!(pid_name(b"2147483648"), None);
        assert_eq!(pid_name(b"0"), None);
        assert_eq!(pid_name(b"self"), None);
        assert_eq!(pid_name(b""), None);
        assert_eq!(pid_name(b"99999999999999999999999"), None);
    }

    #[test]
    fn trims_command_and_fields() {
        assert_eq!(command_text(b"bash\n"), b"bash");
        assert_eq!(command_text(b"a\rb\n"), b"a");
        assert_eq!(command_text(b""), b"");
        let field: [libc::c_char; 4] = [
            b'a' as libc::c_char,
            b'b' as libc::c_char,
            0,
            b'c' as libc::c_char,
        ];
        assert_eq!(c_field(&field), b"ab");
        assert!(!os_message(libc::EPERM).contains("os error"));
    }
}
