//! Find hard links to a file without following symbolic links.

use pydev::cli::Tool;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufWriter, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const TOOL: Tool = Tool {
    name: "linkscan",
    usage: "FILE [SEARCH_ROOT]",
    about:
        "Print every path under SEARCH_ROOT (default: the current directory) that is a hard link \
to the same inode as FILE. Symbolic links are never followed; recursion is bounded to 128 levels \
and 1,000,000 inspected entries. Non-printable bytes in paths are shown as '?'. Exits 0 when at \
least one match was found and 1 otherwise.",
};

const MAX_DEPTH: u32 = 128;
const MAX_ENTRIES: u64 = 1_000_000;
const PATH_CAPACITY: usize = 4096;

struct Target {
    device: u64,
    inode: u64,
    visited: u64,
    matches: u64,
}

/// `strerror`-style text for an errno value.
fn errno_text(code: i32) -> String {
    let text = io::Error::from_raw_os_error(code).to_string();
    match text.rfind(" (os error ") {
        Some(position) => text[..position].to_string(),
        None => text,
    }
}

fn error_text(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(code) => errno_text(code),
        None => error.to_string(),
    }
}

fn tolerated(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::EACCES) | Some(libc::ENOENT)
    )
}

fn errno_of(error: &io::Error) -> i32 {
    error.raw_os_error().unwrap_or(libc::EIO)
}

fn scan(path: &[u8], target: &mut Target, depth: u32, out: &mut impl Write) -> Result<(), i32> {
    let visited = target.visited;
    target.visited = visited.saturating_add(1);
    if visited >= MAX_ENTRIES {
        eprintln!("linkscan: entry limit reached");
        return Err(libc::EOVERFLOW);
    }
    let fs_path = Path::new(std::ffi::OsStr::from_bytes(path));
    let info = match fs::symlink_metadata(fs_path) {
        Ok(info) => info,
        Err(error) if tolerated(&error) => return Ok(()),
        Err(error) => return Err(errno_of(&error)),
    };
    if info.dev() == target.device && info.ino() == target.inode {
        if writeln!(out, "{}", pydev::text::question_marks(path)).is_err() {
            std::process::exit(1);
        }
        target.matches += 1;
    }
    if !info.file_type().is_dir() || depth >= MAX_DEPTH {
        return Ok(());
    }
    let reader = match fs::read_dir(fs_path) {
        Ok(reader) => reader,
        Err(error) if tolerated(&error) => return Ok(()),
        Err(error) => return Err(errno_of(&error)),
    };
    // A read error ends the listing, as readdir() returning NULL does in C.
    for entry in reader.map_while(Result::ok) {
        let name = entry.file_name();
        let mut child = Vec::with_capacity(path.len() + 1 + name.len());
        child.extend_from_slice(path);
        child.push(b'/');
        child.extend_from_slice(name.as_bytes());
        if child.len() >= PATH_CAPACITY {
            eprintln!("linkscan: path too long");
            continue;
        }
        scan(&child, target, depth + 1, out)?;
    }
    Ok(())
}

fn main() {
    let args = TOOL.args();
    if args.is_empty() || args.len() > 2 {
        TOOL.usage();
    }
    let root: OsString = args.get(1).cloned().unwrap_or_else(|| OsString::from("."));
    let info = fs::symlink_metadata(Path::new(&args[0])).unwrap_or_else(|error| {
        TOOL.fail(format!(
            "{}: {}",
            pydev::text::escape_os(&args[0]),
            error_text(&error)
        ))
    });
    let mut target = Target {
        device: info.dev(),
        inode: info.ino(),
        visited: 0,
        matches: 0,
    };
    let mut out = BufWriter::new(io::stdout().lock());
    let result = scan(&root.into_vec(), &mut target, 0, &mut out);
    if out.flush().is_err() {
        std::process::exit(1);
    }
    drop(out);
    if let Err(code) = result {
        TOOL.fail(format!("scan failed: {}", errno_text(code)));
    }
    eprintln!(
        "linkscan: {} match(es), {} entries inspected",
        target.matches, target.visited
    );
    std::process::exit(if target.matches > 0 { 0 } else { 1 });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errno_text_has_no_suffix() {
        assert!(!errno_text(libc::ENOENT).contains("os error"));
    }
}
