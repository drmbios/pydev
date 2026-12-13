//! Extract printable ASCII runs from a bounded regular file.

use pydev::cli::{parse_range, Tool};
use pydev::text::escape_os;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "stringsx",
    usage: "FILE [MIN_LENGTH:1-4096]",
    about: "Print every run of at least MIN_LENGTH (default 4) printable ASCII bytes (0x20-0x7e) found in a \
bounded regular file, one run per line. Inputs over 16 MiB are rejected.",
};

const DEFAULT_MINIMUM: u64 = 4;
const MAXIMUM_MINIMUM: u64 = 4096;

/// Write each printable run of at least `minimum` bytes followed by a newline.
fn extract(out: &mut impl Write, data: &[u8], minimum: usize) -> io::Result<()> {
    for run in data.split(|byte| !(0x20..=0x7e).contains(byte)) {
        if run.len() >= minimum {
            out.write_all(run)?;
            out.write_all(b"\n")?;
        }
    }
    out.flush()
}

fn main() {
    let args = TOOL.args();
    if args.is_empty() || args.len() > 2 {
        TOOL.usage();
    }
    let minimum = match args.get(1) {
        None => DEFAULT_MINIMUM,
        Some(text) => text
            .to_str()
            .and_then(|text| parse_range(text, 1, MAXIMUM_MINIMUM))
            .unwrap_or_else(|| TOOL.usage_error("MIN_LENGTH must be an integer from 1 to 4096")),
    };
    let data = pydev::input::read_default(Path::new(&args[0]))
        .unwrap_or_else(|error| TOOL.fail(format!("{}: {error}", escape_os(&args[0]))));
    let mut out = BufWriter::new(io::stdout().lock());
    // `minimum` is at most 4096, so the conversion cannot fail.
    let minimum = usize::try_from(minimum).unwrap_or(usize::MAX);
    if let Err(error) = extract(&mut out, &data, minimum) {
        TOOL.fail(format!("stdout: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::extract;

    fn run(data: &[u8], minimum: usize) -> String {
        let mut out = Vec::new();
        extract(&mut out, data, minimum).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn finds_runs() {
        assert_eq!(run(b"ABC\0xyz!\n", 4), "xyz!\n");
        assert_eq!(run(b"ABC\0xyz!\n", 3), "ABC\nxyz!\n");
        assert_eq!(run(b"", 1), "");
        assert_eq!(run(b"\x1b[2Jabcd", 4), "[2Jabcd\n");
        assert_eq!(run(b"tail", 4), "tail\n");
    }
}
