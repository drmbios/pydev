//! Terminal-safe rendering of untrusted text.

use std::fmt::Write;

/// Render bytes so that no control character, escape sequence, or invalid
/// UTF-8 reaches the terminal. Printable ASCII is kept; a backslash becomes
/// `\\`; everything else becomes `\xNN`.
pub fn escape_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7e => out.push(char::from(byte)),
            _ => {
                let _ = write!(out, "\\x{byte:02x}");
            }
        }
    }
    out
}

/// [`escape_bytes`] for an already-decoded string.
pub fn escape_str(text: &str) -> String {
    escape_bytes(text.as_bytes())
}

/// Escape a path or OS string.
pub fn escape_os(value: &std::ffi::OsStr) -> String {
    use std::os::unix::ffi::OsStrExt;
    escape_bytes(value.as_bytes())
}

/// Replace every non-printable ASCII byte with `?` (the convention used by the
/// C editions for single-line log views such as `syswatch --sar`).
pub fn question_marks(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&byte| {
            if (0x20..=0x7e).contains(&byte) {
                char::from(byte)
            } else {
                '?'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_control_and_backslash() {
        assert_eq!(escape_bytes(b"a\x1b[2J\\b\xff"), "a\\x1b[2J\\\\b\\xff");
        assert_eq!(question_marks(b"\x01ok"), "?ok");
    }
}
