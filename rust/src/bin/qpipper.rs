//! Thin wrapper that runs `python3 -m pip` for one package.

use pydev::cli::Tool;
use pydev::text::escape_str;
use std::ffi::OsStr;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

const TOOL: Tool = Tool {
    name: "qpipper",
    usage: "{search|install} PACKAGE",
    about: "Run `python3 -m pip index versions -- PACKAGE` (search) or `python3 -m pip install -- PACKAGE` \
            (install). python3 is the first of /usr/bin/python3, /usr/local/bin/python3 and \
            /opt/homebrew/bin/python3 that is a regular executable not writable by group or others; PATH is \
            never searched and no shell is used. PACKAGE must be 1-512 bytes and must not start with '-'.",
};

/// Interpreters that may be run, in order of preference. PATH is never used,
/// so a directory planted earlier in PATH cannot substitute python3.
const INTERPRETERS: [&str; 3] = [
    "/usr/bin/python3",
    "/usr/local/bin/python3",
    "/opt/homebrew/bin/python3",
];

/// Whether a mode describes an executable not writable by group or others.
fn trusted_mode(mode: u32) -> bool {
    mode & 0o111 != 0 && mode & 0o022 == 0
}

/// The first allowlisted interpreter that is a regular executable file not
/// writable by group or others (symbolic links are resolved).
fn find_interpreter() -> Option<&'static str> {
    INTERPRETERS.into_iter().find(|candidate| {
        std::fs::metadata(Path::new(candidate))
            .is_ok_and(|meta| meta.is_file() && trusted_mode(meta.permissions().mode()))
    })
}

/// Longest accepted package specification in bytes.
const MAX_PACKAGE: usize = 512;

/// The pip arguments for `action`, or `None` for an unknown action.
fn pip_arguments(action: &[u8]) -> Option<&'static [&'static str]> {
    match action {
        b"search" => Some(&["-m", "pip", "index", "versions", "--"]),
        b"install" => Some(&["-m", "pip", "install", "--"]),
        _ => None,
    }
}

fn valid_package(package: &[u8]) -> bool {
    !package.is_empty() && package.len() <= MAX_PACKAGE && package.first() != Some(&b'-')
}

fn main() {
    let args = TOOL.args();
    let [action, package] = args.as_slice() else {
        TOOL.usage();
    };
    let Some(arguments) = pip_arguments(action.as_bytes()) else {
        TOOL.usage();
    };
    if !valid_package(package.as_bytes()) {
        TOOL.usage_error("invalid package specification length");
    }
    let Some(interpreter) = find_interpreter() else {
        TOOL.warn(
            "no trusted python3 interpreter found (/usr/bin, /usr/local/bin, /opt/homebrew/bin)",
        );
        std::process::exit(127);
    };
    // exec() only returns on failure; the process is replaced otherwise.
    let error = Command::new(interpreter)
        .args(arguments)
        .arg(OsStr::new(package))
        .exec();
    let _ = writeln!(
        std::io::stderr(),
        "{}: {interpreter}: {}",
        TOOL.name,
        escape_str(&error.to_string())
    );
    std::process::exit(127);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation() {
        assert!(pip_arguments(b"run").is_none());
        assert!(pip_arguments(b"Search").is_none());
        assert_eq!(
            pip_arguments(b"install"),
            Some(&["-m", "pip", "install", "--"][..])
        );
        assert!(valid_package(b"requests==2.0"));
        assert!(!valid_package(b""));
        assert!(!valid_package(b"--target=/tmp/x"));
        assert!(!valid_package(&[b'a'; 513]));
        assert!(valid_package(&[b'a'; 512]));
        assert!(INTERPRETERS.iter().all(|path| path.starts_with('/')));
        assert!(trusted_mode(0o100_755));
        assert!(!trusted_mode(0o100_775));
        assert!(!trusted_mode(0o100_757));
        assert!(!trusted_mode(0o100_644));
    }
}
