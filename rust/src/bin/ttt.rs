//! Two-player tic-tac-toe on the terminal.

use pydev::cli::Tool;
use std::io::{self, BufRead, BufWriter, Read, Write};

const TOOL: Tool = Tool {
    name: "ttt",
    usage: "",
    about: "Play two-player tic-tac-toe. Players X and O alternately type a cell number from 1 to 9 on standard \
            input; lines longer than 62 characters are rejected. Exits with status 1 if input ends early.",
};

/// Bytes read per line, matching `fgets(line, 64, stdin)`.
const LINE_CAPACITY: usize = 63;

const WINS: [[usize; 3]; 8] = [
    [0, 1, 2],
    [3, 4, 5],
    [6, 7, 8],
    [0, 3, 6],
    [1, 4, 7],
    [2, 5, 8],
    [0, 4, 8],
    [2, 4, 6],
];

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

/// C `isspace` in the "C" locale.
fn is_c_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Parse a board position the way the C edition does with `strtol`: leading
/// whitespace and a sign are allowed, then digits, then only blanks before
/// the end of the line. The line is treated as a C string (cut at NUL).
fn parse_position(line: &[u8]) -> Option<usize> {
    let line = line.split(|&byte| byte == 0).next().unwrap_or_default();
    let mut index = line.iter().take_while(|&&byte| is_c_space(byte)).count();
    let negative = match line.get(index) {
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
    let digits = line.get(index..).unwrap_or_default();
    let count = digits
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if count == 0 {
        return None;
    }
    let mut value: u64 = 0;
    for &digit in digits.get(..count).unwrap_or_default() {
        value = value
            .saturating_mul(10)
            .saturating_add(u64::from(digit - b'0'));
    }
    let rest = digits.get(count..).unwrap_or_default();
    let blanks = rest
        .iter()
        .take_while(|&&byte| byte == b' ' || byte == b'\t')
        .count();
    let rest = rest.get(blanks..).unwrap_or_default();
    if !(rest.is_empty() || rest == b"\n") || negative && value != 0 {
        return None;
    }
    (1..=9).contains(&value).then(|| (value - 1) as usize)
}

fn winner(board: &[u8; 9]) -> Option<u8> {
    WINS.iter().find_map(|&[a, b, c]| {
        (board[a] != 0 && board[a] == board[b] && board[a] == board[c]).then_some(board[a])
    })
}

fn draw(out: &mut impl Write, board: &[u8; 9]) -> io::Result<()> {
    for (index, &cell) in board.iter().enumerate() {
        let shown = if cell != 0 {
            char::from(cell)
        } else {
            char::from(b'1' + index as u8)
        };
        write!(out, " {shown} {}", if index % 3 == 2 { "\n" } else { "|" })?;
        if index == 2 || index == 5 {
            writeln!(out, "-----------")?;
        }
    }
    Ok(())
}

fn play(input: &mut impl BufRead, out: &mut impl Write) -> io::Result<bool> {
    let mut board = [0u8; 9];
    let mut player = b'X';
    let mut turns = 0;
    while winner(&board).is_none() && turns < 9 {
        draw(out, &board)?;
        write!(out, "Player {}, choose 1-9: ", char::from(player))?;
        out.flush()?;
        let line = match read_line(input) {
            Line::End => return Ok(false),
            Line::TooLong => {
                writeln!(out, "Invalid position: input is too long.")?;
                continue;
            }
            Line::Text(line) => line,
        };
        let Some(cell) = parse_position(&line) else {
            writeln!(out, "Invalid position.")?;
            continue;
        };
        if board[cell] != 0 {
            writeln!(out, "That position is occupied.")?;
            continue;
        }
        board[cell] = player;
        turns += 1;
        player = if player == b'X' { b'O' } else { b'X' };
    }
    draw(out, &board)?;
    match winner(&board) {
        Some(mark) => writeln!(out, "Player {} wins!", char::from(mark))?,
        None => writeln!(out, "It's a draw!")?,
    }
    out.flush()?;
    Ok(true)
}

fn main() {
    let args = TOOL.args();
    if !args.is_empty() {
        TOOL.usage();
    }
    let mut input = io::stdin().lock();
    let mut out = BufWriter::new(io::stdout().lock());
    match play(&mut input, &mut out) {
        Ok(true) => {}
        Ok(false) => {
            let _ = out.flush();
            let _ = writeln!(io::stderr(), "input ended");
            std::process::exit(1);
        }
        Err(_) => std::process::exit(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(input: &[u8]) -> (bool, String) {
        let mut out = Vec::new();
        let finished = play(&mut &input[..], &mut out).unwrap_or(false);
        (finished, String::from_utf8_lossy(&out).into_owned())
    }

    #[test]
    fn positions() {
        assert_eq!(parse_position(b"5\n"), Some(4));
        assert_eq!(parse_position(b"  +9 \t\n"), Some(8));
        assert_eq!(parse_position(b"9"), Some(8));
        assert_eq!(parse_position(b"3\0junk"), Some(2));
        for bad in [
            &b"0\n"[..],
            b"10\n",
            b"\n",
            b"x\n",
            b"5x\n",
            b"5\r\n",
            b"-5\n",
            b"99999999999999999999999\n",
        ] {
            assert_eq!(parse_position(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn x_wins_after_long_line() {
        let mut input = vec![b'0'; 80];
        input.extend_from_slice(b"\n1\n4\n2\n5\n3\n");
        let (finished, out) = run(&input);
        assert!(finished);
        assert!(out.contains("Invalid position: input is too long."));
        assert!(out.ends_with("Player X wins!\n"));
        assert!(out.starts_with(" 1 | 2 | 3 \n-----------\n 4 | 5 | 6 \n"));
    }

    #[test]
    fn line_of_exactly_capacity_is_too_long() {
        let mut input = vec![b' '; 62];
        input.extend_from_slice(b"1\n");
        let (finished, out) = run(&input);
        assert!(!finished);
        assert!(out.contains("too long"));
    }

    #[test]
    fn draw_and_occupied() {
        let (finished, out) = run(b"1\n1\n2\n3\n5\n4\n6\n8\n7\n9\n");
        assert!(finished);
        assert!(out.contains("That position is occupied."));
        assert!(out.ends_with("It's a draw!\n"));
    }
}
