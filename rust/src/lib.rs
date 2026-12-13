//! Shared helpers for the Rust edition of the pydev tools.
//!
//! Every binary follows the same command-line contract as the C and Python
//! editions (see `docs/CLI.md`):
//!
//! * `-h`/`--help` prints usage to stdout and exits 0;
//! * `-V`/`--version` prints `NAME (pydev rust) VERSION` and exits 0;
//! * usage errors print to stderr and exit 2;
//! * runtime failures print `NAME: message` to stderr and exit 1;
//! * untrusted text is escaped before it reaches a terminal.

#![forbid(unsafe_op_in_unsafe_fn)]

pub mod cli;
pub mod input;
pub mod text;
pub mod jsonfmt;
pub mod pq;
pub mod quantum;
pub mod sha256;

/// Shared input-size ceiling, identical to `MAX_INPUT_SIZE` in `c/common.h`.
pub const MAX_INPUT: u64 = 16 * 1024 * 1024;

/// Project version shared by every edition.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
