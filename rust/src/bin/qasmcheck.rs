//! Validate and count a restricted OpenQASM 2 circuit.

use pydev::cli::Tool;
use pydev::quantum::{self, SIM_QUBITS};
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "qasmcheck",
    usage: "FILE",
    about: "Validate a restricted OpenQASM 2 circuit (regular file of at most 256 KiB, \
            1-20 qubits, at most 2,048 h/x/z/s/t/cx/cz gates, optional terminal \
            `measure q -> c;`) and report its qubits, gate count, depth and whether \
            qsim can simulate it. Invalid or over-budget input exits with status 2. \
            See docs/QUANTUM.md.",
};

fn main() {
    let args = TOOL.args();
    if args.len() != 1 {
        TOOL.usage();
    }
    let circuit = quantum::load(Path::new(&args[0])).unwrap_or_else(|error| {
        eprintln!("{}: {error}", TOOL.name);
        std::process::exit(2);
    });
    let mut out = BufWriter::new(io::stdout().lock());
    let written = writeln!(
        out,
        "qubits={} gates={} depth={} simulator_supported={}",
        circuit.qubits,
        circuit.gates.len(),
        circuit.depth,
        if circuit.qubits <= SIM_QUBITS {
            "yes"
        } else {
            "no"
        }
    );
    if written.and_then(|()| out.flush()).is_err() {
        std::process::exit(1);
    }
}
