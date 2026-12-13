//! Mastermind-style four-digit code-breaking game.

use pydev::cli::Tool;
use std::fs::File;
use std::io::{self, BufRead, BufWriter, Read, Write};
use std::os::unix::fs::FileTypeExt;

const TOOL: Tool = Tool {
    name: "codebreaker",
    usage: "[ATTEMPTS:1-100]",
    about: "Guess a secret code of four distinct digits drawn from the operating system's random source. After \
            each guess you are told how many digits are in the right place and how many are misplaced. ATTEMPTS \
            (default 8) is the number of guesses allowed; exits 0 when the code is found and 1 otherwise.",
};

/// Bytes read per line, matching `fgets(input, 64, stdin)`.
const LINE_CAPACITY: usize = 63;

/// Random bytes fetched per batch, and the number of batches allowed.
const RANDOM_BATCH: usize = 64;
const RANDOM_BATCHES: usize = 16;

/// One line of bounded input.
enum Line {
    /// The line (newline included when present).
    Text(Vec<u8>),
    /// The line did not fit; the rest of it has been discarded.
    TooLong,
    /// End of input (or a read error) before any byte.
    End,
}

/// Read like `fgets` with a 64-byte buffer: up to [`LINE_CAPACITY`] bytes,
/// stopping after a newline. A full buffer without a newline means the line
/// was too long, and the remainder up to the next newline is discarded.
fn read_line(input: &mut impl BufRead) -> Line {
    let mut line = Vec::with_capacity(LINE_CAPACITY);
    let mut limited = Read::take(&mut *input, LINE_CAPACITY as u64);
    if limited.read_until(b'\n', &mut line).is_err() && line.is_empty() {
        return Line::End;
    }
    if line.is_empty() {
        return Line::End;
    }
    if line.len() == LINE_CAPACITY && line.last() != Some(&b'\n') {
        let mut discarded = Vec::new();
        // Discard in bounded chunks so an endless line cannot exhaust memory.
        loop {
            discarded.clear();
            match Read::take(&mut *input, 4096).read_until(b'\n', &mut discarded) {
                Ok(0) | Err(_) => break,
                Ok(_) if discarded.last() == Some(&b'\n') => break,
                Ok(_) => {}
            }
        }
        return Line::TooLong;
    }
    Line::Text(line)
}

/// Fill `buffer` from the kernel's random device.
fn os_random(buffer: &mut [u8]) -> io::Result<()> {
    let mut device = File::open("/dev/urandom")?;
    if !device.metadata()?.file_type().is_char_device() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "/dev/urandom is not a character device",
        ));
    }
    device.read_exact(buffer)
}

/// Draw four distinct digits with an unbiased partial Fisher-Yates shuffle,
/// taking uniform choices from `bytes` by rejection sampling. Returns `None`
/// if `bytes` runs out first.
fn shuffle_code(bytes: &mut impl Iterator<Item = u8>) -> Option<[u8; 4]> {
    let mut digits = *b"0123456789";
    for index in 0..4 {
        let range = (10 - index) as u16;
        let zone = 256 - 256 % range;
        let pick = loop {
            let value = u16::from(bytes.next()?);
            if value < zone {
                break index + usize::from(value % range);
            }
        };
        digits.swap(index, pick);
    }
    let mut code = [0u8; 4];
    code.copy_from_slice(digits.get(..4)?);
    Some(code)
}

fn make_code() -> io::Result<[u8; 4]> {
    let mut pool = Vec::with_capacity(RANDOM_BATCH * RANDOM_BATCHES);
    for _ in 0..RANDOM_BATCHES {
        let mut batch = [0u8; RANDOM_BATCH];
        os_random(&mut batch)?;
        pool.extend_from_slice(&batch);
        if let Some(code) = shuffle_code(&mut pool.iter().copied()) {
            return Ok(code);
        }
    }
    Err(io::Error::other("random source returned unusable data"))
}

/// Exact and misplaced counts of `guess` against `code`.
fn score(code: &[u8; 4], guess: &[u8; 4]) -> (usize, usize) {
    let exact = code
        .iter()
        .zip(guess)
        .filter(|(left, right)| left == right)
        .count();
    let common: usize = (b'0'..=b'9')
        .map(|digit| {
            let in_code = code.iter().filter(|&&item| item == digit).count();
            let in_guess = guess.iter().filter(|&&item| item == digit).count();
            in_code.min(in_guess)
        })
        .sum();
    (exact, common - exact)
}

/// Accept exactly four ASCII digits before the first CR, LF or NUL.
fn parse_guess(line: &[u8]) -> Option<[u8; 4]> {
    let end = line
        .iter()
        .position(|&byte| matches!(byte, b'\r' | b'\n' | 0))
        .unwrap_or(line.len());
    let guess: [u8; 4] = line.get(..end)?.try_into().ok()?;
    guess.iter().all(u8::is_ascii_digit).then_some(guess)
}

/// C `isspace` in the "C" locale.
fn is_c_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// The C edition's `parse_long(text, 1, 100)`: `strtol` syntax (leading
/// whitespace and sign allowed) with nothing after the digits.
fn parse_attempts(text: &[u8]) -> Option<u64> {
    let mut index = text.iter().take_while(|&&byte| is_c_space(byte)).count();
    let negative = match text.get(index) {
        Some(b'-') => {
            index += 1;
            true
        }
        Some(b'+') => {
            index += 1;
            false
        }
        _ => false,
    };
    let digits = text.get(index..)?;
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut value: u64 = 0;
    for &digit in digits {
        value = value
            .saturating_mul(10)
            .saturating_add(u64::from(digit - b'0'));
    }
    if negative && value != 0 {
        return None;
    }
    (1..=100).contains(&value).then_some(value)
}

/// Play one game; `Ok(Some(true))` on a win, `Ok(Some(false))` when the
/// attempts run out, `Ok(None)` when input ends.
fn play(
    code: &[u8; 4],
    attempts: u64,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> io::Result<Option<bool>> {
    let mut used: u64 = 0;
    while used < attempts {
        write!(out, "Guess the 4-digit code: ")?;
        out.flush()?;
        let line = match read_line(input) {
            Line::End => return Ok(None),
            Line::TooLong => {
                writeln!(out, "Input too long.")?;
                continue;
            }
            Line::Text(line) => line,
        };
        let Some(guess) = parse_guess(&line) else {
            writeln!(out, "Enter exactly four digits.")?;
            continue;
        };
        used += 1;
        if &guess == code {
            writeln!(out, "Unlocked in {used} attempt(s)!")?;
            out.flush()?;
            return Ok(Some(true));
        }
        let (exact, misplaced) = score(code, &guess);
        writeln!(
            out,
            "{exact} exact, {misplaced} misplaced; {} left.",
            attempts - used
        )?;
    }
    writeln!(
        out,
        "Game over. The code was {}.",
        String::from_utf8_lossy(code)
    )?;
    out.flush()?;
    Ok(Some(false))
}

fn main() {
    use std::os::unix::ffi::OsStrExt;
    let args = TOOL.args();
    let attempts = match args.as_slice() {
        [] => 8,
        [count] => parse_attempts(count.as_bytes()).unwrap_or_else(|| TOOL.usage()),
        _ => TOOL.usage(),
    };
    let code =
        make_code().unwrap_or_else(|error| TOOL.fail(format!("cannot read /dev/urandom: {error}")));
    let mut input = io::stdin().lock();
    let mut out = BufWriter::new(io::stdout().lock());
    match play(&code, attempts, &mut input, &mut out) {
        Ok(Some(true)) => {}
        Ok(Some(false)) | Err(_) => std::process::exit(1),
        Ok(None) => {
            let _ = out.flush();
            let _ = writeln!(io::stderr(), "input ended");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoring() {
        assert_eq!(score(b"1234", b"1243"), (2, 2));
        assert_eq!(score(b"1234", b"0000"), (0, 0));
        assert_eq!(score(b"1234", b"1111"), (1, 0));
        assert_eq!(score(b"1234", b"4321"), (0, 4));
    }

    #[test]
    fn guesses_and_attempts() {
        assert_eq!(parse_guess(b"0123\n"), Some(*b"0123"));
        assert_eq!(parse_guess(b"0123\r\n"), Some(*b"0123"));
        assert_eq!(parse_guess(b"0123"), Some(*b"0123"));
        assert_eq!(parse_guess(b"012\n"), None);
        assert_eq!(parse_guess(b"01234\n"), None);
        assert_eq!(parse_guess(b"01a3\n"), None);
        assert_eq!(parse_attempts(b"2"), Some(2));
        assert_eq!(parse_attempts(b" +100"), Some(100));
        for bad in [
            &b""[..],
            b"0",
            b"101",
            b"-1",
            b"2x",
            b"2 ",
            b"99999999999999999999999",
        ] {
            assert_eq!(parse_attempts(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn code_has_distinct_digits() {
        let bytes: Vec<u8> = (0..=255).rev().collect();
        let code = shuffle_code(&mut bytes.into_iter()).unwrap_or_default();
        let mut seen = [false; 10];
        for digit in code {
            assert!(digit.is_ascii_digit() && !seen[usize::from(digit - b'0')]);
            seen[usize::from(digit - b'0')] = true;
        }
        assert!(shuffle_code(&mut std::iter::empty()).is_none());
    }

    #[test]
    fn game_flow() {
        let mut out = Vec::new();
        let result = play(b"1234", 2, &mut &b"12\n0000\n1234\n"[..], &mut out)
            .ok()
            .flatten();
        assert_eq!(result, Some(true));
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("Enter exactly four digits.\n"));
        assert!(text.contains("0 exact, 0 misplaced; 1 left.\n"));
        assert!(text.ends_with("Unlocked in 2 attempt(s)!\n"));
        let mut out = Vec::new();
        assert_eq!(
            play(b"1234", 1, &mut &b"0000\n"[..], &mut out)
                .ok()
                .flatten(),
            Some(false)
        );
        let mut out = Vec::new();
        assert_eq!(
            play(b"1234", 1, &mut &b""[..], &mut out).ok().flatten(),
            None
        );
    }
}
