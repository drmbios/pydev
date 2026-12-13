//! Validate a bounded JSON file and print it verbatim.

use pydev::cli::Tool;
use pydev::jsonfmt;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "rdr2dot0",
    usage: "FILE",
    about: "Validate a JSON document from a bounded regular file and print it unchanged. Nesting is limited to 128 levels; invalid JSON or invalid UTF-8 is rejected with exit status 1. Control characters inside strings are shown as JSON escapes.",
};

fn main() {
    let args = TOOL.args();
    if args.len() != 1 {
        TOOL.usage();
    }
    let data = pydev::input::read_default(Path::new(&args[0])).unwrap_or_else(|error| {
        TOOL.fail(format!("{}: {error}", pydev::text::escape_os(&args[0])))
    });
    let mut out = BufWriter::new(io::stdout().lock());
    if let Err(error) = jsonfmt::write_json(&data, false, &mut out) {
        TOOL.fail(error);
    }
    if let Err(error) = out.flush() {
        TOOL.fail(format!("stdout: {error}"));
    }
}
