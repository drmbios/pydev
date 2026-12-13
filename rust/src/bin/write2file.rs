//! Write a command-line text argument to a file without following symlinks.

use pydev::cli::Tool;
use pydev::text::escape_os;
use std::fs::OpenOptions;
use std::io::{self, BufWriter, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;

const TOOL: Tool = Tool {
    name: "write2file",
    usage: "FILE TEXT",
    about: "Create or truncate FILE and write TEXT (at most 1 MiB) to it, without a trailing newline. A symbolic \
            link in the final path component is refused. New files get mode 0666 minus the umask.",
};

/// Largest accepted TEXT argument (`MAX_TEXT_SIZE`).
const MAX_TEXT_SIZE: usize = 1024 * 1024;

fn main() {
    let args = TOOL.args();
    if args.len() != 2 {
        TOOL.usage();
    }
    let (path, text) = (&args[0], args[1].as_bytes());
    if text.len() > MAX_TEXT_SIZE {
        TOOL.usage_error("text exceeds 1 MiB limit");
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o666)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .unwrap_or_else(|error| {
            if error.raw_os_error() == Some(libc::ELOOP) {
                TOOL.fail(format!(
                    "{}: refusing to follow a symbolic link",
                    escape_os(path)
                ));
            }
            TOOL.fail(format!("{}: {error}", escape_os(path)))
        });
    let written = file.write_all(text).and_then(|()| file.flush());
    // Report close(2) errors like the C edition (e.g. NFS write-back failures).
    let closed = {
        use std::os::fd::IntoRawFd;
        let descriptor = file.into_raw_fd();
        // SAFETY: `descriptor` was just released by `into_raw_fd`, so it is a
        // valid open descriptor owned by nobody else and is closed exactly once.
        let status = unsafe { libc::close(descriptor) };
        if status == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    };
    if let Err(error) = written.and(closed) {
        TOOL.fail(format!("{}: write failed: {error}", escape_os(path)));
    }
    let mut out = BufWriter::new(io::stdout().lock());
    if writeln!(out, "saved {} bytes to {}", text.len(), escape_os(path)).is_err()
        || out.flush().is_err()
    {
        std::process::exit(1);
    }
}
