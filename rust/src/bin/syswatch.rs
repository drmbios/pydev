//! Bounded Linux CPU, memory, load, disk and network monitor.

use pydev::cli::Tool;

const TOOL: Tool = Tool {
    name: "syswatch",
    usage: "[--interval SEC] [--count N] [--log DIR] | --sar TEXT_FILE",
    about: "Show CPU, memory, network, disk and load figures sampled from Linux /proc every SEC \
            seconds (1-86400, default 1) for N samples (1-86400, default: until interrupted). \
            --log appends CSV files to DIR, which must be a real directory, not a symbolic link. \
            --sar prints a saved sar text report (regular file up to 16 MiB, symbolic links \
            refused) with non-printable bytes replaced by '?'.",
};

/// Ceiling for every text input, identical to `TEXT_LIMIT` in the C edition.
const TEXT_LIMIT: u64 = 16 * 1024 * 1024;

/// Parse an unsigned decimal token as `sscanf("%llu")` would after it has
/// been isolated: digits only, `None` on anything else or on overflow.
fn number(token: &str) -> Option<u64> {
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    token.parse().ok()
}

/// CPU totals from the first line of `/proc/stat`: `(total, idle)`.
fn parse_cpu(text: &str) -> Option<(u64, u64)> {
    let first = text.lines().next()?;
    let rest = first.strip_prefix("cpu")?;
    let mut values = [0u64; 10];
    let mut count = 0;
    for token in rest.split_whitespace().take(10) {
        match (number(token), values.get_mut(count)) {
            (Some(value), Some(slot)) => *slot = value,
            _ => break,
        }
        count += 1;
    }
    if count < 4 {
        return None;
    }
    // guest/guest_nice are already included in user/nice.
    let total = values
        .iter()
        .take(count.min(8))
        .fold(0u64, |sum, value| sum.saturating_add(*value));
    Some((total, values[3].saturating_add(values[4])))
}

/// `(MemTotal, MemAvailable)` in KiB from `/proc/meminfo`.
fn parse_memory(text: &str) -> Option<(u64, u64)> {
    let (mut total, mut available) = (None, None);
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let (Some(key), Some(value)) = (fields.next(), fields.next().and_then(number)) else {
            continue;
        };
        match key {
            "MemTotal:" => total = Some(value),
            "MemAvailable:" => available = Some(value),
            _ => {}
        }
        if total.is_some() && available.is_some() {
            break;
        }
    }
    Some((total?, available?))
}

/// Received and transmitted bytes of every interface except `lo`.
fn parse_network(text: &str) -> (u64, u64) {
    let (mut rx, mut tx) = (0u64, 0u64);
    for line in text.lines().skip(2) {
        let Some((name, counters)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim_start();
        if name.is_empty() || name == "lo" {
            continue;
        }
        let fields: Vec<&str> = counters.split_whitespace().take(9).collect();
        if let (Some(received), Some(sent)) = (
            fields.first().and_then(|v| number(v)),
            fields.get(8).and_then(|v| number(v)),
        ) {
            rx = rx.saturating_add(received);
            tx = tx.saturating_add(sent);
        }
    }
    (rx, tx)
}

/// Read and written sectors of every block device except RAM (1) and loop (7) disks.
/// Whole disks appear in /sys/block; partitions only below their disk, so
/// counting partitions too would add the same I/O twice. Without /sys every
/// device but RAM (1) and loop (7) disks is counted, as in the C edition.
fn whole_disk(name: &str) -> bool {
    if name.is_empty() || name.len() > 100 || name == "." || name == ".." {
        return false;
    }
    let sysfs = name.replace('/', "!");
    std::fs::symlink_metadata(format!("/sys/block/{sysfs}")).is_ok()
        || std::fs::symlink_metadata("/sys/block").is_err()
}

fn parse_disk(text: &str) -> (u64, u64) {
    parse_disk_filtered(text, whole_disk)
}

fn parse_disk_filtered(text: &str, whole_disk: impl Fn(&str) -> bool) -> (u64, u64) {
    let (mut read, mut written) = (0u64, 0u64);
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().take(10).collect();
        if fields.len() < 10 {
            continue;
        }
        let major = fields
            .first()
            .and_then(|v| number(v))
            .and_then(|v| u32::try_from(v).ok());
        let numeric = [1usize, 3, 4, 5, 6, 7, 8, 9]
            .iter()
            .all(|&index| fields.get(index).and_then(|v| number(v)).is_some());
        let (Some(major), true) = (major, numeric) else {
            continue;
        };
        if major == 1 || major == 7 || !whole_disk(fields.get(2).copied().unwrap_or("")) {
            continue;
        }
        read = read.saturating_add(fields.get(5).and_then(|v| number(v)).unwrap_or(0));
        written = written.saturating_add(fields.get(9).and_then(|v| number(v)).unwrap_or(0));
    }
    (read, written)
}

/// `(load1, total processes)` from `/proc/loadavg`.
fn parse_load(text: &str) -> Option<(f64, u32)> {
    let mut fields = text.split_whitespace();
    let load1: f64 = fields.next()?.parse().ok()?;
    if !load1.is_finite() {
        return None;
    }
    fields.next()?.parse::<f64>().ok()?;
    fields.next()?.parse::<f64>().ok()?;
    let (_, processes) = fields.next()?.split_once('/')?;
    let processes = u32::try_from(number(processes)?).ok()?;
    Some((load1, processes))
}

fn delta(current: u64, previous: u64) -> u64 {
    current.saturating_sub(previous)
}

fn sectors_per_second(current: u64, previous: u64, interval: u64) -> u64 {
    delta(current, previous).saturating_mul(512) / interval.max(1)
}

fn bar_line(label: &str, percentage: f64) -> String {
    let percentage = if percentage.is_nan() {
        0.0
    } else {
        percentage.clamp(0.0, 100.0)
    };
    let filled = (percentage / 5.0 + 0.5) as usize;
    let bar: String = (0..20)
        .map(|index| if index < filled { '#' } else { '.' })
        .collect();
    format!("{label:<7} [{bar}] {percentage:6.2}%")
}

/// Keep tab, newline and printable ASCII; everything else becomes `?`.
fn sar_safe(bytes: &[u8]) -> Vec<u8> {
    bytes
        .iter()
        .map(|&byte| {
            if byte == b'\t' || byte == b'\n' || (0x20..=0x7e).contains(&byte) {
                byte
            } else {
                b'?'
            }
        })
        .collect()
}

#[cfg(target_os = "linux")]
mod monitor {
    use super::*;
    use std::ffi::{CString, OsStr, OsString};
    use std::fs::{File, OpenOptions};
    use std::io::{self, BufWriter, Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    use std::path::Path;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[derive(Clone, Copy, Default)]
    struct Sample {
        cpu_total: u64,
        cpu_idle: u64,
        mem_total_kb: u64,
        mem_available_kb: u64,
        net_rx: u64,
        net_tx: u64,
        disk_read_sectors: u64,
        disk_write_sectors: u64,
        load1: f64,
        processes: u32,
    }

    /// Read a /proc text file without following links, bounded by `TEXT_LIMIT`.
    fn read_proc(path: &str) -> Option<String> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)
            .ok()?;
        let mut data = Vec::new();
        file.take(TEXT_LIMIT + 1).read_to_end(&mut data).ok()?;
        if data.len() as u64 > TEXT_LIMIT {
            return None;
        }
        Some(String::from_utf8_lossy(&data).into_owned())
    }

    fn take_sample() -> Option<Sample> {
        let (cpu_total, cpu_idle) = parse_cpu(&read_proc("/proc/stat")?)?;
        let (mem_total_kb, mem_available_kb) = parse_memory(&read_proc("/proc/meminfo")?)?;
        let (net_rx, net_tx) = parse_network(&read_proc("/proc/net/dev")?);
        let (disk_read_sectors, disk_write_sectors) = parse_disk(&read_proc("/proc/diskstats")?);
        let (load1, processes) = parse_load(&read_proc("/proc/loadavg")?)?;
        Some(Sample {
            cpu_total,
            cpu_idle,
            mem_total_kb,
            mem_available_kb,
            net_rx,
            net_tx,
            disk_read_sectors,
            disk_write_sectors,
            load1,
            processes,
        })
    }

    fn write_out(out: &mut impl Write, bytes: &[u8]) {
        if out.write_all(bytes).is_err() {
            std::process::exit(1);
        }
    }

    fn show_sar(path: &OsStr) -> ! {
        fn refused() -> ! {
            TOOL.fail("SAR input must be a regular text file up to 16 MiB")
        }
        let (file, _) = pydev::input::open_checked(Path::new(path), TEXT_LIMIT, false)
            .unwrap_or_else(|_| refused());
        let mut out = BufWriter::new(io::stdout().lock());
        write_out(
            &mut out,
            format!("SAR report: {}\n", pydev::text::escape_os(path)).as_bytes(),
        );
        let mut reader = file.take(TEXT_LIMIT + 1);
        let mut buffer = [0u8; 4096];
        let mut total: u64 = 0;
        loop {
            let length = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(length) => length,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    let _ = out.flush();
                    TOOL.fail(format!("cannot read SAR input: {error}"));
                }
            };
            total = total.saturating_add(length as u64);
            if total > TEXT_LIMIT {
                let _ = out.flush();
                refused();
            }
            write_out(
                &mut out,
                &sar_safe(buffer.get(..length).unwrap_or_default()),
            );
        }
        if out.flush().is_err() {
            std::process::exit(1);
        }
        std::process::exit(0);
    }

    struct Logs {
        files: Vec<BufWriter<File>>,
    }

    const LOGS: [(&str, &str); 5] = [
        ("cpu.csv", "time,cpu_percent\n"),
        ("memory.csv", "time,used_kb,total_kb,percent\n"),
        ("network.csv", "time,rx_bytes_per_sec,tx_bytes_per_sec\n"),
        ("disk.csv", "time,read_bytes_per_sec,write_bytes_per_sec\n"),
        ("load.csv", "time,load1,processes\n"),
    ];

    /// Create (0700) or reuse DIR, refusing anything that is not a real directory,
    /// then create each CSV file relative to that directory handle with O_NOFOLLOW
    /// and mode 0600 so neither the directory nor a log file can be a symlink.
    fn open_logs(directory: &OsStr) -> Logs {
        if let Err(error) = std::fs::DirBuilder::new().mode(0o700).create(directory) {
            if error.kind() != io::ErrorKind::AlreadyExists {
                TOOL.fail(format!("log directory: {error}"));
            }
        }
        fn refused() -> ! {
            TOOL.fail("log target must be a real directory")
        }
        let handle = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(directory)
            .unwrap_or_else(|_| refused());
        if !handle.metadata().map(|meta| meta.is_dir()).unwrap_or(false) {
            refused();
        }
        fn unsafe_open() -> ! {
            TOOL.fail("cannot safely open log files")
        }
        let mut files = Vec::with_capacity(LOGS.len());
        for (name, header) in LOGS {
            let name = CString::new(name).unwrap_or_else(|_| unsafe_open());
            let flags = libc::O_WRONLY
                | libc::O_CREAT
                | libc::O_APPEND
                | libc::O_CLOEXEC
                | libc::O_NOFOLLOW
                | libc::O_NONBLOCK;
            // SAFETY: openat with a valid directory descriptor and NUL-terminated name.
            let descriptor = unsafe {
                libc::openat(
                    handle.as_raw_fd(),
                    name.as_ptr(),
                    flags,
                    0o600 as libc::c_uint,
                )
            };
            if descriptor < 0 {
                unsafe_open();
            }
            // SAFETY: `descriptor` was just returned by openat and is owned by nothing else.
            let file = unsafe { File::from_raw_fd(descriptor) };
            let meta = file.metadata().unwrap_or_else(|_| unsafe_open());
            if !meta.is_file() {
                unsafe_open();
            }
            let mut writer = BufWriter::new(file);
            if meta.len() == 0
                && writer
                    .write_all(header.as_bytes())
                    .and_then(|()| writer.flush())
                    .is_err()
            {
                unsafe_open();
            }
            files.push(writer);
        }
        Logs { files }
    }

    impl Logs {
        fn write(&mut self, lines: [String; 5]) {
            for (file, line) in self.files.iter_mut().zip(lines) {
                if file
                    .write_all(line.as_bytes())
                    .and_then(|()| file.flush())
                    .is_err()
                {
                    TOOL.fail("cannot write log files");
                }
            }
        }
    }

    fn parse_option(value: Option<&OsString>) -> u64 {
        value
            .and_then(|value| value.to_str())
            .and_then(|value| pydev::cli::parse_range(value, 1, 86_400))
            .unwrap_or_else(|| TOOL.usage_error("invalid numeric option"))
    }

    pub fn run(args: Vec<OsString>) -> i32 {
        let mut interval: u64 = 1;
        let mut count: u64 = 0;
        let mut log_directory: Option<OsString> = None;
        let mut index = 0;
        while let Some(arg) = args.get(index) {
            let value = args.get(index + 1);
            let option = arg.to_str().unwrap_or("");
            match (option, value) {
                ("--sar", Some(path)) => show_sar(path),
                ("--interval", Some(_)) => interval = parse_option(value),
                ("--count", Some(_)) => count = parse_option(value),
                ("--log", Some(path)) => log_directory = Some(path.clone()),
                _ => TOOL.usage(),
            }
            index += 2;
        }
        let mut logs = log_directory.as_deref().map(open_logs);
        let mut previous =
            take_sample().unwrap_or_else(|| TOOL.fail("cannot read Linux /proc metrics"));
        let mut out = BufWriter::new(io::stdout().lock());
        let mut iteration: u64 = 0;
        while count == 0 || iteration < count {
            std::thread::sleep(Duration::from_secs(interval));
            let Some(current) = take_sample() else {
                let _ = out.flush();
                TOOL.fail("cannot read Linux /proc metrics");
            };
            let total_delta = delta(current.cpu_total, previous.cpu_total);
            let idle_delta = delta(current.cpu_idle, previous.cpu_idle).min(total_delta);
            let cpu_percent = if total_delta == 0 {
                0.0
            } else {
                100.0 * (total_delta - idle_delta) as f64 / total_delta as f64
            };
            let used_kb = current
                .mem_total_kb
                .saturating_sub(current.mem_available_kb);
            let memory_percent = if current.mem_total_kb == 0 {
                0.0
            } else {
                100.0 * used_kb as f64 / current.mem_total_kb as f64
            };
            let rx_rate = delta(current.net_rx, previous.net_rx) / interval;
            let tx_rate = delta(current.net_tx, previous.net_tx) / interval;
            let read_rate = sectors_per_second(
                current.disk_read_sectors,
                previous.disk_read_sectors,
                interval,
            );
            let write_rate = sectors_per_second(
                current.disk_write_sectors,
                previous.disk_write_sectors,
                interval,
            );
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs());
            let screen = format!(
                "\x1b[2J\x1b[Hsyswatch  load {:.2}  processes {}\n{}\n{}\nNetwork RX {rx_rate} B/s  TX {tx_rate} B/s\n\
                 Disk    R  {read_rate} B/s  W  {write_rate} B/s\n",
                current.load1,
                current.processes,
                bar_line("CPU", cpu_percent),
                bar_line("Memory", memory_percent),
            );
            write_out(&mut out, screen.as_bytes());
            if out.flush().is_err() {
                std::process::exit(1);
            }
            if let Some(logs) = logs.as_mut() {
                logs.write([
                    format!("{now},{cpu_percent:.2}\n"),
                    format!(
                        "{now},{used_kb},{},{memory_percent:.2}\n",
                        current.mem_total_kb
                    ),
                    format!("{now},{rx_rate},{tx_rate}\n"),
                    format!("{now},{read_rate},{write_rate}\n"),
                    format!("{now},{:.2},{}\n", current.load1, current.processes),
                ]);
            }
            previous = current;
            iteration += 1;
        }
        0
    }
}

#[cfg(target_os = "linux")]
fn main() {
    let args = TOOL.args();
    std::process::exit(monitor::run(args));
}

#[cfg(not(target_os = "linux"))]
fn main() {
    let _ = TOOL.args();
    TOOL.fail("supported on Linux only");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat() {
        let text = "cpu  10 2 3 40 5 1 1 0 7 7\ncpu0 1 2 3 4\n";
        assert_eq!(parse_cpu(text), Some((62, 45)));
        assert_eq!(parse_cpu("cpu 1 2 3\n"), None);
        assert_eq!(parse_cpu("intr 1 2 3 4\n"), None);
        assert_eq!(
            parse_cpu("cpu 18446744073709551615 1 1 1\n"),
            Some((u64::MAX, 1))
        );
    }

    #[test]
    fn parses_meminfo() {
        let text = "MemTotal:  1000 kB\nMemFree: 10 kB\nMemAvailable:  600 kB\n";
        assert_eq!(parse_memory(text), Some((1000, 600)));
        assert_eq!(parse_memory("MemTotal: 5 kB\n"), None);
    }

    #[test]
    fn parses_net_dev() {
        let text = "Inter-|\n face |\n    lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0\n  eth0: 7 1 0 0 0 0 0 0 9 1 0 0 0 0 0 0\nbad line\n";
        assert_eq!(parse_network(text), (7, 9));
    }

    #[test]
    fn parses_diskstats() {
        let text = "   7 0 loop0 1 0 50 0 1 0 50\n   8 0 sda 1 0 10 0 2 0 20 0 0\n 8 1 sdb x 0 1 0 1 0 1\n";
        assert_eq!(parse_disk_filtered(text, |_| true), (10, 20));
        assert_eq!(parse_disk_filtered(text, |name| name != "sda"), (0, 0));
    }

    #[test]
    fn parses_loadavg() {
        assert_eq!(parse_load("0.50 0.40 0.30 2/345 999\n"), Some((0.5, 345)));
        assert_eq!(parse_load("nan 0 0 1/2 3"), None);
        assert_eq!(parse_load("garbage"), None);
    }

    #[test]
    fn bars_and_rates() {
        assert_eq!(
            bar_line("CPU", 50.0),
            "CPU     [##########..........]  50.00%"
        );
        assert_eq!(
            bar_line("Memory", 150.0),
            "Memory  [####################] 100.00%"
        );
        assert_eq!(sectors_per_second(u64::MAX, 0, 1), u64::MAX);
        assert_eq!(sectors_per_second(10, 20, 1), 0);
        assert_eq!(sar_safe(b"a\tb\x01\xff\n"), b"a\tb??\n");
    }
}
