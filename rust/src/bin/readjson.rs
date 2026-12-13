//! Validate and pretty-print a bounded JSON file.

use pydev::cli::Tool;
use pydev::jsonfmt;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "readjson",
    usage: "FILE",
    about: "Validate a JSON document from a bounded regular file and pretty-print it with two-space indentation. Nesting is limited to 128 levels and formatted output to 64 MiB; invalid JSON or invalid UTF-8 is rejected with exit status 1.",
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
    if let Err(error) = jsonfmt::write_json(&data, true, &mut out) {
        TOOL.fail(error);
    }
    if let Err(error) = out.flush() {
        TOOL.fail(format!("stdout: {error}"));
    }
}
