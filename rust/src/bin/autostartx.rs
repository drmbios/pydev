//! Read-only inventory of standard Linux and macOS startup locations.

use pydev::cli::Tool;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufWriter, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

const TOOL: Tool = Tool {
    name: "autostartx",
    usage: "",
    about: "List entries in the standard per-user and system startup locations (XDG autostart, \
systemd units, cron.d on Linux; launch agents and daemons on macOS) without reading their \
contents or following symbolic links. Hidden entries are skipped, at most 100,000 entries are \
listed, and non-printable bytes are shown as '?'. A listing does not prove that an entry is \
active or malicious.",
};

const PATH_CAPACITY: usize = 4096;
const MAX_ENTRIES: u32 = 100_000;

struct Inventory<W: Write> {
    out: W,
    total_entries: u32,
}

impl<W: Write> Inventory<W> {
    fn emit(&mut self, text: &str) {
        if self.out.write_all(text.as_bytes()).is_err() {
            std::process::exit(1);
        }
    }

    fn list_directory(&mut self, label: &str, path: &[u8]) {
        let fs_path = Path::new(std::ffi::OsStr::from_bytes(path));
        match fs::symlink_metadata(fs_path) {
            Ok(info) if info.file_type().is_dir() => {}
            _ => return,
        }
        let Ok(reader) = fs::read_dir(fs_path) else {
            return;
        };
        self.emit(&format!(
            "[{}] {}\n",
            pydev::text::question_marks(label.as_bytes()),
            pydev::text::question_marks(path)
        ));
        for entry in reader.map_while(Result::ok) {
            if self.total_entries >= MAX_ENTRIES {
                break;
            }
            let name = entry.file_name();
            let name = name.as_bytes();
            if name.first() == Some(&b'.') {
                continue;
            }
            let mut full_path = Vec::with_capacity(path.len() + 1 + name.len());
            full_path.extend_from_slice(path);
            full_path.push(b'/');
            full_path.extend_from_slice(name);
            if full_path.len() >= PATH_CAPACITY {
                continue;
            }
            let Ok(info) = fs::symlink_metadata(Path::new(std::ffi::OsStr::from_bytes(&full_path)))
            else {
                continue;
            };
            let suffix = if info.file_type().is_symlink() {
                " -> symlink"
            } else {
                ""
            };
            self.emit(&format!(
                "  {}{suffix}\n",
                pydev::text::question_marks(name)
            ));
            self.total_entries += 1;
        }
    }

    #[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
    fn list_user_directory(&mut self, label: &str, suffix: &str) {
        let Some(home) = std::env::var_os("HOME") else {
            return;
        };
        let mut path: Vec<u8> = OsString::into_vec(home);
        if path.is_empty() {
            return;
        }
        path.push(b'/');
        path.extend_from_slice(suffix.as_bytes());
        if path.len() >= PATH_CAPACITY {
            return;
        }
        self.list_directory(label, &path);
    }
}

fn main() {
    let args = TOOL.args();
    if !args.is_empty() {
        TOOL.usage();
    }
    let mut inventory = Inventory {
        out: BufWriter::new(io::stdout().lock()),
        total_entries: 0,
    };
    #[cfg(target_os = "macos")]
    {
        inventory.list_user_directory("user launch agents", "Library/LaunchAgents");
        inventory.list_directory("system launch agents", b"/Library/LaunchAgents");
        inventory.list_directory("system launch daemons", b"/Library/LaunchDaemons");
        inventory.list_directory("apple launch agents", b"/System/Library/LaunchAgents");
        inventory.list_directory("apple launch daemons", b"/System/Library/LaunchDaemons");
    }
    #[cfg(target_os = "linux")]
    {
        inventory.list_user_directory("desktop autostart", ".config/autostart");
        inventory.list_user_directory("user systemd", ".config/systemd/user");
        inventory.list_directory("system autostart", b"/etc/xdg/autostart");
        inventory.list_directory("systemd system", b"/etc/systemd/system");
        inventory.list_directory("cron", b"/etc/cron.d");
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        TOOL.fail("startup locations are defined for Linux and macOS only");
    }
    if inventory.total_entries >= MAX_ENTRIES {
        eprintln!("autostartx: entry limit reached");
    }
    if inventory.total_entries == 0 {
        inventory.emit("No readable startup entries found.\n");
    }
    if inventory.out.flush().is_err() {
        std::process::exit(1);
    }
}
