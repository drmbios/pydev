//! Case-insensitive ASCII letter frequencies.

use pydev::cli::Tool;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "cntr",
    usage: "FILE",
    about: "Count case-insensitive ASCII letter frequencies in a bounded regular file.",
};

fn main() {
    let args = TOOL.args();
    if args.len() != 1 {
        TOOL.usage();
    }
    let data = pydev::input::read_default(Path::new(&args[0])).unwrap_or_else(|error| {
        TOOL.fail(format!("{}: {error}", pydev::text::escape_os(&args[0])))
    });
    let mut counts = [0u64; 26];
    for byte in data {
        if byte.is_ascii_alphabetic() {
            counts[usize::from(byte.to_ascii_lowercase() - b'a')] += 1;
        }
    }
    let mut out = BufWriter::new(io::stdout().lock());
    for (index, count) in counts.iter().enumerate() {
        let letter = char::from(b'a' + index as u8);
        if writeln!(out, "{letter} {count}").is_err() {
            std::process::exit(1);
        }
    }
    if out.flush().is_err() {
        std::process::exit(1);
    }
}
