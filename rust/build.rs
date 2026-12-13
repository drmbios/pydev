//! Build script: detect whether the system SQLite 3 library can be linked.
//!
//! Mirrors the C edition's Makefile probe (`SQLITE_AVAILABLE`): a tiny C
//! program calling `sqlite3_libversion_number()` is linked with `-lsqlite3`
//! using the system C compiler (`$CC`, default `cc`). Only when that succeeds
//! does the build link `sqlite3` and enable `cfg(pydev_sqlite3)`, which the
//! `sql` tool uses to select its SQLite backend. Otherwise `sql` is built like
//! the C no-SQLite fallback.
//!
//! Set `PYDEV_SQLITE=0` to force the fallback, or `PYDEV_SQLITE=1` to skip the
//! probe and link unconditionally.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const PROBE: &str = "int sqlite3_libversion_number(void);\n\
int main(void) { return sqlite3_libversion_number() > 0 ? 0 : 1; }\n";

fn sqlite_linkable() -> bool {
    let Some(out_dir) = env::var_os("OUT_DIR").map(PathBuf::from) else {
        return false;
    };
    let source = out_dir.join("sqlite_probe.c");
    let binary = out_dir.join("sqlite_probe");
    if fs::write(&source, PROBE).is_err() {
        return false;
    }
    let compiler = env::var_os("CC")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "cc".into());
    Command::new(compiler)
        .arg(&source)
        .arg("-lsqlite3")
        .arg("-o")
        .arg(&binary)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PYDEV_SQLITE");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rustc-check-cfg=cfg(pydev_sqlite3)");
    let available = match env::var("PYDEV_SQLITE").as_deref() {
        Ok("0") => false,
        Ok("1") => true,
        _ => sqlite_linkable(),
    };
    if available {
        println!("cargo:rustc-link-lib=sqlite3");
        println!("cargo:rustc-cfg=pydev_sqlite3");
    }
}
