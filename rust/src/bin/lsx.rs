//! Directory listing with octal permissions and recursive apparent sizes.

use pydev::cli::Tool;
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::io::{self, BufWriter, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};

const TOOL: Tool = Tool {
    name: "lsx",
    usage: "[-aSr] [PATH]",
    about: "List a directory (or one path) with octal permissions, entry type, and the recursive \
apparent size of each entry, without following symbolic links. -a includes hidden entries, \
-S sorts largest first, -r reverses the selected order. Recursion is bounded to 64 levels and \
1,000,000 entries per listed item; a directory listing is bounded to 100,000 entries.",
};

const MAX_SCAN_DEPTH: u32 = 64;
const MAX_SCAN_ENTRIES: usize = 1_000_000;
const MAX_LIST_ENTRIES: usize = 100_000;

#[derive(Default)]
struct ScanState {
    entries: usize,
    incomplete: bool,
}

struct Entry {
    name: Vec<u8>,
    mode: u32,
    size: u64,
    incomplete: bool,
}

#[derive(Clone, Copy, Default)]
struct Options {
    show_hidden: bool,
    sort_by_size: bool,
    reverse: bool,
}

/// Escape like the C edition: printable ASCII except backslash is kept,
/// everything else (including `\`) becomes `\xNN`.
fn safe_name(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len());
    for &byte in bytes {
        if (0x20..=0x7e).contains(&byte) && byte != b'\\' {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("\\x{byte:02x}"));
        }
    }
    output
}

/// `strerror`-style text of an I/O error, without Rust's "(os error N)" suffix.
fn error_text(error: &io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error ") {
        Some(position) if error.raw_os_error().is_some() => text[..position].to_string(),
        _ => text,
    }
}

fn report(path: &Path, error: &io::Error) {
    eprintln!(
        "{}: {}",
        safe_name(path.as_os_str().as_bytes()),
        error_text(error)
    );
}

fn apparent_size(path: &Path, meta: &Metadata, depth: u32, state: &mut ScanState) -> u64 {
    if !meta.file_type().is_dir() {
        return meta.len();
    }
    if depth >= MAX_SCAN_DEPTH || state.entries >= MAX_SCAN_ENTRIES {
        state.incomplete = true;
        return 0;
    }
    let reader = match fs::read_dir(path) {
        Ok(reader) => reader,
        Err(_) => {
            state.incomplete = true;
            return 0;
        }
    };
    let mut total: u64 = 0;
    for item in reader {
        let item = match item {
            Ok(item) => item,
            Err(_) => {
                state.incomplete = true;
                break;
            }
        };
        state.entries += 1;
        if state.entries > MAX_SCAN_ENTRIES {
            state.incomplete = true;
            break;
        }
        let child = path.join(item.file_name());
        let child_meta = match fs::symlink_metadata(&child) {
            Ok(meta) => meta,
            Err(_) => {
                state.incomplete = true;
                continue;
            }
        };
        let child_size = apparent_size(&child, &child_meta, depth + 1, state);
        total = match total.checked_add(child_size) {
            Some(sum) => sum,
            None => {
                state.incomplete = true;
                u64::MAX
            }
        };
    }
    total
}

fn type_name(meta: &Metadata) -> &'static str {
    let kind = meta.file_type();
    if kind.is_dir() {
        "DIR"
    } else if kind.is_file() {
        "FILE"
    } else if kind.is_symlink() {
        "LINK"
    } else if kind.is_char_device() {
        "CHAR"
    } else if kind.is_block_device() {
        "BLOCK"
    } else if kind.is_fifo() {
        "FIFO"
    } else if kind.is_socket() {
        "SOCKET"
    } else {
        "OTHER"
    }
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

fn format_entry(entry: &Entry, kind: &str) -> String {
    let permissions = entry.mode & 0o7777;
    let perm = if permissions > 0o777 {
        format!("{permissions:04o}")
    } else {
        format!("{permissions:03o} ")
    };
    let size = human_size(entry.size);
    format!(
        "{perm}  {kind:<6} {size:>12}{}  {}",
        if entry.incomplete { "*" } else { " " },
        safe_name(&entry.name)
    )
}

fn write_or_exit(out: &mut impl Write, line: &str) {
    if writeln!(out, "{line}").is_err() {
        std::process::exit(1);
    }
}

fn header(out: &mut impl Write) {
    write_or_exit(out, "PERM  TYPE           SIZE   NAME");
    write_or_exit(out, "----  ------ ------------   ----");
}

fn finish(mut out: BufWriter<io::StdoutLock<'_>>) {
    if out.flush().is_err() {
        std::process::exit(1);
    }
}

fn list_directory(path: &Path, options: Options) -> i32 {
    let reader = match fs::read_dir(path) {
        Ok(reader) => reader,
        Err(error) => {
            report(path, &error);
            return 1;
        }
    };
    let mut status = 0;
    let mut entries: Vec<(Entry, &'static str)> = Vec::new();
    for item in reader {
        let item = match item {
            Ok(item) => item,
            Err(error) => {
                report(path, &error);
                status = 1;
                break;
            }
        };
        let name = item.file_name();
        let bytes = name.as_bytes();
        if !options.show_hidden && bytes.first() == Some(&b'.') {
            continue;
        }
        if entries.len() == MAX_LIST_ENTRIES {
            eprintln!("lsx: directory exceeds {MAX_LIST_ENTRIES}-entry listing limit");
            status = 1;
            break;
        }
        let full_path: PathBuf = path.join(&name);
        let meta = match fs::symlink_metadata(&full_path) {
            Ok(meta) => meta,
            Err(error) => {
                report(&full_path, &error);
                status = 1;
                continue;
            }
        };
        let mut state = ScanState::default();
        let size = apparent_size(&full_path, &meta, 0, &mut state);
        entries.push((
            Entry {
                name: bytes.to_vec(),
                mode: meta.permissions().mode(),
                size,
                incomplete: state.incomplete,
            },
            type_name(&meta),
        ));
    }
    entries.sort_by(|(left, _), (right, _)| {
        let order = if options.sort_by_size && left.size != right.size {
            right.size.cmp(&left.size)
        } else {
            left.name.cmp(&right.name)
        };
        if options.reverse {
            order.reverse()
        } else {
            order
        }
    });
    let mut out = BufWriter::new(io::stdout().lock());
    header(&mut out);
    for (entry, kind) in &entries {
        write_or_exit(&mut out, &format_entry(entry, kind));
    }
    finish(out);
    if status != 0 {
        eprintln!("* Some sizes may be incomplete due to limits or read errors.");
    }
    status
}

fn list_path(path: &Path, meta: &Metadata) -> i32 {
    let bytes = path.as_os_str().as_bytes();
    let name = match bytes.iter().rposition(|&byte| byte == b'/') {
        Some(position) if position + 1 < bytes.len() => &bytes[position + 1..],
        _ => bytes,
    };
    let mut state = ScanState::default();
    let size = apparent_size(path, meta, 0, &mut state);
    let entry = Entry {
        name: name.to_vec(),
        mode: meta.permissions().mode(),
        size,
        incomplete: state.incomplete,
    };
    let mut out = BufWriter::new(io::stdout().lock());
    header(&mut out);
    write_or_exit(&mut out, &format_entry(&entry, type_name(meta)));
    finish(out);
    i32::from(state.incomplete)
}

/// getopt-style parsing of `-aSrh` clusters, with `--` ending options and
/// operands accepted in any position (as glibc's permuting getopt does).
fn parse_options(args: &[std::ffi::OsString]) -> (Options, Vec<&OsStr>) {
    let mut options = Options::default();
    let mut operands = Vec::new();
    let mut only_operands = false;
    for arg in args {
        let bytes = arg.as_bytes();
        if only_operands || bytes.len() < 2 || bytes[0] != b'-' {
            operands.push(arg.as_os_str());
            continue;
        }
        if bytes == b"--" {
            only_operands = true;
            continue;
        }
        for &flag in &bytes[1..] {
            match flag {
                b'a' => options.show_hidden = true,
                b'S' => options.sort_by_size = true,
                b'r' => options.reverse = true,
                b'h' => {
                    TOOL.print_help();
                    std::process::exit(0);
                }
                other => TOOL.usage_error(format!("invalid option -- '{}'", safe_name(&[other]))),
            }
        }
    }
    (options, operands)
}

fn main() {
    let args = TOOL.args();
    let (options, operands) = parse_options(&args);
    if operands.len() > 1 {
        TOOL.usage();
    }
    let path = Path::new(operands.first().copied().unwrap_or_else(|| OsStr::new(".")));
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) => {
            report(path, &error);
            std::process::exit(1);
        }
    };
    let status = if meta.file_type().is_dir() {
        list_directory(path, options)
    } else {
        list_path(path, &meta)
    };
    std::process::exit(status);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_match_c_format() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.00 KB");
        assert_eq!(human_size(1_048_576), "1.00 MB");
        assert_eq!(human_size(u64::MAX), "16384.00 PB");
    }

    #[test]
    fn names_are_escaped() {
        assert_eq!(safe_name(b"a\x1bb\\c\xff"), "a\\x1bb\\x5cc\\xff");
    }

    #[test]
    fn permission_column() {
        let entry = Entry {
            name: b"x".to_vec(),
            mode: 0o4755,
            size: 1,
            incomplete: true,
        };
        assert_eq!(
            format_entry(&entry, "FILE"),
            "4755  FILE            1 B*  x"
        );
        let entry = Entry {
            name: b"y".to_vec(),
            mode: 0o700,
            size: 1024,
            incomplete: false,
        };
        assert_eq!(format_entry(&entry, "DIR"), "700   DIR         1.00 KB   y");
    }
}
