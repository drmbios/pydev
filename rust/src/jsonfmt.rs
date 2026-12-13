//! Bounded JSON validation and pretty-printing (owned by readjson/rdr2dot0).
//!
//! Port of `c/jsonfmt.c`: a recursive-descent validator limited to
//! [`MAX_DEPTH`] nesting levels, followed by a re-scan of the validated text
//! that either copies it verbatim (compact) or re-indents it with two spaces
//! per level (pretty). Formatted output is capped at [`MAX_OUTPUT`] bytes; the
//! size is computed in a dry run before anything is written.
//!
//! Differences from the C edition, both on the safe side:
//!
//! * the document must be valid UTF-8 (RFC 8259 section 8.1), so arbitrary
//!   binary data never reaches the terminal;
//! * DEL and the C1 control characters (U+0080..U+009F) inside strings are
//!   written as the equivalent `\u00XX` JSON escapes, because terminals act on
//!   them. The output is the same JSON value.

use std::fmt;
use std::io::{self, Write};

/// Maximum nesting depth of arrays and objects (`MAX_JSON_DEPTH`).
pub const MAX_DEPTH: u32 = 128;

/// Maximum size of the formatted output in bytes (`MAX_JSON_OUTPUT`).
pub const MAX_OUTPUT: u64 = 64 * 1024 * 1024;

/// Why a document was rejected or could not be written.
#[derive(Debug)]
pub enum Error {
    /// Syntax error; the byte offset where parsing stopped.
    Syntax(usize),
    /// More than [`MAX_DEPTH`] levels of nesting.
    Nesting,
    /// The document is not valid UTF-8; offset of the first invalid byte.
    Utf8(usize),
    /// The formatted output would exceed [`MAX_OUTPUT`] bytes.
    OutputLimit,
    /// Writing the output failed.
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Syntax(position) => {
                write!(formatter, "invalid JSON syntax near byte {position}")
            }
            Error::Nesting => write!(formatter, "JSON nesting limit exceeded"),
            Error::Utf8(position) => {
                write!(formatter, "invalid UTF-8 in JSON near byte {position}")
            }
            Error::OutputLimit => write!(
                formatter,
                "formatted output exceeds {MAX_OUTPUT}-byte limit"
            ),
            Error::Io(error) => write!(formatter, "stdout: {error}"),
        }
    }
}

impl std::error::Error for Error {}

/// Internal parse failure: plain syntax error or nesting limit.
enum Fail {
    Syntax,
    Nesting,
}

struct Parser<'a> {
    text: &'a [u8],
    position: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.position).copied()
    }

    /// Consume and return the next byte.
    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.position += 1;
        Some(byte)
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.position += 1;
        }
    }

    fn skip_digits(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.position += 1;
        }
    }

    fn string(&mut self) -> Result<(), Fail> {
        if self.bump() != Some(b'"') {
            return Err(Fail::Syntax);
        }
        while let Some(byte) = self.bump() {
            match byte {
                b'"' => return Ok(()),
                0x00..=0x1f => return Err(Fail::Syntax),
                b'\\' => match self.bump() {
                    Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {}
                    Some(b'u') => {
                        if self.text.len() - self.position < 4 {
                            return Err(Fail::Syntax);
                        }
                        for _ in 0..4 {
                            if !self.bump().is_some_and(|digit| digit.is_ascii_hexdigit()) {
                                return Err(Fail::Syntax);
                            }
                        }
                    }
                    _ => return Err(Fail::Syntax),
                },
                _ => {}
            }
        }
        Err(Fail::Syntax)
    }

    fn number(&mut self) -> Result<(), Fail> {
        if self.peek() == Some(b'-') {
            self.position += 1;
        }
        match self.peek() {
            Some(b'0') => self.position += 1,
            Some(b'1'..=b'9') => self.skip_digits(),
            _ => return Err(Fail::Syntax),
        }
        if self.peek() == Some(b'.') {
            self.position += 1;
            if !self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                return Err(Fail::Syntax);
            }
            self.skip_digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            if !self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                return Err(Fail::Syntax);
            }
            self.skip_digits();
        }
        Ok(())
    }

    fn compound(&mut self, depth: u32, closing: u8, object: bool) -> Result<(), Fail> {
        if depth >= MAX_DEPTH {
            return Err(Fail::Nesting);
        }
        self.position += 1;
        self.skip_space();
        if self.peek() == Some(closing) {
            self.position += 1;
            return Ok(());
        }
        loop {
            if object {
                self.string()?;
                self.skip_space();
                if self.bump() != Some(b':') {
                    return Err(Fail::Syntax);
                }
                self.skip_space();
            }
            self.value(depth + 1)?;
            self.skip_space();
            match self.bump() {
                Some(byte) if byte == closing => return Ok(()),
                Some(b',') => self.skip_space(),
                _ => return Err(Fail::Syntax),
            }
        }
    }

    fn literal(&mut self, word: &[u8]) -> Result<(), Fail> {
        let rest = self.text.get(self.position..).unwrap_or_default();
        if rest.starts_with(word) {
            self.position += word.len();
            Ok(())
        } else {
            Err(Fail::Syntax)
        }
    }

    fn value(&mut self, depth: u32) -> Result<(), Fail> {
        self.skip_space();
        match self.peek() {
            None => Err(Fail::Syntax),
            Some(b'"') => self.string(),
            Some(b'{') => self.compound(depth, b'}', true),
            Some(b'[') => self.compound(depth, b']', false),
            Some(b't') => self.literal(b"true"),
            Some(b'f') => self.literal(b"false"),
            Some(b'n') => self.literal(b"null"),
            Some(_) => self.number(),
        }
    }
}

/// Check that `text` holds exactly one JSON value (surrounding whitespace
/// allowed), nested at most [`MAX_DEPTH`] levels, encoded as UTF-8.
pub fn validate(text: &[u8]) -> Result<(), Error> {
    let mut parser = Parser { text, position: 0 };
    let result = parser.value(0);
    parser.skip_space();
    match result {
        Err(Fail::Nesting) => return Err(Error::Nesting),
        Err(Fail::Syntax) => return Err(Error::Syntax(parser.position)),
        Ok(()) if parser.position != text.len() => return Err(Error::Syntax(parser.position)),
        Ok(()) => {}
    }
    std::str::from_utf8(text).map_err(|error| Error::Utf8(error.valid_up_to()))?;
    Ok(())
}

/// Byte sink that counts every byte against [`MAX_OUTPUT`] and optionally
/// forwards it to a writer (the C edition's `emit_character`).
struct Emitter<'a> {
    output: Option<&'a mut dyn Write>,
    count: u64,
}

impl Emitter<'_> {
    fn bytes(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let len = bytes.len() as u64;
        if len > MAX_OUTPUT - self.count {
            return Err(Error::OutputLimit);
        }
        self.count += len;
        if let Some(output) = self.output.as_mut() {
            output.write_all(bytes).map_err(Error::Io)?;
        }
        Ok(())
    }

    fn byte(&mut self, byte: u8) -> Result<(), Error> {
        self.bytes(&[byte])
    }

    fn newline_indent(&mut self, depth: u32) -> Result<(), Error> {
        self.byte(b'\n')?;
        for _ in 0..depth {
            self.bytes(b"  ")?;
        }
        Ok(())
    }
}

/// C `isspace` in the "C" locale.
fn is_c_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Copy the byte at `index` of a string literal, rewriting terminal control
/// characters as JSON escapes. Returns how many input bytes were consumed.
fn emit_string_byte(text: &[u8], index: usize, emitter: &mut Emitter<'_>) -> Result<usize, Error> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let byte = text.get(index).copied().unwrap_or_default();
    if byte == 0x7f {
        emitter.bytes(b"\\u007f")?;
        return Ok(1);
    }
    if byte == 0xc2 {
        if let Some(&next @ 0x80..=0x9f) = text.get(index + 1) {
            let high = HEX[usize::from(next >> 4)];
            let low = HEX[usize::from(next & 0x0f)];
            emitter.bytes(&[b'\\', b'u', b'0', b'0', high, low])?;
            return Ok(2);
        }
    }
    emitter.byte(byte)?;
    Ok(1)
}

/// Re-emit validated JSON, either verbatim or indented (`format_pretty`).
fn format(text: &[u8], pretty: bool, emitter: &mut Emitter<'_>) -> Result<(), Error> {
    let mut depth: u32 = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut index = 0;
    while let Some(&byte) = text.get(index) {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            index += emit_string_byte(text, index, emitter)?;
            continue;
        }
        index += 1;
        if byte == b'"' {
            in_string = true;
            emitter.byte(byte)?;
        } else if !pretty {
            emitter.byte(byte)?;
        } else if byte == b'{' || byte == b'[' {
            let closing = if byte == b'{' { b'}' } else { b']' };
            emitter.byte(byte)?;
            depth = depth.saturating_add(1);
            let rest = text.get(index..).unwrap_or_default();
            if rest
                .iter()
                .find(|&&item| !is_c_space(item))
                .is_some_and(|&item| item != closing)
            {
                emitter.newline_indent(depth)?;
            }
        } else if byte == b'}' || byte == b']' {
            let opening = if byte == b'}' { b'{' } else { b'[' };
            depth = depth.saturating_sub(1);
            let before = text.get(..index - 1).unwrap_or_default();
            if before
                .iter()
                .rev()
                .find(|&&item| !is_c_space(item))
                .is_some_and(|&item| item != opening)
            {
                emitter.newline_indent(depth)?;
            }
            emitter.byte(byte)?;
        } else if byte == b',' {
            emitter.byte(b',')?;
            emitter.newline_indent(depth)?;
        } else if byte == b':' {
            emitter.bytes(b": ")?;
        } else if !is_c_space(byte) {
            emitter.byte(byte)?;
        }
    }
    emitter.byte(b'\n')
}

/// Validate `text` and write it to `output` followed by a newline, either
/// verbatim (`pretty == false`) or indented by two spaces per level.
///
/// Nothing is written unless the document is valid and the whole output fits
/// in [`MAX_OUTPUT`] bytes.
pub fn write_json(text: &[u8], pretty: bool, output: &mut dyn Write) -> Result<(), Error> {
    validate(text)?;
    let mut dry_run = Emitter {
        output: None,
        count: 0,
    };
    format(text, pretty, &mut dry_run)?;
    let mut emitter = Emitter {
        output: Some(output),
        count: 0,
    };
    format(text, pretty, &mut emitter)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(text: &str, pretty: bool) -> Result<String, Error> {
        let mut out = Vec::new();
        write_json(text.as_bytes(), pretty, &mut out)?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    #[test]
    fn rejects_invalid_documents() {
        for bad in [
            "",
            "{foo}",
            "[1,]",
            "01",
            "\"bad\\q\"",
            "{}{}",
            "-",
            "1.",
            "1e",
            "[",
            "{\"a\"}",
            "tru",
            "\"\x01\"",
            "\"\\u12\"",
            "{\"a\":1,}",
            "\u{feff}{}",
        ] {
            assert!(validate(bad.as_bytes()).is_err(), "accepted {bad:?}");
        }
        assert!(matches!(validate(b"\"\xff\""), Err(Error::Utf8(1))));
        assert!(matches!(validate(b"[1,]"), Err(Error::Syntax(3))));
    }

    #[test]
    fn accepts_valid_documents() {
        for good in [
            " {} ",
            "[]",
            "-0.5e+3",
            "\"\\u00e9\\n\"",
            "{\"a\":[true,false,null]}",
            "\"\u{e9}\"",
        ] {
            assert!(validate(good.as_bytes()).is_ok(), "rejected {good:?}");
        }
    }

    #[test]
    fn nesting_limit() {
        let ok = format!("{}{}", "[".repeat(128), "]".repeat(128));
        assert!(validate(ok.as_bytes()).is_ok());
        let deep = format!("{}{}", "[".repeat(129), "]".repeat(129));
        assert!(matches!(validate(deep.as_bytes()), Err(Error::Nesting)));
    }

    #[test]
    fn pretty_output_matches_c() -> Result<(), Error> {
        assert_eq!(render("{}", true)?, "{}\n");
        assert_eq!(render("{ \n}", true)?, "{}\n");
        assert_eq!(
            render("{\"name\":\"demo\",\"items\":[1,2],\"e\":[]}", true)?,
            "{\n  \"name\": \"demo\",\n  \"items\": [\n    1,\n    2\n  ],\n  \"e\": []\n}\n"
        );
        assert_eq!(
            render("\"a, b: {c} \\\" ]\"", true)?,
            "\"a, b: {c} \\\" ]\"\n"
        );
        Ok(())
    }

    #[test]
    fn compact_output_is_verbatim() -> Result<(), Error> {
        assert_eq!(render(" {\"a\" : 1}\n", false)?, " {\"a\" : 1}\n\n");
        Ok(())
    }

    #[test]
    fn control_characters_are_escaped() -> Result<(), Error> {
        assert_eq!(
            render("\"a\u{7f}\u{9b}\u{e9}\"", false)?,
            "\"a\\u007f\\u009b\u{e9}\"\n"
        );
        assert_eq!(render("[\"\u{85}\"]", true)?, "[\n  \"\\u0085\"\n]\n");
        Ok(())
    }
}
