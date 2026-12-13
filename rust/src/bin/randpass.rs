//! Cryptographically secure password generator backed by /dev/urandom.

use pydev::cli::{parse_range, Tool};
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};

const TOOL: Tool = Tool {
    name: "randpass",
    usage: "[LENGTH:8-4096|--quantum]",
    about: "Generate a password of LENGTH (default 24) characters drawn uniformly, by rejection sampling of \
/dev/urandom bytes, from a 67-symbol alphabet without look-alike characters. --quantum instead prints 32 \
random bytes as 64 lowercase hexadecimal characters; it names a high-entropy mode and is not a quantum RNG.",
};

const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%_-+=?";
const DEFAULT_LENGTH: u64 = 24;
const MIN_LENGTH: u64 = 8;
const MAX_LENGTH: u64 = 4096;
const BATCH: usize = 256;
const QUANTUM_BYTES: usize = 32;
const RANDOM_SOURCE: &str = "/dev/urandom";

/// Largest multiple of the alphabet size not above 256: bytes at or above it
/// are discarded so that every symbol is equally likely.
const REJECTION_LIMIT: usize = 256 - (256 % ALPHABET.len());

/// Fill `buffer` completely from /dev/urandom (EINTR is retried by `read_exact`).
fn fill_random(buffer: &mut [u8]) -> Result<(), String> {
    let mut source =
        File::open(RANDOM_SOURCE).map_err(|error| format!("{RANDOM_SOURCE}: {error}"))?;
    source.read_exact(buffer).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            format!("{RANDOM_SOURCE}: unexpected end of file")
        } else {
            format!("{RANDOM_SOURCE}: {error}")
        }
    })
}

/// Append accepted symbols from `random` to `password` until it holds `length` bytes.
fn accept(password: &mut Vec<u8>, random: &[u8], length: usize) {
    for &byte in random {
        if password.len() >= length {
            break;
        }
        let value = usize::from(byte);
        if value < REJECTION_LIMIT {
            if let Some(&symbol) = ALPHABET.get(value % ALPHABET.len()) {
                password.push(symbol);
            }
        }
    }
}

/// Overwrite secret material before it is released.
fn wipe(buffer: &mut [u8]) {
    buffer.fill(0);
    std::hint::black_box(buffer);
}

fn write_secret(secret: &mut Vec<u8>, random: &mut [u8]) -> ! {
    secret.push(b'\n');
    let mut out = BufWriter::new(io::stdout().lock());
    let result = out.write_all(secret).and_then(|()| out.flush());
    wipe(secret);
    wipe(random);
    if let Err(error) = result {
        TOOL.fail(format!("stdout: {error}"));
    }
    std::process::exit(0);
}

fn main() {
    let args = TOOL.args();
    if args.len() == 1 && args[0] == "--quantum" {
        let mut random = [0u8; QUANTUM_BYTES];
        fill_random(&mut random).unwrap_or_else(|message| TOOL.fail(message));
        let mut secret = Vec::with_capacity(QUANTUM_BYTES * 2 + 1);
        for byte in random {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            secret.push(HEX[usize::from(byte >> 4)]);
            secret.push(HEX[usize::from(byte & 0x0f)]);
        }
        write_secret(&mut secret, &mut random);
    }
    if args.len() > 1 {
        TOOL.usage();
    }
    let requested = match args.first() {
        None => DEFAULT_LENGTH,
        Some(text) => text
            .to_str()
            .and_then(|text| parse_range(text, MIN_LENGTH, MAX_LENGTH))
            .unwrap_or_else(|| {
                TOOL.usage_error("LENGTH must be an integer from 8 to 4096, or --quantum")
            }),
    };
    let length = usize::try_from(requested).unwrap_or_else(|_| TOOL.usage());
    let mut password = Vec::with_capacity(length + 1);
    let mut random = [0u8; BATCH];
    while password.len() < length {
        if let Err(message) = fill_random(&mut random) {
            wipe(&mut password);
            TOOL.fail(message);
        }
        accept(&mut password, &random, length);
    }
    write_secret(&mut password, &mut random);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alphabet_and_limit() {
        assert_eq!(ALPHABET.len(), 67);
        assert_eq!(REJECTION_LIMIT, 201);
    }

    #[test]
    fn rejects_biased_bytes() {
        let mut password = Vec::new();
        accept(&mut password, &[0, 66, 67, 200, 201, 255], 10);
        assert_eq!(password, b"A?A?");
        let mut short = Vec::new();
        accept(&mut short, &[0; 10], 3);
        assert_eq!(short.len(), 3);
    }
}
