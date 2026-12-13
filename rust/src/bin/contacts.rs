//! List names and telephone numbers from a bounded vCard file.

use pydev::cli::Tool;
use pydev::text::escape_bytes;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "contacts",
    usage: "FILE.vcf",
    about: "Print the FN (name) and TEL (telephone) values of every BEGIN:VCARD ... END:VCARD block in a bounded \
            vCard file, followed by a summary line. Values are escaped so control characters cannot reach the \
            terminal. Exits with status 1 when the last vCard is not terminated.",
};

/// One line of output produced while scanning.
#[derive(Debug, PartialEq, Eq)]
enum Entry<'a> {
    Name(&'a [u8]),
    Phone(&'a [u8]),
}

/// Result of scanning a vCard document.
#[derive(Debug, Default, PartialEq, Eq)]
struct Summary<'a> {
    entries: Vec<Entry<'a>>,
    contacts: usize,
    phones: usize,
    unterminated: bool,
}

fn begins_ci(line: &[u8], word: &[u8]) -> bool {
    line.get(..word.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(word))
}

/// Scan `text` exactly like the C edition, which treats the buffer as a C
/// string: nothing after the first NUL byte is examined.
fn scan(text: &[u8]) -> Summary<'_> {
    let text = text.split(|&byte| byte == 0).next().unwrap_or_default();
    let mut summary = Summary::default();
    let mut inside = false;
    for raw in text.split(|&byte| byte == b'\n') {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if begins_ci(line, b"BEGIN:VCARD") {
            inside = true;
        } else if inside && begins_ci(line, b"END:VCARD") {
            summary.contacts += 1;
            inside = false;
        } else if inside && begins_ci(line, b"FN:") {
            summary
                .entries
                .push(Entry::Name(line.get(3..).unwrap_or_default()));
        } else if inside && begins_ci(line, b"TEL") {
            if let Some(colon) = line.iter().position(|&byte| byte == b':') {
                summary
                    .entries
                    .push(Entry::Phone(line.get(colon + 1..).unwrap_or_default()));
                summary.phones += 1;
            }
        }
    }
    summary.unterminated = inside;
    summary
}

fn write_summary(out: &mut impl Write, summary: &Summary<'_>) -> io::Result<()> {
    for entry in &summary.entries {
        match entry {
            Entry::Name(name) => writeln!(out, "{}", escape_bytes(name))?,
            Entry::Phone(phone) => writeln!(out, "  {}", escape_bytes(phone))?,
        }
    }
    writeln!(
        out,
        "Total contacts: {}; phone numbers: {}",
        summary.contacts, summary.phones
    )?;
    out.flush()
}

fn main() {
    let args = TOOL.args();
    if args.len() != 1 {
        TOOL.usage();
    }
    let text = pydev::input::read_default(Path::new(&args[0])).unwrap_or_else(|error| {
        TOOL.fail(format!("{}: {error}", pydev::text::escape_os(&args[0])))
    });
    let summary = scan(&text);
    let mut out = BufWriter::new(io::stdout().lock());
    if let Err(error) = write_summary(&mut out, &summary) {
        TOOL.fail(format!("stdout: {error}"));
    }
    if summary.unterminated {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_card() {
        let summary = scan(b"BEGIN:VCARD\r\nFN:Alice\r\nTEL;TYPE=CELL:123\r\nEND:VCARD\r\n");
        assert_eq!(
            summary.entries,
            [Entry::Name(b"Alice"), Entry::Phone(b"123")]
        );
        assert_eq!(
            (summary.contacts, summary.phones, summary.unterminated),
            (1, 1, false)
        );
    }

    #[test]
    fn outside_and_unterminated() {
        let summary = scan(b"FN:Nobody\nbegin:vcard\nfn:Bob\nTELX\nTEL:1\n");
        assert_eq!(summary.entries, [Entry::Name(b"Bob"), Entry::Phone(b"1")]);
        assert_eq!(
            (summary.contacts, summary.phones, summary.unterminated),
            (0, 1, true)
        );
    }

    #[test]
    fn stops_at_nul() {
        let summary = scan(b"BEGIN:VCARD\nEND:VCARD\n\0BEGIN:VCARD\n");
        assert_eq!((summary.contacts, summary.unterminated), (1, false));
    }
}
