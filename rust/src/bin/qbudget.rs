//! Estimate complex128 statevector payload memory, without allocating it.

use pydev::cli::Tool;
use std::io::{self, BufWriter, Write};

const TOOL: Tool = Tool {
    name: "qbudget",
    usage: "QUBITS:1-50",
    about: "Estimate the payload memory of a complex128 statevector for 1-50 qubits \
            (16 bytes per amplitude) without allocating it. Runtime overhead is excluded; \
            this is not a QPU resource estimate.",
};

/// Amplitude count and byte size for `qubits` in 1..=50.
fn budget(qubits: u32) -> Option<(u64, u64)> {
    if !(1..=50).contains(&qubits) {
        return None;
    }
    let amplitudes = 1u64.checked_shl(qubits)?;
    Some((amplitudes, amplitudes.checked_mul(16)?))
}

fn main() {
    let args = TOOL.args();
    if args.len() != 1 {
        TOOL.usage();
    }
    let Some((qubits, (amplitudes, bytes))) = args[0]
        .to_str()
        .and_then(|text| pydev::quantum::number(text.as_bytes(), 50))
        .and_then(|qubits| Some((qubits, budget(qubits)?)))
    else {
        TOOL.usage();
    };
    let gib = bytes as f64 / 1_073_741_824.0;
    let mut out = BufWriter::new(io::stdout().lock());
    let written = writeln!(
        out,
        "qubits={qubits} amplitudes={amplitudes} statevector_bytes={bytes} GiB={gib:.9}"
    )
    .and_then(|()| {
        writeln!(
            out,
            "Complex128 statevector only; excludes runtime overhead. Not a QPU resource estimate."
        )
    })
    .and_then(|()| out.flush());
    if written.is_err() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::budget;

    #[test]
    fn sizes() {
        assert_eq!(budget(30), Some((1 << 30, 17_179_869_184)));
        assert_eq!(budget(50), Some((1 << 50, 18_014_398_509_481_984)));
        assert_eq!(budget(0), None);
        assert_eq!(budget(51), None);
    }
}
