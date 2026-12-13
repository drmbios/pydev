//! Uniform argument handling and exit codes.

use std::ffi::OsString;
use std::fmt::Display;
use std::io::Write;
use std::process;

/// Static description of one tool.
#[derive(Clone, Copy, Debug)]
pub struct Tool {
    /// Command name, e.g. `"hexview"`.
    pub name: &'static str,
    /// Usage synopsis without the command name, e.g. `"FILE [MAX_BYTES]"`.
    pub usage: &'static str,
    /// One-paragraph description printed by `--help`.
    pub about: &'static str,
}

impl Tool {
    /// Collect arguments after handling `--help` and `--version`.
    ///
    /// The standard flags are honoured only as the first argument so that
    /// they cannot collide with data operands placed after `--`.
    pub fn args(&self) -> Vec<OsString> {
        let args: Vec<OsString> = std::env::args_os().skip(1).collect();
        if let Some(first) = args.first().and_then(|value| value.to_str()) {
            match first {
                "-h" | "--help" => {
                    self.print_help();
                    process::exit(0);
                }
                "-V" | "--version" => {
                    println!("{} (pydev rust) {}", self.name, crate::VERSION);
                    process::exit(0);
                }
                _ => {}
            }
        }
        args
    }

    /// Collect arguments as UTF-8 strings, rejecting anything else as a usage error.
    pub fn string_args(&self) -> Vec<String> {
        self.args()
            .into_iter()
            .map(|value| {
                value
                    .into_string()
                    .unwrap_or_else(|_| self.usage_error("arguments must be valid UTF-8"))
            })
            .collect()
    }

    /// Print the help text to stdout.
    pub fn print_help(&self) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "usage: {} {}", self.name, self.usage);
        let _ = writeln!(out);
        let _ = writeln!(out, "{}", self.about);
        let _ = writeln!(out);
        let _ = writeln!(out, "  -h, --help     show this help and exit");
        let _ = writeln!(out, "  -V, --version  show the version and exit");
    }

    /// Report a usage error and exit with status 2.
    pub fn usage_error(&self, message: impl Display) -> ! {
        eprintln!(
            "{}: {}",
            self.name,
            crate::text::escape_str(&message.to_string())
        );
        eprintln!("usage: {} {}", self.name, self.usage);
        eprintln!("Try '{} --help' for more information.", self.name);
        process::exit(2);
    }

    /// Report the bare usage line (no arguments supplied) and exit with status 2.
    pub fn usage(&self) -> ! {
        eprintln!("usage: {} {}", self.name, self.usage);
        process::exit(2);
    }

    /// Report a runtime failure and exit with status 1.
    pub fn fail(&self, message: impl Display) -> ! {
        eprintln!(
            "{}: {}",
            self.name,
            crate::text::escape_str(&message.to_string())
        );
        process::exit(1);
    }

    /// Print a non-fatal warning to stderr.
    pub fn warn(&self, message: impl Display) {
        eprintln!(
            "{}: {}",
            self.name,
            crate::text::escape_str(&message.to_string())
        );
    }
}

/// Parse an unsigned decimal integer within an inclusive range.
///
/// Only ASCII digits are accepted (no sign, whitespace, or prefix).
pub fn parse_range(text: &str, minimum: u64, maximum: u64) -> Option<u64> {
    if text.is_empty() || text.len() > 20 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value: u64 = text.parse().ok()?;
    (minimum..=maximum).contains(&value).then_some(value)
}
