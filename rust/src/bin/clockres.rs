//! Report the resolution of the POSIX clocks via clock_getres(2).

use pydev::cli::Tool;
use std::io::{self, BufWriter, Write};

const TOOL: Tool = Tool {
    name: "clockres",
    usage: "",
    about: "Print the resolution reported by clock_getres(2) for the realtime, monotonic, process-CPU and \
thread-CPU clocks. This is the operating system's clock granularity, not scheduling latency.",
};

const CLOCKS: [(&str, libc::clockid_t); 4] = [
    ("realtime", libc::CLOCK_REALTIME),
    ("monotonic", libc::CLOCK_MONOTONIC),
    ("process-cpu", libc::CLOCK_PROCESS_CPUTIME_ID),
    ("thread-cpu", libc::CLOCK_THREAD_CPUTIME_ID),
];

fn resolution(clock: libc::clockid_t) -> io::Result<(libc::time_t, libc::c_long)> {
    let mut value = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `value` is a valid, writable timespec for the duration of the call.
    let status = unsafe { libc::clock_getres(clock, &mut value) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((value.tv_sec, value.tv_nsec))
}

/// `strerror` text without the " (os error N)" suffix Rust appends.
fn describe(error: &io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error ") {
        Some(position) => text.get(..position).unwrap_or(&text).to_owned(),
        None => text,
    }
}

fn main() {
    let args = TOOL.args();
    if !args.is_empty() {
        TOOL.usage();
    }
    let mut failures = 0;
    let mut out = BufWriter::new(io::stdout().lock());
    for (name, clock) in CLOCKS {
        let line = match resolution(clock) {
            Ok((seconds, nanoseconds)) => format!("{name:<12} {seconds}.{nanoseconds:09} seconds"),
            Err(error) => {
                failures += 1;
                format!("{name:<12} unavailable ({})", describe(&error))
            }
        };
        if writeln!(out, "{line}").is_err() {
            std::process::exit(1);
        }
    }
    if out.flush().is_err() {
        std::process::exit(1);
    }
    std::process::exit(if failures == 0 { 0 } else { 1 });
}
