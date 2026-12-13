//! Bounded, race-aware file input.

use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

/// Open `path` read-only without following a final symbolic link and without
/// blocking on FIFOs. Only regular files (and, when `allow_char_device` is
/// set, character devices) are accepted. Regular files larger than `limit`
/// are rejected before any data is read.
pub fn open_checked(
    path: &Path,
    limit: u64,
    allow_char_device: bool,
) -> io::Result<(File, Metadata)> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .map_err(|error| {
            if error.raw_os_error() == Some(libc::ELOOP) {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "symbolic links are not followed",
                )
            } else {
                error
            }
        })?;
    let meta = file.metadata()?;
    let kind = meta.file_type();
    if kind.is_file() {
        if meta.len() > limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("input exceeds {limit}-byte limit"),
            ));
        }
    } else if !(allow_char_device && kind.is_char_device()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unsupported input type (regular files only)",
        ));
    }
    Ok((file, meta))
}

/// Read at most `limit` bytes from a regular file, failing if the file grows
/// past the limit or is replaced/modified while it is being read.
pub fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let (file, before) = open_checked(path, limit, false)?;
    let mut data = Vec::with_capacity(usize::try_from(before.len()).unwrap_or(0));
    let read = (&file).take(limit + 1).read_to_end(&mut data)?;
    if read as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "input grew beyond the configured limit",
        ));
    }
    let after = file.metadata()?;
    if before.dev() != after.dev()
        || before.ino() != after.ino()
        || before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
    {
        return Err(io::Error::other("input changed while being read"));
    }
    Ok(data)
}

/// [`read_bounded`] with the shared [`crate::MAX_INPUT`] ceiling.
pub fn read_default(path: &Path) -> io::Result<Vec<u8>> {
    read_bounded(path, crate::MAX_INPUT)
}
