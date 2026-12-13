//! Bounded WHOIS client with validated inputs and timeouts.

use pydev::cli::Tool;
use std::io::{self, BufWriter, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::os::unix::ffi::OsStrExt;
use std::time::Duration;

const TOOL: Tool = Tool {
    name: "whoisx",
    usage: "[--server HOST] DOMAIN_OR_IP",
    about: "Query a WHOIS server (default whois.iana.org, TCP port 43) for a domain name or IP \
address. The query and server may contain only ASCII letters, digits, '.', '-' and ':' (at most \
253 characters). Connecting, sending and every read time out after 10 seconds, the response is \
limited to 4 MiB, and bytes other than printable ASCII, tab, CR and LF are shown as '?'.",
};

const RESPONSE_LIMIT: usize = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_SERVER: &[u8] = b"whois.iana.org";

fn valid_query(query: &[u8]) -> bool {
    !query.is_empty()
        && query.len() <= 253
        && query.iter().all(|&byte| {
            byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-' || byte == b':'
        })
}

fn filter_byte(byte: u8) -> u8 {
    if byte == b'\n' || byte == b'\r' || byte == b'\t' || (0x20..=0x7e).contains(&byte) {
        byte
    } else {
        b'?'
    }
}

fn connect_server(server: &str) -> Option<TcpStream> {
    let addresses: Vec<SocketAddr> = (server, 43u16).to_socket_addrs().ok()?.collect();
    for address in addresses {
        let Ok(stream) = TcpStream::connect_timeout(&address, TIMEOUT) else {
            continue;
        };
        if stream.set_read_timeout(Some(TIMEOUT)).is_err()
            || stream.set_write_timeout(Some(TIMEOUT)).is_err()
        {
            continue;
        }
        return Some(stream);
    }
    None
}

fn main() {
    let args = TOOL.args();
    let (server, query): (&[u8], &[u8]) = match args.as_slice() {
        [flag, server, query] if flag.as_bytes() == b"--server" => {
            (server.as_bytes(), query.as_bytes())
        }
        [query] => (DEFAULT_SERVER, query.as_bytes()),
        _ => TOOL.usage(),
    };
    if !valid_query(query) || !valid_query(server) {
        eprintln!("whoisx: invalid query or server");
        std::process::exit(2);
    }
    // Both values were validated as ASCII above.
    let server_text = String::from_utf8_lossy(server).into_owned();
    let Some(mut stream) = connect_server(&server_text) else {
        TOOL.fail(format!("cannot connect to {server_text}"));
    };
    let mut request = Vec::with_capacity(query.len() + 2);
    request.extend_from_slice(query);
    request.extend_from_slice(b"\r\n");
    if stream.write_all(&request).is_err() {
        std::process::exit(1);
    }
    let mut out = BufWriter::new(io::stdout().lock());
    let mut buffer = [0u8; 4096];
    let mut received_total = 0usize;
    let mut status = 0;
    loop {
        let amount = match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(amount) => amount,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => {
                status = 1;
                break;
            }
        };
        if amount > RESPONSE_LIMIT - received_total {
            if out.flush().is_err() {
                std::process::exit(1);
            }
            TOOL.fail("response limit exceeded");
        }
        received_total += amount;
        let filtered: Vec<u8> = buffer
            .iter()
            .take(amount)
            .map(|&byte| filter_byte(byte))
            .collect();
        if out.write_all(&filtered).is_err() {
            std::process::exit(1);
        }
    }
    if out.flush().is_err() {
        std::process::exit(1);
    }
    std::process::exit(status);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_matches_c_rules() {
        assert!(valid_query(b"example.com"));
        assert!(valid_query(b"2001:db8::1"));
        assert!(!valid_query(b""));
        assert!(!valid_query(b"bad query"));
        assert!(!valid_query(b"a\r\nb"));
        assert!(!valid_query(&[b'a'; 254]));
        assert!(valid_query(&[b'a'; 253]));
    }

    #[test]
    fn output_filter() {
        assert_eq!(filter_byte(0x1b), b'?');
        assert_eq!(filter_byte(b'\t'), b'\t');
        assert_eq!(filter_byte(0xff), b'?');
    }
}
