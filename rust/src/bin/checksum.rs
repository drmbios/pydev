//! CRC-32 (IEEE 802.3, reflected) checksums of bounded regular files.

use pydev::cli::Tool;
use pydev::text::escape_os;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "checksum",
    usage: "FILE...",
    about:
        "Print the CRC-32 (IEEE, reflected polynomial 0xedb88320) of each bounded regular file. \
CRC-32 detects accidental corruption only; it is not a cryptographic digest.",
};

/// Byte-wise lookup table for the reflected polynomial, built at compile time.
const TABLE: [u32; 256] = build_table();

const fn build_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut crc = index as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in data {
        crc = (crc >> 8) ^ TABLE[usize::from((crc as u8) ^ byte)];
    }
    crc ^ u32::MAX
}

fn main() {
    let args = TOOL.args();
    if args.is_empty() {
        TOOL.usage();
    }
    let mut status = 0;
    let mut out = BufWriter::new(io::stdout().lock());
    for path in &args {
        match pydev::input::read_default(Path::new(path)) {
            Ok(data) => {
                if writeln!(out, "{:08x}  {}", crc32(&data), escape_os(path)).is_err() {
                    std::process::exit(1);
                }
            }
            Err(error) => {
                // Keep stdout ordered relative to the diagnostic.
                if out.flush().is_err() {
                    std::process::exit(1);
                }
                TOOL.warn(format!("{}: {error}", escape_os(path)));
                status = 1;
            }
        }
    }
    if out.flush().is_err() {
        std::process::exit(1);
    }
    std::process::exit(status);
}

#[cfg(test)]
mod tests {
    use super::crc32;

    #[test]
    fn check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"a"), 0xe8b7_be43);
    }
}
