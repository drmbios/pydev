//! Translate Linux x86-64 syscall numbers into names and short descriptions.

use pydev::cli::{parse_range, Tool};
use pydev::text::{escape_bytes, escape_os};
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "syscallx",
    usage: "[--table LINUX_UNISTD_HEADER] NUMBER...",
    about: "Show the name and meaning of each Linux x86-64 syscall NUMBER (0-1048575). Names come from \
'#define __NR_name number' lines of a bounded unistd_64.h header (--table, or the system header when \
present) and fall back to a built-in table of the first syscalls.",
};

const MAX_SYSCALL_NAME: usize = 127;
/// Field width of the C edition's `%132s` conversion.
const SCAN_WIDTH: usize = MAX_SYSCALL_NAME + 5;
const DESCRIPTION_SIZE: usize = 256;
const MAX_NUMBER: u64 = 1_048_575;
const DEFAULT_TABLES: [&str; 2] = [
    "/usr/include/x86_64-linux-gnu/asm/unistd_64.h",
    "/usr/include/asm/unistd_64.h",
];

const X86_64_CORE: [&str; 100] = [
    "read",
    "write",
    "open",
    "close",
    "stat",
    "fstat",
    "lstat",
    "poll",
    "lseek",
    "mmap",
    "mprotect",
    "munmap",
    "brk",
    "rt_sigaction",
    "rt_sigprocmask",
    "rt_sigreturn",
    "ioctl",
    "pread64",
    "pwrite64",
    "readv",
    "writev",
    "access",
    "pipe",
    "select",
    "sched_yield",
    "mremap",
    "msync",
    "mincore",
    "madvise",
    "shmget",
    "shmat",
    "shmctl",
    "dup",
    "dup2",
    "pause",
    "nanosleep",
    "getitimer",
    "alarm",
    "setitimer",
    "getpid",
    "sendfile",
    "socket",
    "connect",
    "accept",
    "sendto",
    "recvfrom",
    "sendmsg",
    "recvmsg",
    "shutdown",
    "bind",
    "listen",
    "getsockname",
    "getpeername",
    "socketpair",
    "setsockopt",
    "getsockopt",
    "clone",
    "fork",
    "vfork",
    "execve",
    "exit",
    "wait4",
    "kill",
    "uname",
    "semget",
    "semop",
    "semctl",
    "shmdt",
    "msgget",
    "msgsnd",
    "msgrcv",
    "msgctl",
    "fcntl",
    "flock",
    "fsync",
    "fdatasync",
    "truncate",
    "ftruncate",
    "getdents",
    "getcwd",
    "chdir",
    "fchdir",
    "rename",
    "mkdir",
    "rmdir",
    "creat",
    "link",
    "unlink",
    "symlink",
    "readlink",
    "chmod",
    "fchmod",
    "chown",
    "fchown",
    "lchown",
    "umask",
    "gettimeofday",
    "getrlimit",
    "getrusage",
    "sysinfo",
];

fn architecture_name() -> &'static str {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux-x86_64"
    } else {
        "linux-x86_64-reference"
    }
}

fn curated_description(number: u64) -> Option<&'static str> {
    Some(match number {
        0 => "Read bytes from a file descriptor",
        1 => "Write bytes to a file descriptor",
        2 => "Open a file",
        3 => "Close a file descriptor",
        4 => "Get file information by path",
        5 => "Get file information by descriptor",
        7 => "Wait for activity on file descriptors",
        8 => "Move a file descriptor's read or write position",
        9 => "Map files or memory into a process",
        10 => "Change memory access protections",
        11 => "Remove a memory mapping",
        12 => "Change the process data-segment boundary",
        16 => "Control a device through a file descriptor",
        21 => "Check access permissions for a path",
        22 => "Create a one-way communication pipe",
        24 => "Yield the processor to another task",
        32 => "Duplicate a file descriptor",
        35 => "Pause execution for a specified time",
        39 => "Get the current process identifier",
        41 => "Create a network socket",
        42 => "Connect a socket to a remote address",
        43 => "Accept an incoming socket connection",
        49 => "Bind a socket to a local address",
        50 => "Listen for incoming socket connections",
        56 => "Create a process or thread",
        57 => "Create a child process",
        59 => "Replace the current process with a program",
        60 => "Terminate the current process",
        61 => "Wait for a process to change state",
        62 => "Send a signal to a process",
        63 => "Get operating-system and machine information",
        72 => "Get or change file-descriptor properties",
        74 => "Flush file data and metadata to storage",
        78 => "Read directory entries",
        79 => "Get the current working directory",
        80 => "Change the current working directory",
        82 => "Rename a filesystem entry",
        83 => "Create a directory",
        84 => "Remove an empty directory",
        87 => "Remove a filesystem name",
        89 => "Read the target of a symbolic link",
        90 => "Change file permission bits",
        92 => "Change file ownership",
        95 => "Set the process file-creation permission mask",
        _ => return None,
    })
}

/// "Linux kernel operation: " + name with underscores as spaces and the first
/// byte upper-cased, bounded to `DESCRIPTION_SIZE - 1` bytes like the C buffer.
fn generic_description(name: &[u8]) -> Vec<u8> {
    let mut output = b"Linux kernel operation: ".to_vec();
    let prefix = output.len();
    for &byte in name {
        if output.len() + 1 >= DESCRIPTION_SIZE {
            break;
        }
        let mut byte = if byte == b'_' { b' ' } else { byte };
        if output.len() == prefix {
            byte = byte.to_ascii_uppercase();
        }
        output.push(byte);
    }
    output
}

/// C `isspace` in the "C" locale.
fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

fn skip_space(text: &[u8], mut position: usize) -> usize {
    while text.get(position).is_some_and(|&byte| is_space(byte)) {
        position += 1;
    }
    position
}

/// Emulate `sscanf(text, "#define __NR_%132s %ld", name, &number) == 2`.
///
/// As in C, the whitespace directives and conversions may run past the end
/// of the current line. Returns the scanned name and number; numbers that
/// overflow are clamped (they can never equal a wanted value <= 1048575).
fn scan_define(text: &[u8]) -> Option<(&[u8], i128)> {
    if !text.starts_with(b"#define") {
        return None;
    }
    let mut position = skip_space(text, b"#define".len());
    if !text.get(position..)?.starts_with(b"__NR_") {
        return None;
    }
    position = skip_space(text, position + 5);
    let start = position;
    while position - start < SCAN_WIDTH && text.get(position).is_some_and(|&byte| !is_space(byte)) {
        position += 1;
    }
    if position == start {
        return None;
    }
    let name = text.get(start..position)?;
    position = skip_space(text, position);
    let negative = match text.get(position) {
        Some(b'-') => {
            position += 1;
            true
        }
        Some(b'+') => {
            position += 1;
            false
        }
        _ => false,
    };
    let digits_start = position;
    let mut value: i128 = 0;
    while let Some(&byte) = text.get(position).filter(|byte| byte.is_ascii_digit()) {
        value = (value * 10 + i128::from(byte - b'0')).min(i128::from(i64::MAX) + 1);
        position += 1;
    }
    if position == digits_start {
        return None;
    }
    Some((name, if negative { -value } else { value }))
}

#[derive(Debug, PartialEq, Eq)]
enum Lookup<'a> {
    Found(&'a [u8]),
    NotFound,
    TooLong,
}

/// Scan every line of the header (up to its first NUL byte, as C strings do).
fn header_lookup(table: &[u8], wanted: u64) -> Lookup<'_> {
    let table = match table.iter().position(|&byte| byte == 0) {
        Some(end) => table.get(..end).unwrap_or_default(),
        None => table,
    };
    let wanted = i128::from(wanted);
    let mut line_start = 0;
    while let Some(line) = table.get(line_start..).filter(|rest| !rest.is_empty()) {
        if let Some((name, number)) = scan_define(line) {
            if number == wanted {
                return if name.len() > MAX_SYSCALL_NAME {
                    Lookup::TooLong
                } else {
                    Lookup::Found(name)
                };
            }
        }
        match line.iter().position(|&byte| byte == b'\n') {
            Some(offset) => line_start += offset + 1,
            None => break,
        }
    }
    Lookup::NotFound
}

/// The first readable default header, like the C edition's `access(R_OK)` probe.
fn find_default_table() -> Option<&'static str> {
    DEFAULT_TABLES
        .into_iter()
        .find(|path| File::open(path).is_ok())
}

enum Outcome {
    Printed,
    Failed,
}

fn print_lookup(out: &mut impl Write, number: u64, table: Option<&[u8]>) -> io::Result<Outcome> {
    let found = match table.map(|table| header_lookup(table, number)) {
        Some(Lookup::TooLong) => {
            out.flush()?;
            TOOL.warn("syscall name exceeds internal limit");
            return Ok(Outcome::Failed);
        }
        Some(Lookup::Found(name)) => Some(name),
        Some(Lookup::NotFound) | None => None,
    };
    let core = usize::try_from(number)
        .ok()
        .and_then(|index| X86_64_CORE.get(index));
    let Some(name) = found.or_else(|| core.map(|name| name.as_bytes())) else {
        out.flush()?;
        TOOL.warn(format!(
            "syscall {number} is unknown for {}",
            architecture_name()
        ));
        return Ok(Outcome::Failed);
    };
    let description = match curated_description(number) {
        Some(text) => text.to_owned(),
        None => escape_bytes(&generic_description(name)),
    };
    writeln!(
        out,
        "{number} [{}]\n  name: {}\n  meaning: {description}",
        architecture_name(),
        escape_bytes(name)
    )?;
    Ok(Outcome::Printed)
}

fn main() {
    let args = TOOL.args();
    let (table_path, numbers): (Option<&OsStr>, &[std::ffi::OsString]) =
        if args.len() >= 2 && args[0] == "--table" {
            (Some(args[1].as_os_str()), args.get(2..).unwrap_or_default())
        } else {
            (find_default_table().map(OsStr::new), &args[..])
        };
    if numbers.is_empty() {
        TOOL.usage();
    }
    let table = table_path.map(|path| {
        pydev::input::read_default(Path::new(path))
            .unwrap_or_else(|error| TOOL.fail(format!("{}: {error}", escape_os(path))))
    });
    let mut status = 0;
    let mut out = BufWriter::new(io::stdout().lock());
    for text in numbers {
        let Some(number) = text
            .to_str()
            .and_then(|text| parse_range(text, 0, MAX_NUMBER))
        else {
            if out.flush().is_err() {
                std::process::exit(1);
            }
            TOOL.warn(format!("invalid syscall number: {}", escape_os(text)));
            status = 2;
            continue;
        };
        match print_lookup(&mut out, number, table.as_deref()) {
            Ok(Outcome::Printed) => {}
            Ok(Outcome::Failed) => {
                if status == 0 {
                    status = 1;
                }
            }
            Err(_) => std::process::exit(1),
        }
    }
    if out.flush().is_err() {
        std::process::exit(1);
    }
    std::process::exit(status);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_parsing_matches_sscanf() {
        let table = b"/* x */\n#define __NR_read 0\n#define __NR_openat2 437\n#define\t__NR_  spaced\n  12\n";
        assert_eq!(header_lookup(table, 437), Lookup::Found(b"openat2"));
        assert_eq!(header_lookup(table, 0), Lookup::Found(b"read"));
        assert_eq!(header_lookup(table, 12), Lookup::Found(b"spaced"));
        assert_eq!(header_lookup(table, 5), Lookup::NotFound);
        assert_eq!(header_lookup(b" #define __NR_x 5\n", 5), Lookup::NotFound);
        assert_eq!(
            header_lookup(b"#define __NR_x 5\0\n#define __NR_y 6\n", 6),
            Lookup::NotFound
        );
        assert_eq!(header_lookup(b"#define __NR_x -5\n", 5), Lookup::NotFound);
        assert_eq!(
            header_lookup(b"#define __NR_x 99999999999999999999999\n", 5),
            Lookup::NotFound
        );
        assert_eq!(header_lookup(b"#define __NR_x", 0), Lookup::NotFound);
        assert_eq!(header_lookup(b"", 0), Lookup::NotFound);
    }

    #[test]
    fn long_names() {
        let mut long = b"#define __NR_".to_vec();
        long.extend(std::iter::repeat(b'a').take(128));
        long.extend(b" 7\n");
        assert_eq!(header_lookup(&long, 7), Lookup::TooLong);
        let mut wide = b"#define __NR_".to_vec();
        wide.extend(std::iter::repeat(b'a').take(SCAN_WIDTH));
        wide.extend(b"437 1\n");
        assert_eq!(header_lookup(&wide, 437), Lookup::TooLong);
        assert_eq!(header_lookup(&wide, 1), Lookup::NotFound);
    }

    #[test]
    fn descriptions() {
        assert_eq!(
            generic_description(b"openat2"),
            b"Linux kernel operation: Openat2".to_vec()
        );
        assert_eq!(
            generic_description(b"io_uring_setup"),
            b"Linux kernel operation: Io uring setup".to_vec()
        );
        assert_eq!(
            generic_description(&[b'x'; 300]).len(),
            DESCRIPTION_SIZE - 1
        );
        assert_eq!(X86_64_CORE[99], "sysinfo");
    }
}
