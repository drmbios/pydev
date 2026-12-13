//! Store and list question-and-answer categories in SQLite.
//!
//! The system SQLite 3 library is linked through a small hand-written FFI when
//! `build.rs` finds it linkable (`cfg(pydev_sqlite3)`); otherwise the tool
//! behaves like the C edition's no-SQLite build. Every statement is prepared
//! from a constant SQL string and user data is only ever bound as parameters.

use pydev::cli::Tool;

const TOOL: Tool = Tool {
    name: "sql",
    usage: "--backend\n       sql DATABASE list\n       sql DATABASE add NAME ANSWER",
    about: "Store question-and-answer categories in an SQLite database and list them. 'add' \
inserts NAME with ANSWER or replaces the answer of an existing NAME (NAME at most 4096 bytes, \
ANSWER at most 65536 bytes); 'list' prints every entry ordered by name. '--backend' reports the \
linked SQLite version, or 'unavailable' when this build has no SQLite support. Stored text is \
escaped before it is printed.",
};

#[cfg_attr(not(pydev_sqlite3), allow(dead_code))]
const NAME_LIMIT: usize = 4096;
#[cfg_attr(not(pydev_sqlite3), allow(dead_code))]
const ANSWER_LIMIT: usize = 65536;

#[cfg(pydev_sqlite3)]
mod backend {
    use super::{ANSWER_LIMIT, NAME_LIMIT, TOOL};
    use pydev::text::escape_bytes;
    use std::ffi::{c_char, c_int, c_uchar, c_void, CStr, CString, OsString};
    use std::io::{self, BufWriter, Write};
    use std::os::unix::ffi::OsStrExt;
    use std::ptr;

    #[repr(C)]
    struct Sqlite3 {
        _private: [u8; 0],
    }

    #[repr(C)]
    struct Sqlite3Stmt {
        _private: [u8; 0],
    }

    type Destructor = Option<unsafe extern "C" fn(*mut c_void)>;

    extern "C" {
        fn sqlite3_libversion() -> *const c_char;
        fn sqlite3_open_v2(
            filename: *const c_char,
            db: *mut *mut Sqlite3,
            flags: c_int,
            vfs: *const c_char,
        ) -> c_int;
        fn sqlite3_close(db: *mut Sqlite3) -> c_int;
        fn sqlite3_errmsg(db: *mut Sqlite3) -> *const c_char;
        fn sqlite3_busy_timeout(db: *mut Sqlite3, milliseconds: c_int) -> c_int;
        fn sqlite3_prepare_v2(
            db: *mut Sqlite3,
            sql: *const c_char,
            length: c_int,
            statement: *mut *mut Sqlite3Stmt,
            tail: *mut *const c_char,
        ) -> c_int;
        fn sqlite3_bind_text(
            statement: *mut Sqlite3Stmt,
            index: c_int,
            text: *const c_char,
            length: c_int,
            destructor: Destructor,
        ) -> c_int;
        fn sqlite3_step(statement: *mut Sqlite3Stmt) -> c_int;
        fn sqlite3_column_int64(statement: *mut Sqlite3Stmt, column: c_int) -> i64;
        fn sqlite3_column_text(statement: *mut Sqlite3Stmt, column: c_int) -> *const c_uchar;
        fn sqlite3_column_bytes(statement: *mut Sqlite3Stmt, column: c_int) -> c_int;
        fn sqlite3_finalize(statement: *mut Sqlite3Stmt) -> c_int;
    }

    const SQLITE_OK: c_int = 0;
    const SQLITE_ROW: c_int = 100;
    const SQLITE_DONE: c_int = 101;
    const SQLITE_OPEN_READWRITE: c_int = 0x0000_0002;
    const SQLITE_OPEN_CREATE: c_int = 0x0000_0004;
    /// `SQLITE_STATIC`: SQLite does not copy or free bound text. Every bound
    /// buffer outlives the statement that uses it (see [`Statement`]).
    const SQLITE_STATIC: Destructor = None;

    // Constant SQL text, NUL-terminated for sqlite3_prepare_v2.
    const CREATE: &[u8] =
        b"CREATE TABLE IF NOT EXISTS category (id INTEGER PRIMARY KEY AUTOINCREMENT,\
name TEXT NOT NULL UNIQUE,answer TEXT NOT NULL)\0";
    const INSERT: &[u8] = b"INSERT INTO category(name,answer) VALUES(?,?) \
ON CONFLICT(name) DO UPDATE SET answer=excluded.answer\0";
    const SELECT: &[u8] = b"SELECT id,name,answer FROM category ORDER BY name COLLATE NOCASE\0";

    pub fn version() -> String {
        // SAFETY: sqlite3_libversion takes no arguments and returns a pointer
        // to a static NUL-terminated string (or, defensively, NULL).
        let pointer = unsafe { sqlite3_libversion() };
        if pointer.is_null() {
            return String::from("unknown");
        }
        // SAFETY: the pointer is non-null and points to SQLite's static,
        // NUL-terminated version string, valid for the program's lifetime.
        let text = unsafe { CStr::from_ptr(pointer) };
        escape_bytes(text.to_bytes())
    }

    /// An open connection; closed explicitly by [`Database::close`] so that
    /// close failures can be reported like the C edition does.
    struct Database {
        handle: *mut Sqlite3,
    }

    impl Database {
        fn error(&self) -> String {
            if self.handle.is_null() {
                return String::from("open failed");
            }
            // SAFETY: handle is a connection returned by sqlite3_open_v2 that
            // has not been closed yet; sqlite3_errmsg accepts any such handle.
            let pointer = unsafe { sqlite3_errmsg(self.handle) };
            if pointer.is_null() {
                return String::from("out of memory");
            }
            // SAFETY: sqlite3_errmsg returns a NUL-terminated UTF-8 string that
            // stays valid until the next call on this connection; it is copied
            // immediately.
            let text = unsafe { CStr::from_ptr(pointer) };
            escape_bytes(text.to_bytes())
        }

        fn report(&self) {
            eprintln!("sqlite: {}", self.error());
        }

        fn close(mut self) -> bool {
            let handle = std::mem::replace(&mut self.handle, ptr::null_mut());
            // SAFETY: handle is either NULL (a harmless no-op for sqlite3_close)
            // or an open connection whose statements have all been finalized.
            unsafe { sqlite3_close(handle) == SQLITE_OK }
        }

        fn prepare(&self, sql: &'static [u8]) -> Option<Statement<'_>> {
            let sql = CStr::from_bytes_with_nul(sql).ok()?;
            let mut statement: *mut Sqlite3Stmt = ptr::null_mut();
            // SAFETY: handle is an open connection, sql is a NUL-terminated
            // constant (length -1 means "read up to NUL"), and statement is a
            // valid out-pointer. The tail pointer is not requested.
            let result = unsafe {
                sqlite3_prepare_v2(
                    self.handle,
                    sql.as_ptr(),
                    -1,
                    &mut statement,
                    ptr::null_mut(),
                )
            };
            if result != SQLITE_OK || statement.is_null() {
                if !statement.is_null() {
                    // SAFETY: statement was produced by sqlite3_prepare_v2 and is finalized once.
                    unsafe { sqlite3_finalize(statement) };
                }
                return None;
            }
            Some(Statement {
                handle: statement,
                _database: self,
            })
        }
    }

    impl Drop for Database {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                // SAFETY: handle is an open connection that was not closed explicitly.
                unsafe { sqlite3_close(self.handle) };
            }
        }
    }

    /// A prepared statement borrowing its connection; finalized on drop.
    struct Statement<'db> {
        handle: *mut Sqlite3Stmt,
        _database: &'db Database,
    }

    impl<'db> Statement<'db> {
        /// Bind `text` to parameter `index`. The `'db` bound makes `text`
        /// outlive the statement, as `SQLITE_STATIC` requires.
        fn bind_text(&self, index: c_int, text: &'db [u8]) -> bool {
            let Ok(length) = c_int::try_from(text.len()) else {
                return false;
            };
            // SAFETY: handle is a live prepared statement; text points to
            // `length` initialized bytes that the caller keeps alive until the
            // statement is finalized (SQLITE_STATIC: SQLite neither copies nor frees it).
            unsafe {
                sqlite3_bind_text(
                    self.handle,
                    index,
                    text.as_ptr().cast(),
                    length,
                    SQLITE_STATIC,
                ) == SQLITE_OK
            }
        }

        fn step(&self) -> c_int {
            // SAFETY: handle is a live prepared statement.
            unsafe { sqlite3_step(self.handle) }
        }

        fn column_int64(&self, column: c_int) -> i64 {
            // SAFETY: handle is a live statement positioned on a row (called only after SQLITE_ROW).
            unsafe { sqlite3_column_int64(self.handle, column) }
        }

        fn column_text(&self, column: c_int) -> Vec<u8> {
            // SAFETY: handle is a live statement positioned on a row.
            let pointer = unsafe { sqlite3_column_text(self.handle, column) };
            if pointer.is_null() {
                return Vec::new();
            }
            // SAFETY: called right after sqlite3_column_text on the same column,
            // as the SQLite documentation requires, so the length matches the buffer.
            let length = unsafe { sqlite3_column_bytes(self.handle, column) };
            let Ok(length) = usize::try_from(length) else {
                return Vec::new();
            };
            // SAFETY: SQLite guarantees `length` readable bytes at `pointer` until
            // the next step/reset/finalize; they are copied out immediately.
            unsafe { std::slice::from_raw_parts(pointer, length) }.to_vec()
        }
    }

    impl Drop for Statement<'_> {
        fn drop(&mut self) {
            // SAFETY: handle is a live prepared statement finalized exactly once.
            unsafe { sqlite3_finalize(self.handle) };
        }
    }

    fn initialize(database: &Database) -> bool {
        let Some(statement) = database.prepare(CREATE) else {
            database.report();
            return false;
        };
        if statement.step() != SQLITE_DONE {
            database.report();
            return false;
        }
        true
    }

    fn add_category(database: &Database, name: &[u8], answer: &[u8]) -> i32 {
        let Some(statement) = database.prepare(INSERT) else {
            database.report();
            return 1;
        };
        if !statement.bind_text(1, name)
            || !statement.bind_text(2, answer)
            || statement.step() != SQLITE_DONE
        {
            database.report();
            return 1;
        }
        drop(statement);
        let mut out = io::stdout().lock();
        if writeln!(out, "Saved: {}", escape_bytes(name))
            .and_then(|()| out.flush())
            .is_err()
        {
            return 1;
        }
        0
    }

    fn list_categories(database: &Database) -> i32 {
        let Some(statement) = database.prepare(SELECT) else {
            database.report();
            return 1;
        };
        let mut out = BufWriter::new(io::stdout().lock());
        let step = loop {
            let step = statement.step();
            if step != SQLITE_ROW {
                break step;
            }
            let id = statement.column_int64(0);
            let name = statement.column_text(1);
            let answer = statement.column_text(2);
            if writeln!(
                out,
                "{id}: {} - {}",
                escape_bytes(&name),
                escape_bytes(&answer)
            )
            .is_err()
            {
                return 1;
            }
        };
        if out.flush().is_err() {
            return 1;
        }
        if step == SQLITE_DONE {
            0
        } else {
            database.report();
            1
        }
    }

    pub fn run(path: &OsString, command: &str, name: &[u8], answer: &[u8]) -> i32 {
        debug_assert!(name.len() <= NAME_LIMIT && answer.len() <= ANSWER_LIMIT);
        let Ok(filename) = CString::new(path.as_bytes()) else {
            TOOL.usage_error("database path contains a NUL byte");
        };
        let mut handle: *mut Sqlite3 = ptr::null_mut();
        // SAFETY: filename is NUL-terminated, handle is a valid out-pointer and
        // a NULL vfs selects the default VFS.
        let opened = unsafe {
            sqlite3_open_v2(
                filename.as_ptr(),
                &mut handle,
                SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE,
                ptr::null(),
            )
        };
        let database = Database { handle };
        let mut result = 1;
        if opened != SQLITE_OK {
            database.report();
        } else {
            // SAFETY: handle is an open connection.
            if unsafe { sqlite3_busy_timeout(database.handle, 3000) } != SQLITE_OK {
                database.report();
            } else if initialize(&database) {
                result = if command == "add" {
                    add_category(&database, name, answer)
                } else {
                    list_categories(&database)
                };
            }
        }
        if !database.close() {
            eprintln!("sqlite: failed to close database cleanly");
            result = 1;
        }
        result
    }
}

fn main() {
    let args = TOOL.args();
    if args.len() == 1 && args[0] == "--backend" {
        #[cfg(pydev_sqlite3)]
        println!("sqlite3 {}", backend::version());
        #[cfg(not(pydev_sqlite3))]
        println!("unavailable (SQLite 3 headers or library not found at build time)");
        return;
    }
    #[cfg(not(pydev_sqlite3))]
    {
        eprint!(
            "sql: SQLite 3 support is unavailable in this build.\n\
             Install the SQLite development package and rebuild:\n  \
             Debian/Ubuntu: libsqlite3-dev\n  \
             Fedora/RHEL:   sqlite-devel\n  \
             Arch Linux:    sqlite\n"
        );
        std::process::exit(3);
    }
    #[cfg(pydev_sqlite3)]
    {
        use std::os::unix::ffi::OsStrExt;
        if args.len() < 2 || args.len() > 4 {
            TOOL.usage();
        }
        let command = match args[1].to_str() {
            Some(command @ ("list" | "add")) => command,
            _ => TOOL.usage(),
        };
        if (command == "list" && args.len() != 2) || (command == "add" && args.len() != 4) {
            TOOL.usage();
        }
        let (name, answer): (&[u8], &[u8]) = if command == "add" {
            (args[2].as_bytes(), args[3].as_bytes())
        } else {
            (b"", b"")
        };
        if name.len() > NAME_LIMIT || answer.len() > ANSWER_LIMIT {
            eprintln!("sql: name or answer exceeds size limit");
            std::process::exit(2);
        }
        std::process::exit(backend::run(&args[0], command, name, answer));
    }
}
