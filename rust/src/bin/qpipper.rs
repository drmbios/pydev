//! Thin wrapper that runs `python3 -m pip` for one package.

use pydev::cli::Tool;
use pydev::text::escape_str;
use std::ffi::OsStr;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::process::Command;

const TOOL: Tool = Tool {
    name: "qpipper",
    usage: "{search|install} PACKAGE",
    about: "Run `python3 -m pip index versions -- PACKAGE` (search) or `python3 -m pip install -- PACKAGE` \
            (install). python3 is looked up in PATH and executed directly, without a shell. PACKAGE must be 1-512 \
            bytes and must not start with '-'.",
};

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
    // exec() only returns on failure; the process is replaced otherwise.
    let error = Command::new("python3")
        .args(arguments)
        .arg(OsStr::new(package))
        .exec();
    let _ = writeln!(
        std::io::stderr(),
        "{}: python3: {}",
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
    }
}
