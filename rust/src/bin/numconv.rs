//! Convert one unsigned 64-bit integer between decimal, hex, octal and binary.

use pydev::cli::Tool;
use pydev::text::escape_bytes;
use std::io::{self, BufWriter, Write};
use std::os::unix::ffi::OsStrExt;

const TOOL: Tool = Tool {
    name: "numconv",
    usage: "NUMBER",
    about: "Show an unsigned 64-bit integer in decimal, hexadecimal, octal and binary. NUMBER is read like \
C strtoumax with base 0: a 0x/0X prefix means hexadecimal, a leading 0 means octal, otherwise decimal. \
Negative and overflowing values are rejected.",
};

#[derive(Debug, PartialEq, Eq)]
enum ParseError {
    Negative,
    Invalid,
}

/// Parse like `strtoumax(text, &end, 0)` with the C edition's checks: the
/// whole string must be consumed and the value must fit in 64 bits. A minus
/// sign is rejected wherever it appears (the C edition only checks the first
/// byte, so `" -1"` wraps there).
fn parse(text: &[u8]) -> Result<u64, ParseError> {
    let mut rest = text;
    while let Some((&first, tail)) = rest.split_first() {
        if matches!(first, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
            rest = tail;
        } else {
            break;
        }
    }
    match rest.first() {
        Some(b'-') => return Err(ParseError::Negative),
        Some(b'+') => rest = rest.get(1..).unwrap_or_default(),
        _ => {}
    }
    let (radix, digits) = match rest {
        [b'0', b'x' | b'X', next, ..] if next.is_ascii_hexdigit() => {
            (16, rest.get(2..).unwrap_or_default())
        }
        [b'0', ..] => (8, rest),
        _ => (10, rest),
    };
    if digits.is_empty() {
        return Err(ParseError::Invalid);
    }
    let mut value: u64 = 0;
    for &byte in digits {
        let digit = char::from(byte)
            .to_digit(radix)
            .ok_or(ParseError::Invalid)?;
        value = value
            .checked_mul(u64::from(radix))
            .and_then(|value| value.checked_add(u64::from(digit)))
            .ok_or(ParseError::Invalid)?;
    }
    Ok(value)
}

fn main() {
    let args = TOOL.args();
    if args.len() != 1 {
        TOOL.usage();
    }
    let text = args[0].as_bytes();
    let value = match parse(text) {
        Ok(value) => value,
        Err(ParseError::Negative) => {
            eprintln!("numconv: negative values are not supported");
            std::process::exit(2);
        }
        Err(ParseError::Invalid) => {
            eprintln!(
                "numconv: invalid or overflowing integer: {}",
                escape_bytes(text)
            );
            std::process::exit(2);
        }
    };
    let mut out = BufWriter::new(io::stdout().lock());
    let result = writeln!(
        out,
        "decimal: {value}\nhex:     0x{value:x}\noctal:   0{value:o}\nbinary:  {value:b}"
    )
    .and_then(|()| out.flush());
    if result.is_err() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{parse, ParseError};

    #[test]
    fn strtoumax_base_zero() {
        assert_eq!(parse(b"0xff"), Ok(255));
        assert_eq!(parse(b"0XFF"), Ok(255));
        assert_eq!(parse(b"017"), Ok(15));
        assert_eq!(parse(b"0"), Ok(0));
        assert_eq!(parse(b" +42"), Ok(42));
        assert_eq!(parse(b"18446744073709551615"), Ok(u64::MAX));
        assert_eq!(parse(b"0xffffffffffffffff"), Ok(u64::MAX));
    }

    #[test]
    fn rejects_bad_input() {
        for bad in [
            &b"18446744073709551616"[..],
            b"0x1ffffffffffffffff",
            b"",
            b" ",
            b"0x",
            b"0xg",
            b"08",
            b"12a",
            b"1 ",
            b"+",
            b"++1",
            b"\xff",
        ] {
            assert_eq!(parse(bad), Err(ParseError::Invalid), "{bad:?}");
        }
        assert_eq!(parse(b"-1"), Err(ParseError::Negative));
        assert_eq!(parse(b" -1"), Err(ParseError::Negative));
    }
}
