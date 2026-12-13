//! Shell-free, bounded invocation of an allowlisted OpenSSL installation
//! (port of `c/pqcommon.c`).
//!
//! * The executable is `/usr/bin/openssl` unless `PYDEV_OPENSSL` names one of
//!   the four documented installations exactly; there is no `PATH` lookup and
//!   no other override.
//! * The child gets no shell, `OPENSSL_CONF=/dev/null`, no
//!   `OPENSSL_MODULES`/`OPENSSL_ENGINES`, stdin from `/dev/null` or a given
//!   file, stderr discarded, its own process group and a 5-second CPU limit.
//! * Output is capped at [`OUTPUT_LIMIT`] bytes and the whole run at a
//!   10-second wall-clock deadline, after which the process group is killed
//!   and the child reaped.
//! * Captured output is cleared when dropped (best effort, like the C edition).
//!
//! There is deliberately no classical fallback: callers fail when OpenSSL
//! lacks the requested post-quantum algorithm.

use std::ffi::{CStr, CString, OsStr};
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// Output ceiling per invocation (`PQ_OUTPUT`).
pub const OUTPUT_LIMIT: usize = 65_536;
/// Supported post-quantum algorithms (`pq_algorithm`).
pub const ALGORITHMS: [&str; 4] = ["ML-KEM-768", "ML-KEM-1024", "ML-DSA-65", "ML-DSA-87"];
/// Default executable.
pub const DEFAULT_OPENSSL: &str = "/usr/bin/openssl";
/// Every executable `PYDEV_OPENSSL` may select.
pub const ALLOWED_OPENSSL: [&str; 4] = [
    "/usr/bin/openssl",
    "/usr/local/bin/openssl",
    "/opt/homebrew/opt/openssl@3/bin/openssl",
    "/usr/local/opt/openssl@3/bin/openssl",
];
const DEADLINE: Duration = Duration::from_secs(10);
const CPU_SECONDS: libc::rlim_t = 5;
const POLL_MS: libc::c_int = 50;
const IDLE: Duration = Duration::from_millis(50);

/// Whether `name` is one of [`ALGORITHMS`].
pub fn is_algorithm(name: &str) -> bool {
    ALGORITHMS.contains(&name)
}

/// Failure of an OpenSSL invocation. Messages match the C edition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PqError {
    /// `PYDEV_OPENSSL` names something outside the allowlist.
    Backend,
    /// Spawn failure, non-zero exit, timeout, or output budget exceeded.
    Failed,
}

impl fmt::Display for PqError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Backend => {
                "PYDEV_OPENSSL must select a documented allowlisted OpenSSL installation"
            }
            Self::Failed => {
                "OpenSSL operation failed, unavailable, timed out, or exceeded output budget"
            }
        })
    }
}

impl std::error::Error for PqError {}

/// Select the executable from an optional `PYDEV_OPENSSL` value.
pub fn select_backend(requested: Option<&OsStr>) -> Result<&'static str, PqError> {
    match requested {
        None => Ok(DEFAULT_OPENSSL),
        Some(value) => ALLOWED_OPENSSL
            .iter()
            .copied()
            .find(|path| path.as_bytes() == value.as_bytes())
            .ok_or(PqError::Backend),
    }
}

/// The executable selected by the environment.
pub fn backend() -> Result<&'static str, PqError> {
    select_backend(std::env::var_os("PYDEV_OPENSSL").as_deref())
}

/// Overwrite a buffer with zeros in a way the optimiser should not elide.
pub fn clear(buffer: &mut [u8]) {
    buffer.fill(0);
    std::hint::black_box(&mut *buffer);
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// Captured child output, preallocated so it is never reallocated (which
/// would leave uncleared copies) and cleared on drop.
pub struct Secret(Vec<u8>);

impl Secret {
    fn new() -> Self {
        Self(Vec::with_capacity(OUTPUT_LIMIT))
    }

    /// The captured bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Number of captured bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether nothing was captured.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        // Only the initialised prefix was ever written: the buffer is never
        // reallocated because `collect` refuses to grow it past its capacity.
        clear(&mut self.0);
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Secret({} bytes)", self.0.len())
    }
}

fn kill_group(child: &Child) {
    if let Ok(pid) = libc::pid_t::try_from(child.id()) {
        // SAFETY: plain kill(2) calls on the child's process group and PID; the
        // child has not been reaped yet, so the PID cannot have been reused.
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
            libc::kill(pid, libc::SIGKILL);
        }
    }
}

/// Poll `fd` for readability for at most [`POLL_MS`].
fn poll_readable(fd: libc::c_int) -> io::Result<bool> {
    let mut entry = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `entry` is a valid, exclusively borrowed pollfd array of length 1.
    let polled = unsafe { libc::poll(&mut entry, 1, POLL_MS) };
    if polled < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(polled > 0 && entry.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0)
}

/// Run OpenSSL with `args` (without the program name), stdin from `input`
/// or `/dev/null`, and return its stdout if it exits with status 0 within
/// the deadline and output budget.
pub fn run(args: &[&str], input: Option<&File>) -> Result<Secret, PqError> {
    let exe = backend()?;
    run_with(exe, args, input)
}

fn run_with(exe: &str, args: &[&str], input: Option<&File>) -> Result<Secret, PqError> {
    let start = Instant::now();
    let stdin = match input {
        Some(file) => Stdio::from(file.try_clone().map_err(|_| PqError::Failed)?),
        None => Stdio::null(),
    };
    let limit = libc::rlimit {
        rlim_cur: CPU_SECONDS,
        rlim_max: CPU_SECONDS,
    };
    let mut command = Command::new(exe);
    command
        .arg0("openssl")
        .args(args)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("OPENSSL_CONF", "/dev/null")
        .env_remove("OPENSSL_MODULES")
        .env_remove("OPENSSL_ENGINES")
        .process_group(0);
    // SAFETY: the hook runs in the forked child before exec and only calls
    // setrlimit(2), which is async-signal-safe; it touches no parent state
    // and does not allocate.
    unsafe {
        command.pre_exec(move || {
            if libc::setrlimit(libc::RLIMIT_CPU, &limit) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn().map_err(|_| PqError::Failed)?;
    let mut output = Secret::new();
    let outcome = collect(&mut child, &mut output, start);
    let (eof, done) = match outcome {
        Collected::Finished(status) => {
            return if status.success() {
                Ok(output)
            } else {
                Err(PqError::Failed)
            };
        }
        Collected::Aborted { eof, done } => (eof, done),
    };
    if !done || !eof {
        kill_group(&child);
    }
    if !done {
        let _ = child.wait();
    }
    Err(PqError::Failed)
}

enum Collected {
    Finished(ExitStatus),
    Aborted { eof: bool, done: bool },
}

/// Drain the child's stdout into `output`, then reap it. The child is left
/// unreaped until its pipe reaches end-of-file, which keeps its PID (and
/// process group) reserved if a descendant still holds the pipe open.
fn collect(child: &mut Child, output: &mut Secret, start: Instant) -> Collected {
    let Some(mut stdout) = child.stdout.take() else {
        return Collected::Aborted {
            eof: false,
            done: false,
        };
    };
    let mut chunk = [0u8; 4096];
    let mut eof = false;
    let mut status = None;
    let result = loop {
        if eof {
            if let Some(status) = status {
                break Collected::Finished(status);
            }
        }
        if start.elapsed() >= DEADLINE {
            break Collected::Aborted {
                eof,
                done: status.is_some(),
            };
        }
        if !eof {
            match poll_readable(stdout.as_raw_fd()) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break Collected::Aborted { eof, done: false },
                Ok(false) => {}
                Ok(true) => match stdout.read(&mut chunk) {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break Collected::Aborted { eof, done: false },
                    Ok(0) => eof = true,
                    Ok(count) => {
                        let fresh = chunk.get(..count).unwrap_or(&[]);
                        if fresh.len() > OUTPUT_LIMIT.saturating_sub(output.0.len()) {
                            clear(&mut chunk);
                            break Collected::Aborted { eof, done: false };
                        }
                        output.0.extend_from_slice(fresh);
                        clear(&mut chunk);
                    }
                },
            }
        } else {
            std::thread::sleep(IDLE);
        }
        if eof && status.is_none() {
            match child.try_wait() {
                Ok(Some(exit)) => status = Some(exit),
                Ok(None) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break Collected::Aborted { eof, done: false },
            }
        }
    };
    clear(&mut chunk);
    result
}

fn openat(
    directory: &File,
    name: &CStr,
    flags: libc::c_int,
    mode: libc::c_uint,
) -> io::Result<File> {
    // SAFETY: `name` is a valid NUL-terminated string and the directory
    // descriptor stays open for the duration of the call.
    let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags, mode) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just returned by openat and is owned by nothing else.
    Ok(unsafe { File::from_raw_fd(fd) })
}

/// A single path component as a C string (no NUL, no slash, not `.`/`..`).
fn c_name(name: &str) -> io::Result<CString> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid file name",
        ));
    }
    CString::new(name).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid file name"))
}

/// Close a file and report the close(2) result, which `Drop` discards.
fn close_checked(file: File) -> io::Result<()> {
    let fd = file.into_raw_fd();
    // SAFETY: `fd` was released from its owning `File` above and is closed once.
    if unsafe { libc::close(fd) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Create `name` inside `directory` (no overwrite, no symlink, mode 0600),
/// write all of `data`, fsync and close it.
pub fn save(directory: &File, name: &str, data: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let mut file = openat(directory, &c_name(name)?, flags, 0o600)?;
    file.write_all(data)?;
    file.sync_all()?;
    close_checked(file)
}

/// Open an existing regular file inside `directory` for reading without
/// following a symbolic link or blocking, and check it is at most
/// [`OUTPUT_LIMIT`] bytes.
pub fn open_bounded(directory: &File, name: &str) -> io::Result<File> {
    let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
    let file = openat(directory, &c_name(name)?, flags, 0)?;
    let meta = file.metadata()?;
    if !meta.file_type().is_file() || meta.len() > OUTPUT_LIMIT as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "key must be a bounded regular file",
        ));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn backend_allowlist() {
        assert_eq!(select_backend(None), Ok("/usr/bin/openssl"));
        for path in ALLOWED_OPENSSL {
            assert_eq!(select_backend(Some(OsStr::new(path))), Ok(path));
        }
        for bad in [
            "",
            "openssl",
            "relative",
            "/nonexistent/openssl",
            "/usr/bin/openssl ",
            "/usr/bin/../bin/openssl",
        ] {
            assert_eq!(select_backend(Some(OsStr::new(bad))), Err(PqError::Backend));
        }
        let invalid = OsString::from(OsStr::from_bytes(b"/usr/bin/openssl\xff"));
        assert_eq!(select_backend(Some(&invalid)), Err(PqError::Backend));
    }

    #[test]
    fn algorithms() {
        assert!(is_algorithm("ML-KEM-768") && is_algorithm("ML-DSA-87"));
        assert!(!is_algorithm("RSA") && !is_algorithm("ml-kem-768") && !is_algorithm(""));
    }

    #[test]
    fn runner_limits() {
        // Missing executable, non-zero exit, output budget and success.
        assert_eq!(
            run_with("/nonexistent/openssl", &[], None).unwrap_err(),
            PqError::Failed
        );
        if std::path::Path::new("/bin/false").exists() {
            assert_eq!(
                run_with("/bin/false", &[], None).unwrap_err(),
                PqError::Failed
            );
        }
        if std::path::Path::new("/usr/bin/head").exists() {
            let ok = run_with("/usr/bin/head", &["-c", "65536", "/dev/zero"], None).unwrap();
            assert_eq!(ok.len(), OUTPUT_LIMIT);
            let flood = run_with("/usr/bin/head", &["-c", "65537", "/dev/zero"], None);
            assert_eq!(flood.unwrap_err(), PqError::Failed);
        }
    }
}
