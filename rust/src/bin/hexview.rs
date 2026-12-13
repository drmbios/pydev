//! Bounded hexadecimal and ASCII file viewer.

use pydev::cli::{parse_range, Tool};
use pydev::text::escape_os;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "hexview",
    usage: "FILE [MAX_BYTES:1-16777216]",
    about: "Show a bounded regular file as offset, sixteen hexadecimal bytes and printable ASCII per line \
(non-printable bytes appear as '.'). At most MAX_BYTES bytes are shown; inputs over 16 MiB are rejected.",
};

const BYTES_PER_LINE: usize = 16;

/// Render one line in the C edition's layout.
fn format_line(out: &mut impl Write, offset: usize, chunk: &[u8]) -> io::Result<()> {
    write!(out, "{offset:08x}  ")?;
    for column in 0..BYTES_PER_LINE {
        match chunk.get(column) {
            Some(byte) => write!(out, "{byte:02x} ")?,
            None => out.write_all(b"   ")?,
        }
        if column == 7 {
            out.write_all(b" ")?;
        }
    }
    out.write_all(b" |")?;
    for &byte in chunk {
        let shown = if (0x20..=0x7e).contains(&byte) {
            byte
        } else {
            b'.'
        };
        out.write_all(&[shown])?;
    }
    out.write_all(b"|\n")
}

fn dump(out: &mut impl Write, data: &[u8]) -> io::Result<()> {
    for (line, chunk) in data.chunks(BYTES_PER_LINE).enumerate() {
        format_line(out, line.saturating_mul(BYTES_PER_LINE), chunk)?;
    }
    out.flush()
}

fn main() {
    let args = TOOL.args();
    if args.is_empty() || args.len() > 2 {
        TOOL.usage();
    }
    let limit = match args.get(1) {
        None => pydev::MAX_INPUT,
        Some(text) => text
            .to_str()
            .and_then(|text| parse_range(text, 1, pydev::MAX_INPUT))
            .unwrap_or_else(|| TOOL.usage_error("MAX_BYTES must be an integer from 1 to 16777216")),
    };
    let data = pydev::input::read_default(Path::new(&args[0]))
        .unwrap_or_else(|error| TOOL.fail(format!("{}: {error}", escape_os(&args[0]))));
    let shown = data.len().min(usize::try_from(limit).unwrap_or(usize::MAX));
    let mut out = BufWriter::new(io::stdout().lock());
    if dump(&mut out, data.get(..shown).unwrap_or(&data)).is_err() {
        std::process::exit(1);
    }
    if shown < data.len() {
        TOOL.warn(format!("output limited to {shown} of {} bytes", data.len()));
    }
}

#[cfg(test)]
mod tests {
    use super::dump;

    fn render(data: &[u8]) -> String {
        let mut out = Vec::new();
        dump(&mut out, data).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn matches_c_layout() {
        assert_eq!(
            render(b"ABC\0xyz!\n"),
            "00000000  41 42 43 00 78 79 7a 21  0a                       |ABC.xyz!.|\n"
        );
        assert_eq!(render(b""), "");
        let full = render(&[0x41; 17]);
        assert!(full.starts_with(
            "00000000  41 41 41 41 41 41 41 41  41 41 41 41 41 41 41 41  |AAAAAAAAAAAAAAAA|\n"
        ));
        assert!(full.ends_with("00000010  41                                                |A|\n"));
    }
}
