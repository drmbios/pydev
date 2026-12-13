//! Read-only, bounded threat-indicator scanner (Rust port of `c/antivermis.c`).
//!
//! Findings are evidence for investigation, not proof that malware is or is
//! not present. Traversal is anchored on directory descriptors (`openat` /
//! `fstatat` with `AT_SYMLINK_NOFOLLOW`) and never follows symbolic links.
//! The Rust edition has no HTTP client, so it behaves like the C edition built
//! without libcurl: database updating is unavailable.

use pydev::cli::Tool;
use pydev::sha256::{self, Sha256};
use std::ffi::{c_int, CStr, CString, OsString};
use std::fs::File;
use std::io::{self, BufWriter, ErrorKind, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const TOOL: Tool = Tool {
    name: "antivermis",
    usage: "[--json] [--db FILE] [--max-files N] [--max-bytes MiB] [--system] PATH...\n       \
antivermis --check-update MANIFEST_URL DATABASE\n       antivermis --update-db MANIFEST_URL DATABASE\n       \
antivermis --update-capability",
    about: "Scan files and directories read-only for threat indicators: the EICAR test file, \
SHA-256 signatures from an optional database (plain 'HASH LABEL' lines or ClamAV-style \
'HASH:SIZE:LABEL' lines), risky permissions, executables in temporary or persistence locations, \
dynamic-loader preloading, and compound miner/dropper strings. Symbolic links and special files \
are skipped, never followed. Limits: --max-files entries (default 100000, at most 1000000), \
--max-bytes MiB per file (default 32, at most 64), 1 GiB in total, 64 directory levels and 10000 \
findings. --system also scans standard persistence and temporary locations. Exit status: 0 no \
findings, 1 findings, 2 usage error or incomplete scan. Database updates are unavailable in this \
build (no HTTP client). No findings does not prove that a file or host is safe.",
};

const MAX_SIGNATURES: usize = 4096;
const LABEL_SIZE: usize = 96;
const PATH_SIZE: usize = 4096;
const MAX_DEPTH: u32 = 64;
const HARD_MAX_FILES: i64 = 1_000_000;
const DEFAULT_FILES: u64 = 100_000;
const DEFAULT_FILE_BYTES: u64 = 32 * 1024 * 1024;
const TOTAL_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_FINDINGS: u64 = 10_000;
const DATABASE_LIMIT: u64 = pydev::MAX_INPUT;
const READ_CHUNK: usize = 8192;
const CARRY: usize = 256;
const EICAR_SHA256: &str = "275a021bbfb6489e54d471899f7db9d1663fc695ec2fe2a2c4538aabf651fd0f";

const FLAG_STRATUM: u32 = 1 << 0;
const FLAG_XMRIG: u32 = 1 << 1;
const FLAG_DONATE: u32 = 1 << 2;
const FLAG_CURL: u32 = 1 << 3;
const FLAG_WGET: u32 = 1 << 4;
const FLAG_PIPE_SH: u32 = 1 << 5;
const FLAG_CHMOD: u32 = 1 << 6;
const FLAG_NOHUP: u32 = 1 << 7;

// ---------------------------------------------------------------------------
// Small helpers

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

/// C `isspace` in the "C" locale.
fn is_c_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Emulates C `strtol(text, &end, 10)` with full-consumption and range checks,
/// as `parse_long` in `c/common.c` does.
fn parse_c_long(text: &[u8], minimum: i64, maximum: i64) -> Option<i64> {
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
    let mut value: i64 = 0;
    for &digit in digits {
        let digit = i64::from(digit - b'0');
        value = value.checked_mul(10)?;
        value = if negative {
            value.checked_sub(digit)?
        } else {
            value.checked_add(digit)?
        };
    }
    (minimum..=maximum).contains(&value).then_some(value)
}

/// Emulates C `strtoull(text, &end, 10)` requiring the whole string to be
/// consumed (leading whitespace and a sign are accepted; '-' negates modulo
/// 2^64 exactly like the C library).
fn parse_c_ull(text: &[u8]) -> Option<u64> {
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
            .checked_mul(10)?
            .checked_add(u64::from(digit - b'0'))?;
    }
    Some(if negative {
        value.wrapping_neg()
    } else {
        value
    })
}

/// Text-mode rendering used by the C edition: non-printable bytes become '?'.
fn safe_text(bytes: &[u8]) -> String {
    pydev::text::question_marks(bytes)
}

/// JSON string with the C edition's escaping (`\"`, `\\`, `\u00NN`).
fn json_string(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() + 2);
    output.push('"');
    for &byte in bytes {
        match byte {
            b'"' | b'\\' => {
                output.push('\\');
                output.push(char::from(byte));
            }
            0x20..=0x7e => output.push(char::from(byte)),
            _ => output.push_str(&format!("\\u{byte:04x}")),
        }
    }
    output.push('"');
    output
}

/// Days since 1970-01-01 to a proleptic Gregorian (year, month, day).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn format_utc(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_secs()).ok())
        .unwrap_or(0)
}

fn utc_timestamp() -> String {
    format_utc(unix_seconds())
}

// ---------------------------------------------------------------------------
// Thin, checked wrappers around the descriptor-based libc calls.

fn stat_fd(descriptor: c_int) -> Option<libc::stat> {
    let mut info = MaybeUninit::<libc::stat>::uninit();
    // SAFETY: descriptor is an open descriptor owned by the caller and
    // info.as_mut_ptr() points to writable storage for one `struct stat`.
    let result = unsafe { libc::fstat(descriptor, info.as_mut_ptr()) };
    if result != 0 {
        return None;
    }
    // SAFETY: fstat returned 0, so it fully initialized the structure.
    Some(unsafe { info.assume_init() })
}

fn stat_at(parent: c_int, name: &CStr) -> Option<libc::stat> {
    let mut info = MaybeUninit::<libc::stat>::uninit();
    // SAFETY: parent is AT_FDCWD or a directory descriptor kept open by the
    // caller, name is NUL-terminated, and info points to writable storage.
    let result = unsafe {
        libc::fstatat(
            parent,
            name.as_ptr(),
            info.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if result != 0 {
        return None;
    }
    // SAFETY: fstatat returned 0, so it fully initialized the structure.
    Some(unsafe { info.assume_init() })
}

fn open_at(parent: c_int, name: &CStr) -> Option<OwnedFd> {
    let flags = libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    // SAFETY: parent is AT_FDCWD or a live directory descriptor and name is
    // NUL-terminated; openat does not retain either pointer.
    let descriptor = unsafe { libc::openat(parent, name.as_ptr(), flags) };
    if descriptor < 0 {
        return None;
    }
    // SAFETY: openat just returned this new descriptor, owned by nobody else.
    Some(unsafe { OwnedFd::from_raw_fd(descriptor) })
}

/// Close a descriptor and report whether `close` succeeded.
fn close_checked(descriptor: OwnedFd) -> bool {
    let raw = descriptor.into_raw_fd();
    // SAFETY: raw was released from an OwnedFd, so it is open and closed exactly once here.
    unsafe { libc::close(raw) == 0 }
}

/// An open directory stream created from a descriptor with `fdopendir`.
struct Directory {
    stream: *mut libc::DIR,
}

impl Directory {
    fn from_fd(descriptor: OwnedFd) -> Option<Self> {
        // SAFETY: the descriptor is open; on success the stream takes ownership of it.
        let stream = unsafe { libc::fdopendir(descriptor.as_raw_fd()) };
        if stream.is_null() {
            // fdopendir failed: the descriptor is still ours and is closed on drop.
            return None;
        }
        // The stream now owns the descriptor; do not close it twice.
        let _ = descriptor.into_raw_fd();
        Some(Self { stream })
    }

    fn fd(&self) -> c_int {
        // SAFETY: stream is a live DIR* (closed only in close/drop).
        unsafe { libc::dirfd(self.stream) }
    }

    /// Next entry name; `None` at the end of the stream or on a read error
    /// (as `readdir` returning NULL ends the C loop).
    fn next_name(&mut self) -> Option<CString> {
        // SAFETY: stream is a live DIR*; readdir returns NULL or a pointer to
        // an entry that stays valid until the next readdir/closedir call.
        let entry = unsafe { libc::readdir(self.stream) };
        if entry.is_null() {
            return None;
        }
        // SAFETY: entry is non-null and d_name is a NUL-terminated array inside
        // it; the name is copied before the stream is used again.
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        Some(name.to_owned())
    }

    fn close(mut self) -> bool {
        let stream = std::mem::replace(&mut self.stream, std::ptr::null_mut());
        // SAFETY: stream is the live DIR* taken out of self, closed exactly once.
        unsafe { libc::closedir(stream) == 0 }
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        if !self.stream.is_null() {
            // SAFETY: stream is a live DIR* that was not closed explicitly.
            unsafe { libc::closedir(self.stream) };
        }
    }
}

// ---------------------------------------------------------------------------
// Signature database

#[derive(Debug, Clone, PartialEq, Eq)]
struct Signature {
    hash: [u8; 64],
    label: Vec<u8>,
    file_size: u64,
    any_size: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum DatabaseError {
    Unreadable,
    Nul,
    MalformedClam,
    InvalidSize,
    MalformedLine,
    Invalid,
    Duplicate,
}

impl DatabaseError {
    fn message(&self) -> &'static str {
        match self {
            Self::Unreadable => {
                "signature database must be a stable regular non-symlink file up to 16 MiB"
            }
            Self::Nul => "signature database contains binary NUL data",
            Self::MalformedClam => "malformed ClamAV hash signature",
            Self::InvalidSize => "invalid signature file size",
            Self::MalformedLine => "malformed signature line",
            Self::Invalid => "invalid or excessive signature database",
            Self::Duplicate => "duplicate signature hash",
        }
    }
}

/// Read the whole database: a stable regular non-symlink file of at most 16 MiB.
fn read_database(path: &OsString) -> Option<Vec<u8>> {
    let name = CString::new(path.as_bytes()).ok()?;
    let descriptor = open_at(libc::AT_FDCWD, &name)?;
    let before = stat_fd(descriptor.as_raw_fd())?;
    if before.st_mode & libc::S_IFMT != libc::S_IFREG {
        return None;
    }
    let wanted = u64::try_from(before.st_size)
        .ok()
        .filter(|&size| size <= DATABASE_LIMIT)?;
    let wanted = usize::try_from(wanted).ok()?;
    let mut file = File::from(descriptor);
    let mut data = vec![0u8; wanted];
    let mut used = 0usize;
    while used < wanted {
        match file.read(&mut data[used..]) {
            Ok(0) => return None,
            Ok(amount) => used += amount,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    let mut extra = [0u8; 1];
    let extra_read = loop {
        match file.read(&mut extra) {
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            other => break other,
        }
    };
    let after = stat_fd(file.as_raw_fd());
    let closed = close_checked(OwnedFd::from(file));
    let after = after?;
    if !matches!(extra_read, Ok(0))
        || !closed
        || before.st_dev != after.st_dev
        || before.st_ino != after.st_ino
        || before.st_size != after.st_size
    {
        return None;
    }
    Some(data)
}

fn valid_hash(text: &[u8]) -> bool {
    text.len() == 64 && text.iter().all(u8::is_ascii_hexdigit)
}

fn trim_leading_blanks(mut text: &[u8]) -> &[u8] {
    while let [b' ' | b'\t', rest @ ..] = text {
        text = rest;
    }
    text
}

/// Parse a database exactly like `load_database` in the C edition.
fn parse_database(data: &[u8]) -> Result<Vec<Signature>, DatabaseError> {
    if data.contains(&0) {
        return Err(DatabaseError::Nul);
    }
    let mut signatures: Vec<Signature> = Vec::new();
    // strtok_r with "\n" never yields empty tokens.
    for raw in data
        .split(|&byte| byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let line = match raw.iter().position(|&byte| byte == b'\r') {
            Some(position) => &raw[..position],
            None => raw,
        };
        let line = trim_leading_blanks(line);
        if line.is_empty() || line[0] == b'#' {
            continue;
        }
        let (hash, label, file_size, any_size) = match line.iter().position(|&byte| byte == b':') {
            Some(64) => {
                let rest = &line[65..];
                let Some(second) = rest.iter().position(|&byte| byte == b':') else {
                    return Err(DatabaseError::MalformedClam);
                };
                let size_text = &rest[..second];
                let label = &rest[second + 1..];
                if size_text == b"*" {
                    (&line[..64], label, 0, true)
                } else {
                    let size = parse_c_ull(size_text).ok_or(DatabaseError::InvalidSize)?;
                    (&line[..64], label, size, false)
                }
            }
            _ => {
                let Some(end) = line.iter().position(|&byte| byte == b' ' || byte == b'\t') else {
                    return Err(DatabaseError::MalformedLine);
                };
                (&line[..end], trim_leading_blanks(&line[end + 1..]), 0, true)
            }
        };
        if !valid_hash(hash)
            || label.is_empty()
            || label.len() >= LABEL_SIZE
            || signatures.len() >= MAX_SIGNATURES
        {
            return Err(DatabaseError::Invalid);
        }
        let mut lowered = [0u8; 64];
        for (slot, byte) in lowered.iter_mut().zip(hash) {
            *slot = byte.to_ascii_lowercase();
        }
        signatures.push(Signature {
            hash: lowered,
            label: label.to_vec(),
            file_size,
            any_size,
        });
    }
    signatures.sort_by_key(|signature| signature.hash);
    if signatures
        .windows(2)
        .any(|pair| pair[0].hash == pair[1].hash)
    {
        return Err(DatabaseError::Duplicate);
    }
    Ok(signatures)
}

fn load_database(path: &OsString) -> Result<Vec<Signature>, DatabaseError> {
    let data = read_database(path).ok_or(DatabaseError::Unreadable)?;
    parse_database(&data)
}

fn signature_label<'a>(
    signatures: &'a [Signature],
    hash: &[u8],
    file_size: u64,
) -> Option<&'a [u8]> {
    let index = signatures
        .binary_search_by(|signature| signature.hash.as_slice().cmp(hash))
        .ok()?;
    let signature = signatures.get(index)?;
    (signature.any_size || signature.file_size == file_size).then_some(signature.label.as_slice())
}

// ---------------------------------------------------------------------------
// Content and path rules

fn persistence_path(path: &[u8]) -> bool {
    [
        &b"/LaunchAgents/"[..],
        b"/LaunchDaemons/",
        b"/systemd/system/",
        b"/cron.d/",
        b"/.config/autostart/",
        b"/.config/systemd/user/",
    ]
    .iter()
    .any(|part| contains(path, part))
}

fn suspicious_double_extension(path: &[u8]) -> bool {
    const DECOYS: [&[u8]; 7] = [
        b".pdf.", b".jpg.", b".jpeg.", b".png.", b".doc.", b".docx.", b".txt.",
    ];
    if path.len() >= PATH_SIZE {
        return false;
    }
    let lowered = path.to_ascii_lowercase();
    DECOYS.iter().any(|decoy| contains(&lowered, decoy))
}

fn inspect_text(data: &[u8], mut flags: u32) -> u32 {
    let mut normalized = [0u8; READ_CHUNK + CARRY];
    let length = data.len().min(normalized.len());
    for (slot, &byte) in normalized.iter_mut().zip(&data[..length]) {
        *slot = if (0x20..=0x7e).contains(&byte) {
            byte.to_ascii_lowercase()
        } else {
            b' '
        };
    }
    let text = &normalized[..length];
    if contains(text, b"stratum+tcp://") || contains(text, b"stratum+ssl://") {
        flags |= FLAG_STRATUM;
    }
    if contains(text, b"xmrig") {
        flags |= FLAG_XMRIG;
    }
    if contains(text, b"--donate-level") {
        flags |= FLAG_DONATE;
    }
    if contains(text, b"curl ") {
        flags |= FLAG_CURL;
    }
    if contains(text, b"wget ") {
        flags |= FLAG_WGET;
    }
    if contains(text, b"| sh") || contains(text, b"|sh") || contains(text, b"| bash") {
        flags |= FLAG_PIPE_SH;
    }
    if contains(text, b"chmod +x") {
        flags |= FLAG_CHMOD;
    }
    if contains(text, b"nohup ") {
        flags |= FLAG_NOHUP;
    }
    flags
}

// ---------------------------------------------------------------------------
// Scanner

struct Scanner<W: Write> {
    out: W,
    signatures: Vec<Signature>,
    files: u64,
    directories: u64,
    entries: u64,
    bytes: u64,
    findings: u64,
    skipped: u64,
    errors: u64,
    max_files: u64,
    max_file_bytes: u64,
    limit_hit: bool,
    json_output: bool,
}

impl<W: Write> Scanner<W> {
    fn new(out: W) -> Self {
        Self {
            out,
            signatures: Vec::new(),
            files: 0,
            directories: 0,
            entries: 0,
            bytes: 0,
            findings: 0,
            skipped: 0,
            errors: 0,
            max_files: DEFAULT_FILES,
            max_file_bytes: DEFAULT_FILE_BYTES,
            limit_hit: false,
            json_output: false,
        }
    }

    /// Write to stdout; a failed write (e.g. a closed pipe) ends the scan
    /// with status 2, which means "incomplete" for this tool.
    fn emit(&mut self, text: &str) {
        if self.out.write_all(text.as_bytes()).is_err() {
            std::process::exit(2);
        }
    }

    fn finding(&mut self, severity: &str, rule: &str, path: &[u8], evidence: &[u8]) {
        if self.findings >= MAX_FINDINGS {
            self.limit_hit = true;
            return;
        }
        let text = if self.json_output {
            format!(
                "{}{{\"rule_id\":{},\"severity\":{},\"path\":{},\"evidence\":{},\"evidence_id\":\"E{:04}\"}}",
                if self.findings > 0 { "," } else { "" },
                json_string(rule.as_bytes()),
                json_string(severity.as_bytes()),
                json_string(path),
                json_string(evidence),
                self.findings + 1
            )
        } else {
            format!(
                "[{severity}] {rule} path={} evidence={}\n",
                safe_text(path),
                safe_text(evidence)
            )
        };
        self.emit(&text);
        self.findings += 1;
    }

    fn scan_file(&mut self, path: &[u8], descriptor: OwnedFd, expected: &libc::stat) {
        let expected_size = u64::try_from(expected.st_size).unwrap_or(u64::MAX);
        let executable = expected.st_mode & (libc::S_IXUSR | libc::S_IXGRP | libc::S_IXOTH) != 0;
        if expected_size > self.max_file_bytes
            || self.bytes > TOTAL_BYTES.saturating_sub(expected_size)
        {
            drop(descriptor);
            self.skipped += 1;
            self.errors += 1;
            return;
        }
        let Some(before) = stat_fd(descriptor.as_raw_fd()) else {
            self.errors += 1;
            return;
        };
        if before.st_mode & libc::S_IFMT != libc::S_IFREG
            || before.st_dev != expected.st_dev
            || before.st_ino != expected.st_ino
            || before.st_size != expected.st_size
        {
            self.errors += 1;
            return;
        }
        let mut file = File::from(descriptor);
        let mut sha = Sha256::new();
        let mut buffer = [0u8; READ_CHUNK + CARRY];
        let mut carry = 0usize;
        let mut flags = 0u32;
        let mut read_total: u64 = 0;
        loop {
            let amount = match file.read(&mut buffer[carry..carry + READ_CHUNK]) {
                Ok(0) => break,
                Ok(amount) => amount,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => {
                    self.errors += 1;
                    return;
                }
            };
            let amount_u64 = amount as u64;
            if amount_u64 > self.max_file_bytes.saturating_sub(read_total)
                || amount_u64
                    > TOTAL_BYTES
                        .saturating_sub(self.bytes)
                        .saturating_sub(read_total)
            {
                self.errors += 1;
                return;
            }
            sha.update(&buffer[carry..carry + amount]);
            read_total += amount_u64;
            let combined = carry + amount;
            flags = inspect_text(&buffer[..combined], flags);
            let keep = combined.min(CARRY);
            buffer.copy_within(combined - keep..combined, 0);
            carry = keep;
        }
        let Some(after) = stat_fd(file.as_raw_fd()) else {
            self.errors += 1;
            return;
        };
        if !close_checked(OwnedFd::from(file))
            || before.st_dev != after.st_dev
            || before.st_ino != after.st_ino
            || before.st_size != after.st_size
            || i64::try_from(read_total).ok() != Some(before.st_size)
        {
            self.errors += 1;
            return;
        }
        self.bytes += read_total;
        let hash = sha256::hex(&sha.finalize());
        if hash == EICAR_SHA256 {
            self.finding(
                "INFORMATIONAL",
                "AV-TEST-001",
                path,
                b"EICAR anti-malware test file (harmless test pattern)",
            );
        }
        if let Some(label) =
            signature_label(&self.signatures, hash.as_bytes(), read_total).map(<[u8]>::to_vec)
        {
            self.finding("HIGH", "AV-SIG-001", path, &label);
        }
        let mode = expected.st_mode;
        if executable && mode & libc::S_IWOTH != 0 {
            self.finding("HIGH", "AV-FILE-001", path, b"world-writable executable");
        }
        if executable
            && mode & (libc::S_ISUID | libc::S_ISGID) != 0
            && !contains(path, b"/usr/bin/")
            && !contains(path, b"/usr/sbin/")
            && !contains(path, b"/bin/")
        {
            self.finding(
                "HIGH",
                "AV-FILE-002",
                path,
                b"set-id executable outside standard binary paths",
            );
        }
        if executable
            && (contains(path, b"/tmp/")
                || contains(path, b"/var/tmp/")
                || contains(path, b"/dev/shm/"))
        {
            self.finding(
                "MEDIUM",
                "AV-FILE-003",
                path,
                b"executable in globally writable temporary storage",
            );
        }
        if executable && suspicious_double_extension(path) {
            self.finding(
                "MEDIUM",
                "AV-FILE-004",
                path,
                b"executable uses a document-style double extension",
            );
        }
        let persistence = persistence_path(path);
        if persistence && mode & libc::S_IWOTH != 0 {
            self.finding(
                "MEDIUM",
                "AV-PERSIST-001",
                path,
                b"world-writable persistence entry",
            );
        }
        if persistence && executable && path.last() != Some(&b'/') {
            self.finding(
                "MEDIUM",
                "AV-PERSIST-002",
                path,
                b"executable stored directly in a persistence directory",
            );
        }
        if path.ends_with(b"/etc/ld.so.preload") && before.st_size > 0 {
            self.finding(
                "MEDIUM",
                "AV-ROOTKIT-001",
                path,
                b"dynamic-loader preload configuration is non-empty; verify every library",
            );
        }
        if flags & FLAG_STRATUM != 0 && flags & (FLAG_XMRIG | FLAG_DONATE | FLAG_NOHUP) != 0 {
            self.finding(
                "HIGH",
                "AV-MINER-001",
                path,
                b"compound Stratum and miner execution indicators",
            );
        } else if flags & FLAG_STRATUM != 0 {
            self.finding(
                "LOW",
                "AV-MINER-002",
                path,
                b"Stratum endpoint string; verify context manually",
            );
        }
        if flags & (FLAG_CURL | FLAG_WGET) != 0
            && flags & FLAG_PIPE_SH != 0
            && flags & (FLAG_CHMOD | FLAG_NOHUP) != 0
        {
            self.finding(
                "HIGH",
                "AV-DROPPER-001",
                path,
                b"download, shell-pipe, and execution persistence indicators",
            );
        }
    }

    fn scan_path_at(&mut self, parent: c_int, name: &CStr, path: &[u8], depth: u32) {
        let entries = self.entries;
        self.entries = entries.saturating_add(1);
        if entries >= self.max_files || self.files >= self.max_files {
            self.limit_hit = true;
            return;
        }
        let Some(info) = stat_at(parent, name) else {
            self.errors += 1;
            return;
        };
        let kind = info.st_mode & libc::S_IFMT;
        if kind != libc::S_IFDIR && kind != libc::S_IFREG {
            // Symbolic links, FIFOs, sockets and devices are never opened.
            self.skipped += 1;
            return;
        }
        let Some(descriptor) = open_at(parent, name) else {
            self.errors += 1;
            return;
        };
        let Some(opened) = stat_fd(descriptor.as_raw_fd()) else {
            self.errors += 1;
            return;
        };
        if opened.st_dev != info.st_dev
            || opened.st_ino != info.st_ino
            || opened.st_mode & libc::S_IFMT != kind
        {
            self.errors += 1;
            return;
        }
        if kind == libc::S_IFREG {
            self.files += 1;
            self.scan_file(path, descriptor, &opened);
            return;
        }
        if depth >= MAX_DEPTH {
            self.limit_hit = true;
            return;
        }
        let Some(mut directory) = Directory::from_fd(descriptor) else {
            self.errors += 1;
            return;
        };
        self.directories += 1;
        while !self.limit_hit {
            let Some(child_name) = directory.next_name() else {
                break;
            };
            let bytes = child_name.as_bytes();
            if bytes == b"." || bytes == b".." {
                continue;
            }
            let mut child = Vec::with_capacity(path.len() + 1 + bytes.len());
            child.extend_from_slice(path);
            child.push(b'/');
            child.extend_from_slice(bytes);
            if child.len() >= PATH_SIZE {
                self.skipped += 1;
                continue;
            }
            self.scan_path_at(directory.fd(), &child_name, &child, depth + 1);
        }
        if !directory.close() {
            self.errors += 1;
        }
    }

    fn scan_path(&mut self, path: &[u8]) {
        match CString::new(path) {
            Ok(name) => self.scan_path_at(libc::AT_FDCWD, &name, path, 0),
            Err(_) => self.errors += 1,
        }
    }

    fn scan_system(&mut self) {
        #[cfg(target_os = "linux")]
        const PATHS: &[&str] = &[
            "/etc/ld.so.preload",
            "/etc/systemd/system",
            "/etc/cron.d",
            "/etc/rc.local",
            "/tmp",
            "/var/tmp",
            "/dev/shm",
        ];
        #[cfg(target_os = "macos")]
        const PATHS: &[&str] = &[
            "/Library/LaunchAgents",
            "/Library/LaunchDaemons",
            "/tmp",
            "/private/tmp",
            "/private/var/tmp",
        ];
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        const PATHS: &[&str] = &["/tmp"];
        for path in PATHS {
            if self.limit_hit {
                break;
            }
            // access(path, F_OK): the location exists (following links, as in C).
            if std::fs::metadata(path).is_ok() {
                self.scan_path(path.as_bytes());
            }
        }
    }
}

fn main() {
    let args = TOOL.args();
    let arg = |index: usize| args.get(index).map(|value| value.as_bytes());
    if args.len() == 1 && arg(0) == Some(b"--update-capability".as_slice()) {
        let mut out = io::stdout().lock();
        if writeln!(out, "updater unavailable (libcurl not found at build time)")
            .and_then(|()| out.flush())
            .is_err()
        {
            std::process::exit(2);
        }
        std::process::exit(1);
    }
    if args.len() == 3 && matches!(arg(0), Some(b"--check-update" | b"--update-db")) {
        eprintln!("antivermis: database updating is unavailable; rebuild with libcurl");
        std::process::exit(2);
    }
    let mut scanner = Scanner::new(BufWriter::new(io::stdout().lock()));
    let mut database: Option<&OsString> = None;
    let mut system_mode = false;
    let mut first_path = 0usize;
    while let Some(option) = arg(first_path) {
        let has_value = first_path + 1 < args.len();
        match option {
            b"--db" if has_value => {
                first_path += 1;
                database = args.get(first_path);
            }
            b"--json" => scanner.json_output = true,
            b"--max-files" if has_value => {
                first_path += 1;
                let value = arg(first_path)
                    .and_then(|text| parse_c_long(text, 1, HARD_MAX_FILES))
                    .unwrap_or_else(|| {
                        TOOL.usage_error("--max-files must be an integer from 1 to 1000000")
                    });
                scanner.max_files = value.unsigned_abs();
            }
            b"--max-bytes" if has_value => {
                first_path += 1;
                let value = arg(first_path)
                    .and_then(|text| parse_c_long(text, 1, 64))
                    .unwrap_or_else(|| {
                        TOOL.usage_error("--max-bytes must be an integer from 1 to 64 (MiB)")
                    });
                scanner.max_file_bytes = value.unsigned_abs() * 1024 * 1024;
            }
            b"--system" => system_mode = true,
            _ => break,
        }
        first_path += 1;
    }
    if !system_mode && first_path >= args.len() {
        TOOL.usage();
    }
    if let Some(path) = database {
        match load_database(path) {
            Ok(signatures) => scanner.signatures = signatures,
            Err(error) => {
                eprintln!("antivermis: {}", error.message());
                std::process::exit(2);
            }
        }
    }
    let observed = utc_timestamp();
    let started = Instant::now();
    if scanner.json_output {
        let request_id = format!("rust-{}-{}", std::process::id(), unix_seconds());
        let header = format!(
            "{{\"schema_version\":\"1.0\",\"tool\":\"scan_files\",\"implementation_version\":\"rust-1.0\",\
\"request_id\":{},\"observed_at_utc\":{},\"platform\":{{\"system\":\"POSIX\"}},\
\"capabilities\":{{\"read_only\":true,\"rule_semantics\":\"native-rust\"}},\"data\":{{\"findings\":[",
            json_string(request_id.as_bytes()),
            json_string(observed.as_bytes())
        );
        scanner.emit(&header);
    }
    if system_mode {
        scanner.scan_system();
    }
    for path in args.iter().skip(first_path) {
        if scanner.limit_hit {
            break;
        }
        scanner.scan_path(path.as_bytes());
    }
    let incomplete = scanner.errors > 0 || scanner.limit_hit;
    let trailer = if scanner.json_output {
        let duration = started.elapsed().as_secs_f64() * 1000.0;
        let completed = utc_timestamp();
        let evidence: Vec<String> = (1..=scanner.findings)
            .map(|index| {
                format!("{{\"evidence_id\":\"E{index:04}\",\"kind\":\"security_indicator\",\"source\":\"finding record\"}}")
            })
            .collect();
        format!(
            "],\"finding_count\":{},\"bytes_scanned\":{},\"safety_statement\":\"No findings does not prove that a file or \
host is safe.\"}},\"completed_at_utc\":{},\"duration_ms\":{duration:.3},\"status\":\"{}\",\"evidence\":[{}],\
\"warnings\":[],\"errors\":[],\"coverage\":{{\"scanned\":{},\"skipped\":{},\"failed\":{},\"truncated\":{},\
\"limit_reasons\":[{}]}}}}\n",
            scanner.findings,
            scanner.bytes,
            json_string(completed.as_bytes()),
            if incomplete { "partial" } else { "success" },
            evidence.join(","),
            scanner.files,
            scanner.skipped,
            scanner.errors,
            u8::from(scanner.limit_hit),
            if scanner.limit_hit { "\"scan work limit\"" } else { "" }
        )
    } else {
        format!(
            "SUMMARY files={} directories={} bytes={} findings={} skipped={} errors={} limited={}\n",
            scanner.files,
            scanner.directories,
            scanner.bytes,
            scanner.findings,
            scanner.skipped,
            scanner.errors,
            if scanner.limit_hit { "yes" } else { "no" }
        )
    };
    scanner.emit(&trailer);
    if scanner.out.flush().is_err() {
        std::process::exit(2);
    }
    std::process::exit(if incomplete {
        2
    } else if scanner.findings > 0 {
        1
    } else {
        0
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn plain_and_clamav_records() {
        let data = format!(
            "# comment\n\n  {ABC} safe label\r\n{}:3:Clam label:with colon\n",
            "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855"
        );
        let signatures = parse_database(data.as_bytes()).unwrap();
        assert_eq!(signatures.len(), 2);
        assert_eq!(
            signature_label(&signatures, ABC.as_bytes(), 999),
            Some(&b"safe label"[..])
        );
        let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(
            signature_label(&signatures, empty.as_bytes(), 3),
            Some(&b"Clam label:with colon"[..])
        );
        assert_eq!(signature_label(&signatures, empty.as_bytes(), 4), None);
    }

    #[test]
    fn malformed_records_are_rejected() {
        assert_eq!(
            parse_database(b"not-a-hash broken\n"),
            Err(DatabaseError::Invalid)
        );
        assert_eq!(
            parse_database(b"nolabel\n"),
            Err(DatabaseError::MalformedLine)
        );
        assert_eq!(
            parse_database(format!("{ABC}:3\n").as_bytes()),
            Err(DatabaseError::MalformedClam)
        );
        assert_eq!(
            parse_database(format!("{ABC}:x:l\n").as_bytes()),
            Err(DatabaseError::InvalidSize)
        );
        assert_eq!(
            parse_database(format!("{ABC}::l\n").as_bytes()),
            Err(DatabaseError::InvalidSize)
        );
        assert_eq!(
            parse_database(format!("{ABC}:*:\n").as_bytes()),
            Err(DatabaseError::Invalid)
        );
        assert_eq!(
            parse_database(format!("{ABC} a\n{ABC} b\n").as_bytes()),
            Err(DatabaseError::Duplicate)
        );
        assert_eq!(parse_database(b"a\0b"), Err(DatabaseError::Nul));
        let long_label = "x".repeat(LABEL_SIZE);
        assert_eq!(
            parse_database(format!("{ABC} {long_label}\n").as_bytes()),
            Err(DatabaseError::Invalid)
        );
    }

    #[test]
    fn strtol_emulation() {
        assert_eq!(parse_c_long(b"5", 1, 10), Some(5));
        assert_eq!(parse_c_long(b" +7", 1, 10), Some(7));
        assert_eq!(parse_c_long(b"0", 1, 10), None);
        assert_eq!(parse_c_long(b"5x", 1, 10), None);
        assert_eq!(parse_c_long(b"", 1, 10), None);
        assert_eq!(parse_c_long(b"99999999999999999999", 1, 10), None);
        assert_eq!(parse_c_ull(b"-1"), Some(u64::MAX));
        assert_eq!(parse_c_ull(b"18446744073709551616"), None);
        assert_eq!(parse_c_ull(b"*"), None);
    }

    #[test]
    fn content_flags() {
        let flags = inspect_text(b"# STRATUM+TCP://x XMRig\x00nohup ", 0);
        assert_eq!(
            flags & (FLAG_STRATUM | FLAG_XMRIG | FLAG_NOHUP),
            FLAG_STRATUM | FLAG_XMRIG | FLAG_NOHUP
        );
        assert_eq!(
            inspect_text(b"curl x |sh; chmod +x y", 0),
            FLAG_CURL | FLAG_PIPE_SH | FLAG_CHMOD
        );
    }

    #[test]
    fn path_rules() {
        assert!(persistence_path(b"/etc/cron.d/job"));
        assert!(!persistence_path(b"/etc/cron.daily/job"));
        assert!(suspicious_double_extension(b"/home/u/Invoice.PDF.exe"));
        assert!(!suspicious_double_extension(b"/home/u/notes.txt"));
    }

    #[test]
    fn json_and_text_escaping() {
        assert_eq!(
            json_string(b"a\"b\\c\x1b\xff"),
            "\"a\\\"b\\\\c\\u001b\\u00ff\""
        );
        assert_eq!(safe_text(b"a\x1bb"), "a?b");
    }

    #[test]
    fn utc_formatting() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(format_utc(1_798_761_599), "2026-12-31T23:59:59Z");
    }
}
