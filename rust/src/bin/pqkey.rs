//! Generate an OpenSSL post-quantum key pair in a new private directory.

use pydev::cli::Tool;
use pydev::pq;
use std::ffi::OsStr;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "pqkey",
    usage: "{ML-KEM-768|ML-KEM-1024|ML-DSA-65|ML-DSA-87} NEW_DIRECTORY",
    about: "Generate a post-quantum key pair with OpenSSL 3.5+ (default provider) as \
            private.pem (UNENCRYPTED) and public.pem, mode 0600, in a new owner-only \
            directory that must not already exist. Nothing existing is overwritten and \
            there is no classical fallback: if the algorithm is unavailable the command \
            fails with status 2 and keeps any partial output for inspection.",
};

const INCOMPLETE: &str =
    "Key creation incomplete; any newly created directory/files were retained for inspection. \
                          No existing files overwritten.";

fn generate(algorithm: &str, directory: &OsStr) -> Result<(), String> {
    // SAFETY: umask(2) only replaces the process file-creation mask.
    unsafe {
        libc::umask(0o077);
    }
    let path = Path::new(directory);
    DirBuilder::new()
        .mode(0o700)
        .create(path)
        .map_err(|error| format!("new key directory: {error}"))?;
    let dir: File = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|error| format!("new key directory: {error}"))?;
    let info = dir.metadata().map_err(|error| error.to_string())?;
    // SAFETY: geteuid(2) has no preconditions and cannot fail.
    let euid = unsafe { libc::geteuid() };
    if info.uid() != euid || info.mode() & 0o077 != 0 {
        return Err("directory must be owner-only".into());
    }
    let private = pq::run(
        &["genpkey", "-provider", "default", "-algorithm", algorithm],
        None,
    )
    .map_err(|error| error.to_string())?;
    if private.is_empty() {
        return Err("empty key".into());
    }
    pq::save(&dir, "private.pem", private.as_bytes())
        .map_err(|error| format!("private.pem: {error}"))?;
    drop(private);
    let key =
        pq::open_bounded(&dir, "private.pem").map_err(|error| format!("private.pem: {error}"))?;
    let public = pq::run(&["pkey", "-provider", "default", "-pubout"], Some(&key))
        .map_err(|error| error.to_string())?;
    drop(key);
    if public.is_empty() {
        return Err("empty public key".into());
    }
    pq::save(&dir, "public.pem", public.as_bytes()).map_err(|error| format!("public.pem: {error}"))
}

fn main() {
    let args = TOOL.args();
    let algorithm = match args.as_slice() {
        [algorithm, _] => algorithm.to_str().filter(|name| pq::is_algorithm(name)),
        _ => None,
    };
    let (Some(algorithm), Some(directory)) = (algorithm, args.get(1)) else {
        TOOL.usage();
    };
    if let Err(message) = generate(algorithm, directory) {
        eprintln!("{}: {}", TOOL.name, pydev::text::escape_str(&message));
        eprintln!("{INCOMPLETE}");
        std::process::exit(2);
    }
    let mut out = BufWriter::new(io::stdout().lock());
    let written = writeln!(
        out,
        "Created private.pem (UNENCRYPTED, mode 0600) and public.pem. Protect and back up the private key."
    )
    .and_then(|()| out.flush());
    if written.is_err() {
        std::process::exit(1);
    }
}
