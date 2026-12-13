//! Small ideal statevector simulator; CPU only, no physical QPU backend.

use pydev::cli::Tool;
use pydev::quantum::{self, SIM_QUBITS};
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "qsim",
    usage: "FILE",
    about: "Print the ideal computational-basis probabilities of a restricted OpenQASM 2 \
            circuit (as accepted by qasmcheck) with at most 10 qubits, one row per basis \
            state with bit order q[n-1]..q[0]. No hardware, noise or shots are modelled. \
            Invalid or over-budget input exits with status 2. See docs/QUANTUM.md.",
};

fn write_rows(out: &mut impl Write, qubits: u32, probabilities: &[f64]) -> io::Result<()> {
    writeln!(
        out,
        "# ideal probabilities; bit order q[n-1]..q[0]; no hardware/noise/shots"
    )?;
    for (index, probability) in probabilities.iter().enumerate() {
        for bit in (0..qubits).rev() {
            let set = index.checked_shr(bit).is_some_and(|value| value & 1 == 1);
            out.write_all(if set { b"1" } else { b"0" })?;
        }
        writeln!(out, " {probability:.12}")?;
    }
    out.flush()
}

fn main() {
    let args = TOOL.args();
    if args.len() != 1 {
        TOOL.usage();
    }
    let circuit = quantum::load(Path::new(&args[0])).unwrap_or_else(|error| {
        eprintln!("{}: {error}", TOOL.name);
        std::process::exit(2);
    });
    let Some(probabilities) = quantum::simulate(&circuit) else {
        eprintln!("{}: simulation limit: {SIM_QUBITS} qubits", TOOL.name);
        std::process::exit(2);
    };
    let mut out = BufWriter::new(io::stdout().lock());
    if write_rows(&mut out, circuit.qubits, &probabilities).is_err() {
        std::process::exit(1);
    }
}
