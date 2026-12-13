//! Inventory local OpenSSL providers; not proof of security or QPU access.

use pydev::cli::Tool;
use std::io::{self, BufWriter, Write};

const TOOL: Tool = Tool {
    name: "pqcheck",
    usage: "",
    about: "Show the local OpenSSL backend version and the KEM and signature algorithms of \
            its default provider (look for ML-KEM / ML-DSA). This is an inventory, not a \
            security certification. The executable is /usr/bin/openssl unless PYDEV_OPENSSL \
            selects one of the documented allowlisted installations; each call is limited to \
            64 KiB of output and 10 seconds. Backend failures exit with status 2.",
};

const COMMANDS: [&[&str]; 3] = [
    &["version"],
    &["list", "-kem-algorithms", "-provider", "default"],
    &["list", "-signature-algorithms", "-provider", "default"],
];

/// Keep printable ASCII, newline and tab; replace everything else with `?`.
fn sanitize(data: &[u8]) -> Vec<u8> {
    data.iter()
        .map(|&byte| {
            if (0x20..0x7f).contains(&byte) || byte == b'\n' || byte == b'\t' {
                byte
            } else {
                b'?'
            }
        })
        .collect()
}

fn main() {
    let args = TOOL.args();
    if !args.is_empty() {
        TOOL.usage();
    }
    let mut out = BufWriter::new(io::stdout().lock());
    let mut written = writeln!(
        out,
        "# Local backend inventory, not a security certification. Look for ML-KEM / ML-DSA."
    );
    for command in COMMANDS {
        match pydev::pq::run(command, None) {
            Ok(data) => {
                let text = sanitize(data.as_bytes());
                written = written.and_then(|()| out.write_all(&text));
            }
            Err(error) => {
                // Like C, what was already printed is still emitted.
                let _ = out.flush();
                eprintln!("{}: {error}", TOOL.name);
                std::process::exit(2);
            }
        }
    }
    if written.and_then(|()| out.flush()).is_err() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::sanitize;

    #[test]
    fn replaces_controls() {
        assert_eq!(
            sanitize(b"ok\t1\n\x1b[2J\xff\x7f"),
            b"ok\t1\n?[2J??".to_vec()
        );
    }
}
