//! Bounded, deliberately restricted OpenQASM 2 parser and ideal statevector
//! simulator (port of `c/quantum.c`; not a full compiler).
//!
//! Accepted programs have exactly this shape:
//!
//! ```text
//! OPENQASM 2.0; include "qelib1.inc"; qreg q[N]; [creg c[N];]
//! (h|x|z|s|t q[i]; | cx|cz q[i],q[j];)* [measure q -> c;]
//! ```
//!
//! with `1 <= N <= 20`, at most 2,048 gates, ASCII input of at most 256 KiB,
//! no NUL bytes, tokens of at most 63 characters, and a measurement only as
//! the final statement. Everything else is rejected.

use std::fmt;
use std::path::Path;

/// Largest accepted quantum register (`Q_MAX_QUBITS`).
pub const MAX_QUBITS: u32 = 20;
/// Largest accepted number of gates (`Q_MAX_GATES`).
pub const MAX_GATES: usize = 2048;
/// Largest register the simulator accepts (`Q_SIM_QUBITS`).
pub const SIM_QUBITS: u32 = 10;
/// Input file size ceiling in bytes (`Q_INPUT`).
pub const MAX_INPUT: u64 = 262_144;
/// Token buffer size of the C lexer (tokens hold at most 63 bytes).
const TOKEN_CAPACITY: usize = 64;

/// Supported gates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateKind {
    H,
    X,
    Z,
    S,
    T,
    Cx,
    Cz,
}

impl GateKind {
    fn from_token(token: &[u8]) -> Option<Self> {
        Some(match token {
            b"h" => Self::H,
            b"x" => Self::X,
            b"z" => Self::Z,
            b"s" => Self::S,
            b"t" => Self::T,
            b"cx" => Self::Cx,
            b"cz" => Self::Cz,
            _ => return None,
        })
    }

    /// Whether the gate takes a control and a target operand.
    pub fn is_controlled(self) -> bool {
        matches!(self, Self::Cx | Self::Cz)
    }
}

/// One gate application; `b` is 0 and unused for single-qubit gates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    pub kind: GateKind,
    pub a: u32,
    pub b: u32,
}

/// A parsed circuit with its depth report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Circuit {
    pub qubits: u32,
    pub gates: Vec<Gate>,
    pub depth: u32,
}

/// Uniform rejection; details are deliberately not reported (as in C).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidQasm;

impl fmt::Display for InvalidQasm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid, unsupported, or over-budget QASM input (see docs/QUANTUM.md)")
    }
}

impl std::error::Error for InvalidQasm {}

/// Parse an unsigned decimal of 1..=63 ASCII digits not exceeding `maximum`
/// (`q_number`). No sign, whitespace or prefix is accepted.
pub fn number(text: &[u8], maximum: u32) -> Option<u32> {
    if text.is_empty() || text.len() > 63 {
        return None;
    }
    let mut value: u32 = 0;
    for &byte in text {
        if !byte.is_ascii_digit() {
            return None;
        }
        let digit = u32::from(byte - b'0');
        if digit > maximum || value > (maximum - digit) / 10 {
            return None;
        }
        value = value * 10 + digit;
    }
    Some(value)
}

/// C `isspace` in the C locale.
fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

struct Lexer<'a> {
    text: &'a [u8],
    at: usize,
    token: Vec<u8>,
    bad: bool,
}

impl<'a> Lexer<'a> {
    fn new(text: &'a [u8]) -> Self {
        let mut lexer = Self {
            text,
            at: 0,
            token: Vec::with_capacity(TOKEN_CAPACITY),
            bad: false,
        };
        lexer.next();
        lexer
    }

    /// Byte at the cursor plus `offset`; 0 (the C terminator) past the end.
    fn peek(&self, offset: usize) -> u8 {
        self.at
            .checked_add(offset)
            .and_then(|index| self.text.get(index))
            .copied()
            .unwrap_or(0)
    }

    fn next(&mut self) {
        self.token.clear();
        loop {
            while is_space(self.peek(0)) {
                self.at += 1;
            }
            if self.peek(0) != b'/' || self.peek(1) != b'/' {
                break;
            }
            while self.peek(0) != 0 && self.peek(0) != b'\n' {
                self.at += 1;
            }
        }
        let first = self.peek(0);
        if first == b'"' {
            self.token.push(first);
            self.at += 1;
            loop {
                let byte = self.peek(0);
                if matches!(byte, 0 | b'"' | b'\n' | b'\r') {
                    break;
                }
                if self.token.len() + 2 < TOKEN_CAPACITY {
                    self.token.push(byte);
                } else {
                    self.bad = true;
                }
                self.at += 1;
            }
            if self.peek(0) == b'"' {
                if self.token.len() + 1 < TOKEN_CAPACITY {
                    self.token.push(b'"');
                }
                self.at += 1;
            } else {
                self.bad = true;
            }
        } else if first.is_ascii_alphanumeric() || first == b'_' {
            loop {
                let byte = self.peek(0);
                if !(byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.') {
                    break;
                }
                if self.token.len() + 1 < TOKEN_CAPACITY {
                    self.token.push(byte);
                } else {
                    self.bad = true;
                }
                self.at += 1;
            }
        } else if first != 0 {
            self.token.push(first);
            self.at += 1;
        }
    }

    fn is(&self, wanted: &str) -> bool {
        self.token == wanted.as_bytes()
    }

    fn take(&mut self, wanted: &str) -> Result<(), InvalidQasm> {
        if self.bad || !self.is(wanted) {
            return Err(InvalidQasm);
        }
        self.next();
        Ok(())
    }

    fn number(&mut self, maximum: u32) -> Result<u32, InvalidQasm> {
        if self.bad {
            return Err(InvalidQasm);
        }
        let value = number(&self.token, maximum).ok_or(InvalidQasm)?;
        self.next();
        Ok(value)
    }

    fn operand(&mut self, qubits: u32) -> Result<u32, InvalidQasm> {
        self.take("q")?;
        self.take("[")?;
        let value = self.number(qubits.checked_sub(1).ok_or(InvalidQasm)?)?;
        self.take("]")?;
        Ok(value)
    }
}

fn layer(layers: &[u32], qubit: u32) -> Result<u32, InvalidQasm> {
    usize::try_from(qubit)
        .ok()
        .and_then(|index| layers.get(index))
        .copied()
        .ok_or(InvalidQasm)
}

fn set_layer(layers: &mut [u32], qubit: u32, value: u32) -> Result<(), InvalidQasm> {
    let slot = usize::try_from(qubit)
        .ok()
        .and_then(|index| layers.get_mut(index))
        .ok_or(InvalidQasm)?;
    *slot = value;
    Ok(())
}

/// Parse restricted OpenQASM 2 source text. NUL and non-ASCII bytes are
/// rejected; callers bound the size (see [`load`]).
pub fn parse(text: &[u8]) -> Result<Circuit, InvalidQasm> {
    if text.iter().any(|&byte| byte == 0 || byte > 127) {
        return Err(InvalidQasm);
    }
    let mut lexer = Lexer::new(text);
    let mut layers = [0u32; MAX_QUBITS as usize];
    let mut circuit = Circuit::default();
    for token in [
        "OPENQASM",
        "2.0",
        ";",
        "include",
        "\"qelib1.inc\"",
        ";",
        "qreg",
        "q",
        "[",
    ] {
        lexer.take(token)?;
    }
    circuit.qubits = lexer.number(MAX_QUBITS)?;
    if circuit.qubits == 0 {
        return Err(InvalidQasm);
    }
    lexer.take("]")?;
    lexer.take(";")?;
    let mut creg = false;
    if lexer.is("creg") {
        lexer.next();
        lexer.take("c")?;
        lexer.take("[")?;
        if lexer.number(MAX_QUBITS)? != circuit.qubits {
            return Err(InvalidQasm);
        }
        lexer.take("]")?;
        lexer.take(";")?;
        creg = true;
    }
    let mut measured = false;
    while !lexer.token.is_empty() {
        if measured {
            return Err(InvalidQasm);
        }
        if lexer.is("measure") {
            lexer.next();
            if !creg {
                return Err(InvalidQasm);
            }
            for token in ["q", "-", ">", "c", ";"] {
                lexer.take(token)?;
            }
            measured = true;
            continue;
        }
        let kind = GateKind::from_token(&lexer.token).ok_or(InvalidQasm)?;
        if circuit.gates.len() >= MAX_GATES {
            return Err(InvalidQasm);
        }
        lexer.next();
        let a = lexer.operand(circuit.qubits)?;
        let mut b = 0;
        if kind.is_controlled() {
            lexer.take(",")?;
            b = lexer.operand(circuit.qubits)?;
            if a == b {
                return Err(InvalidQasm);
            }
        }
        lexer.take(";")?;
        let mut depth = layer(&layers, a)?;
        if kind.is_controlled() {
            depth = depth.max(layer(&layers, b)?);
        }
        depth = depth.checked_add(1).ok_or(InvalidQasm)?;
        set_layer(&mut layers, a, depth)?;
        if kind.is_controlled() {
            set_layer(&mut layers, b, depth)?;
        }
        circuit.depth = circuit.depth.max(depth);
        circuit.gates.push(Gate { kind, a, b });
    }
    if lexer.bad {
        return Err(InvalidQasm);
    }
    Ok(circuit)
}

/// Read and parse a QASM file: regular files only, a final symbolic link is
/// not followed, FIFOs are not blocked on, at most [`MAX_INPUT`] bytes.
pub fn load(path: &Path) -> Result<Circuit, InvalidQasm> {
    let data = crate::input::read_bounded(path, MAX_INPUT).map_err(|_| InvalidQasm)?;
    parse(&data)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    const ZERO: Self = Self { re: 0.0, im: 0.0 };

    fn add(self, other: Self) -> Self {
        Self {
            re: self.re + other.re,
            im: self.im + other.im,
        }
    }

    fn sub(self, other: Self) -> Self {
        Self {
            re: self.re - other.re,
            im: self.im - other.im,
        }
    }

    fn scale(self, factor: f64) -> Self {
        Self {
            re: self.re * factor,
            im: self.im * factor,
        }
    }

    fn neg(self) -> Self {
        Self {
            re: -self.re,
            im: -self.im,
        }
    }

    /// Product evaluated in the same operation order as C's `double complex`
    /// multiplication on finite values, so both editions print identical rows.
    fn mul(self, other: Self) -> Self {
        Self {
            re: self.re * other.re - self.im * other.im,
            im: self.re * other.im + self.im * other.re,
        }
    }
}

/// Ideal computational-basis probabilities; bit `k` of the index is `q[k]`.
/// Returns `None` for circuits beyond [`SIM_QUBITS`] qubits or with
/// out-of-range operands.
pub fn simulate(circuit: &Circuit) -> Option<Vec<f64>> {
    if circuit.qubits == 0 || circuit.qubits > SIM_QUBITS || circuit.gates.len() > MAX_GATES {
        return None;
    }
    let size = 1usize.checked_shl(circuit.qubits)?;
    let r = 1.0 / 2.0f64.sqrt();
    let imaginary = Complex { re: 0.0, im: 1.0 };
    let t_phase = Complex { re: r, im: r };
    let mut state = vec![Complex::ZERO; size];
    *state.first_mut()? = Complex { re: 1.0, im: 0.0 };
    for gate in &circuit.gates {
        if gate.a >= circuit.qubits || (gate.kind.is_controlled() && gate.b >= circuit.qubits) {
            return None;
        }
        // Both shifts are below SIM_QUBITS, so every `i | bit` stays < size.
        let a = 1usize << gate.a;
        let b = 1usize << gate.b;
        for i in 0..size {
            match gate.kind {
                GateKind::Cx | GateKind::Cz => {
                    if i & a == 0 {
                        continue;
                    }
                    if gate.kind == GateKind::Cz {
                        if i & b != 0 {
                            state[i] = state[i].neg();
                        }
                    } else if i & b == 0 {
                        state.swap(i, i | b);
                    }
                }
                GateKind::H | GateKind::X => {
                    if i & a == 0 {
                        if gate.kind == GateKind::H {
                            let (u, v) = (state[i], state[i | a]);
                            state[i] = u.add(v).scale(r);
                            state[i | a] = u.sub(v).scale(r);
                        } else {
                            state.swap(i, i | a);
                        }
                    }
                }
                GateKind::Z | GateKind::S | GateKind::T => {
                    if i & a != 0 {
                        state[i] = match gate.kind {
                            GateKind::Z => state[i].neg(),
                            GateKind::S => state[i].mul(imaginary),
                            _ => state[i].mul(t_phase),
                        };
                    }
                }
            }
        }
    }
    Some(
        state
            .iter()
            .map(|value| value.re * value.re + value.im * value.im)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "OPENQASM 2.0; include \"qelib1.inc\"; qreg q[2]; ";

    fn circuit(body: &str) -> Result<Circuit, InvalidQasm> {
        parse(format!("{HEADER}{body}").as_bytes())
    }

    #[test]
    fn numbers() {
        assert_eq!(number(b"30", 50), Some(30));
        assert_eq!(number(b"50", 50), Some(50));
        assert_eq!(number(b"0", 50), Some(0));
        let nines = [b'9'; 1000];
        for bad in [
            &b""[..],
            b"51",
            b"-1",
            b"+2",
            b"1.0",
            b"1e2",
            b"nan",
            &nines[..],
        ] {
            assert_eq!(number(bad, 50), None);
        }
        assert_eq!(number(b"4294967295", u32::MAX), Some(u32::MAX));
        assert_eq!(number(b"4294967296", u32::MAX), None);
    }

    #[test]
    fn depth_and_counts() {
        let c = circuit("h q[0]; h q[1]; cz q[0],q[1];").unwrap();
        assert_eq!((c.qubits, c.gates.len(), c.depth), (2, 3, 2));
        let c = circuit("creg c[2]; h q[0]; measure q -> c; // eof").unwrap();
        assert_eq!((c.gates.len(), c.depth), (1, 1));
        assert!(circuit(&"x q[0];".repeat(2048)).is_ok());
        assert!(circuit(&format!("//{}", "a".repeat(100))).is_ok());
    }

    #[test]
    fn rejections() {
        let long = format!("x q[{}];", "9".repeat(10000));
        let over = "x q[0];".repeat(2049);
        for body in [
            "hq[0];",
            "cx q[0],q[0];",
            "h q[2];",
            "h q[-1];",
            "h q[0]",
            "reset q[0];",
            "h q[0];\0",
            "include \"other.inc\";",
            "measure q -> c;",
            "creg c[1];",
            "creg c[2]; measure q -> c; x q[0];",
            long.as_str(),
            over.as_str(),
            "h q[\u{0660}];",
            "x q[0]; \"unterminated",
        ] {
            assert_eq!(circuit(body), Err(InvalidQasm), "{body:.60}");
        }
        for header in [
            HEADER.replace("qelib1.inc", " qelib1.inc"),
            HEADER.replace("qelib1.inc", "qelib1.inc//comment\n"),
            HEADER.replace("[2]", "[0]"),
            HEADER.replace("[2]", "[21]"),
            String::new(),
        ] {
            assert_eq!(parse(header.as_bytes()), Err(InvalidQasm));
        }
    }

    #[test]
    fn simulation() {
        let probabilities = |body: &str| simulate(&circuit(body).unwrap()).unwrap();
        let close = |got: Vec<f64>, want: [f64; 4]| {
            got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-12)
        };
        assert!(close(
            probabilities("h q[0]; cx q[0],q[1];"),
            [0.5, 0.0, 0.0, 0.5]
        ));
        assert!(close(
            probabilities("x q[1]; cx q[1],q[0];"),
            [0.0, 0.0, 0.0, 1.0]
        ));
        assert!(close(
            probabilities("h q[0]; t q[0]; t q[0]; t q[0]; t q[0]; h q[0];"),
            [0.0, 1.0, 0.0, 0.0]
        ));
        assert!(close(
            probabilities("h q[0]; s q[0]; s q[0]; h q[0];"),
            [0.0, 1.0, 0.0, 0.0]
        ));
        let wide = parse(HEADER.replace("[2]", "[11]").as_bytes()).unwrap();
        assert_eq!(simulate(&wide), None);
    }
}
