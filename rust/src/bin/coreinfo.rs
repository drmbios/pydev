//! Summarise the host kernel, architecture, CPUs, page size and memory.

use pydev::cli::Tool;
use pydev::text::escape_bytes;
use std::fs::OpenOptions;
use std::io::{self, BufWriter, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::time::{SystemTime, UNIX_EPOCH};

const TOOL: Tool = Tool {
    name: "coreinfo",
    usage: "[--json]",
    about: "Show the host's kernel, architecture, logical CPU count, page size, processor model and physical \
memory. --json prints the get_system_info response (schema 1.0) instead. This inspects the classical host only.",
};

/// Ceiling for each /proc file read; the kernel files are far smaller.
const PROC_LIMIT: u64 = 1024 * 1024;
/// The C edition reads /proc/cpuinfo with a 1024-byte `fgets` buffer.
const LINE_LIMIT: usize = 1023;

struct Uname {
    sysname: Vec<u8>,
    release: Vec<u8>,
    machine: Vec<u8>,
}

fn field(raw: &[libc::c_char]) -> Vec<u8> {
    // c_char is i8 or u8 depending on the target; reinterpret each byte.
    raw.iter()
        .map(|&value| value as u8)
        .take_while(|&byte| byte != 0)
        .collect()
}

fn uname() -> io::Result<Uname> {
    // SAFETY: utsname is plain old data; all-zero bytes are a valid value.
    let mut info: libc::utsname = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid, writable utsname for the duration of the call.
    if unsafe { libc::uname(&mut info) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Uname {
        sysname: field(&info.sysname),
        release: field(&info.release),
        machine: field(&info.machine),
    })
}

fn sysconf(name: libc::c_int) -> libc::c_long {
    // SAFETY: sysconf only reads its integer argument.
    unsafe { libc::sysconf(name) }
}

/// Bounded read of a /proc pseudo-file without following symlinks.
fn read_proc(path: &str) -> Option<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .ok()?;
    let mut data = Vec::new();
    file.take(PROC_LIMIT).read_to_end(&mut data).ok()?;
    Some(data)
}

/// Value after the first ':' of the first "model name"/"Hardware" line.
fn processor_model(cpuinfo: &[u8]) -> Option<&[u8]> {
    cpuinfo.split(|&byte| byte == b'\n').find_map(|line| {
        let line = line.get(..LINE_LIMIT).unwrap_or(line);
        if !(line.starts_with(b"model name") || line.starts_with(b"Hardware")) {
            return None;
        }
        let colon = line.iter().position(|&byte| byte == b':')?;
        let value = line.get(colon + 1..)?;
        let end = value
            .iter()
            .position(|&byte| byte == b'\r')
            .unwrap_or(value.len());
        value.get(..end)
    })
}

/// Emulate `fscanf(file, "MemTotal: %llu kB", &kb) == 1` and convert to bytes.
fn memory_total(meminfo: &[u8]) -> Option<u64> {
    let rest = meminfo.strip_prefix(b"MemTotal:")?;
    let start = rest.iter().position(|byte| !byte.is_ascii_whitespace())?;
    let digits: Vec<u8> = rest
        .get(start..)?
        .iter()
        .copied()
        .take_while(u8::is_ascii_digit)
        .collect();
    let kib: u64 = std::str::from_utf8(&digits).ok()?.parse().ok()?;
    kib.checked_mul(1024)
}

fn write_bytes(out: &mut impl Write, label: &str, bytes: u64) -> io::Result<()> {
    let gib = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    writeln!(out, "{label:<16} {bytes} bytes ({gib:.2} GiB)")
}

/// Minimal JSON string escaping (the C edition prints uname fields raw).
fn json_string(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() + 2);
    out.push('"');
    for &byte in bytes {
        match byte {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7e => out.push(char::from(byte)),
            _ => out.push_str(&format!("\\u{byte:04x}")),
        }
    }
    out.push('"');
    out
}

/// Format seconds since the epoch as an ISO-8601 UTC timestamp.
fn utc_timestamp(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days algorithm.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        second_of_day / 3600,
        second_of_day % 3600 / 60,
        second_of_day % 60
    )
}

fn json_report(
    out: &mut impl Write,
    info: &Uname,
    processors: i64,
    page_size: i64,
) -> io::Result<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0);
    let timestamp = if (0..=253_402_300_799).contains(&now) {
        utc_timestamp(now)
    } else {
        utc_timestamp(0)
    };
    let (system, release, machine) = (
        json_string(&info.sysname),
        json_string(&info.release),
        json_string(&info.machine),
    );
    writeln!(
        out,
        "{{\"schema_version\":\"1.0\",\"tool\":\"get_system_info\",\"implementation_version\":\"rust-1.0\",\
\"request_id\":\"rust-{pid}-{now}\",\"observed_at_utc\":\"{timestamp}\",\"completed_at_utc\":\"{timestamp}\",\"duration_ms\":0.0,\
\"platform\":{{\"system\":{system},\"release\":{release},\"machine\":{machine}}},\
\"capabilities\":{{\"cross_platform\":true}},\"status\":\"success\",\
\"data\":{{\"system\":{system},\"kernel\":{release},\"architecture\":{machine},\"logical_cpus\":{processors},\"page_size_bytes\":{page_size},\"evidence_id\":\"E0001\"}},\
\"evidence\":[{{\"evidence_id\":\"E0001\",\"kind\":\"system_info\",\"source\":\"uname/sysconf\"}}],\
\"warnings\":[],\"errors\":[],\"coverage\":{{\"scanned\":1,\"skipped\":0,\"failed\":0,\"truncated\":0,\"limit_reasons\":[]}}}}",
        pid = std::process::id(),
    )
}

fn text_report(
    out: &mut impl Write,
    info: &Uname,
    processors: i64,
    page_size: i64,
) -> io::Result<()> {
    writeln!(
        out,
        "{:<16} {} {}",
        "system",
        escape_bytes(&info.sysname),
        escape_bytes(&info.release)
    )?;
    writeln!(
        out,
        "{:<16} {}",
        "architecture",
        escape_bytes(&info.machine)
    )?;
    if processors > 0 {
        writeln!(out, "{:<16} {processors}", "logical-cpus")?;
    }
    if page_size > 0 {
        writeln!(out, "{:<16} {page_size} bytes", "page-size")?;
    }
    if cfg!(target_os = "linux") {
        if let Some(model) = read_proc("/proc/cpuinfo")
            .as_deref()
            .and_then(processor_model)
        {
            writeln!(out, "{:<16}{}", "processor", escape_bytes(model))?;
        }
        if let Some(bytes) = read_proc("/proc/meminfo").as_deref().and_then(memory_total) {
            write_bytes(out, "physical-memory", bytes)?;
        }
    }
    Ok(())
}

fn main() {
    let args = TOOL.args();
    let json = match args.as_slice() {
        [] => false,
        [flag] if flag == "--json" => true,
        _ => TOOL.usage(),
    };
    let info = uname().unwrap_or_else(|error| TOOL.fail(format!("uname: {error}")));
    let processors = sysconf(libc::_SC_NPROCESSORS_ONLN);
    let page_size = sysconf(libc::_SC_PAGESIZE);
    let mut out = BufWriter::new(io::stdout().lock());
    let result = if json {
        json_report(&mut out, &info, processors, page_size)
    } else {
        text_report(&mut out, &info, processors, page_size)
    };
    if result.and_then(|()| out.flush()).is_err() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_files() {
        let cpuinfo =
            b"processor\t: 0\nmodel name\t: Example CPU @ 2.0GHz\r\nmodel name\t: second\n";
        assert_eq!(
            processor_model(cpuinfo),
            Some(&b" Example CPU @ 2.0GHz"[..])
        );
        assert_eq!(
            processor_model(b"Hardware\t: BCM2835\n"),
            Some(&b" BCM2835"[..])
        );
        assert_eq!(processor_model(b"model name without colon\n"), None);
        assert_eq!(
            memory_total(b"MemTotal:       16384 kB\nMemFree: 1 kB\n"),
            Some(16_777_216)
        );
        assert_eq!(memory_total(b"MemFree: 1 kB\n"), None);
        assert_eq!(memory_total(b"MemTotal: 99999999999999999999 kB\n"), None);
        assert_eq!(memory_total(b"MemTotal: 18014398509481984 kB\n"), None);
    }

    #[test]
    fn formats() {
        assert_eq!(utc_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_timestamp(1_796_000_000), "2026-11-30T00:53:20Z");
        assert_eq!(utc_timestamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(json_string(b"a\"b\\\x01"), "\"a\\\"b\\\\\\u0001\"");
        let mut out = Vec::new();
        write_bytes(&mut out, "physical-memory", 1_073_741_824).unwrap();
        assert_eq!(out, b"physical-memory  1073741824 bytes (1.00 GiB)\n");
    }
}
