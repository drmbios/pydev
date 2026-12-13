//! Trace the system calls, forks and execs of a child command under ptrace.
//!
//! The tracer only ever traces a child it launches itself; it never attaches
//! to an existing process.

use pydev::cli::Tool;

const TOOL: Tool = Tool {
    name: "traceflow",
    usage: "COMMAND [ARG...]",
    about: "Launch COMMAND as a traced child (Linux x86-64 only) and print a tree of its system \
            calls, return values, process creation, exec events and exit statuses. Existing \
            processes are never attached to; at most 4096 processes are tracked.",
};

/// Same table as `c/syscall_names.h` (x86-64 numbering).
const SYSCALL_NAMES: [&str; 100] = [
    "read",
    "write",
    "open",
    "close",
    "stat",
    "fstat",
    "lstat",
    "poll",
    "lseek",
    "mmap",
    "mprotect",
    "munmap",
    "brk",
    "rt_sigaction",
    "rt_sigprocmask",
    "rt_sigreturn",
    "ioctl",
    "pread64",
    "pwrite64",
    "readv",
    "writev",
    "access",
    "pipe",
    "select",
    "sched_yield",
    "mremap",
    "msync",
    "mincore",
    "madvise",
    "shmget",
    "shmat",
    "shmctl",
    "dup",
    "dup2",
    "pause",
    "nanosleep",
    "getitimer",
    "alarm",
    "setitimer",
    "getpid",
    "sendfile",
    "socket",
    "connect",
    "accept",
    "sendto",
    "recvfrom",
    "sendmsg",
    "recvmsg",
    "shutdown",
    "bind",
    "listen",
    "getsockname",
    "getpeername",
    "socketpair",
    "setsockopt",
    "getsockopt",
    "clone",
    "fork",
    "vfork",
    "execve",
    "exit",
    "wait4",
    "kill",
    "uname",
    "semget",
    "semop",
    "semctl",
    "shmdt",
    "msgget",
    "msgsnd",
    "msgrcv",
    "msgctl",
    "fcntl",
    "flock",
    "fsync",
    "fdatasync",
    "truncate",
    "ftruncate",
    "getdents",
    "getcwd",
    "chdir",
    "fchdir",
    "rename",
    "mkdir",
    "rmdir",
    "creat",
    "link",
    "unlink",
    "symlink",
    "readlink",
    "chmod",
    "fchmod",
    "chown",
    "fchown",
    "lchown",
    "umask",
    "gettimeofday",
    "getrlimit",
    "getrusage",
    "sysinfo",
];

/// Name of an x86-64 system call number, or `"unknown"`.
fn syscall_name(number: i64) -> &'static str {
    usize::try_from(number)
        .ok()
        .and_then(|index| SYSCALL_NAMES.get(index))
        .copied()
        .unwrap_or("unknown")
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod tracer {
    use super::{syscall_name, TOOL};
    use std::ffi::{CString, OsString};
    use std::io::{self, BufWriter, StdoutLock, Write};
    use std::os::unix::ffi::OsStrExt;
    use std::ptr;

    const MAX_TRACED: usize = 4096;
    const MAX_INDENT: u32 = 64;

    struct Traced {
        pid: libc::pid_t,
        depth: u32,
        entering: bool,
        /// Auto-attached child: its first SIGSTOP comes from ptrace itself.
        initial_stop: bool,
    }

    struct Table {
        processes: Vec<Traced>,
    }

    impl Table {
        fn find(&mut self, pid: libc::pid_t) -> Option<usize> {
            self.processes.iter().position(|process| process.pid == pid)
        }

        /// Track `pid` as a child of `parent`; `None` when the limit is reached.
        fn add(&mut self, pid: libc::pid_t, parent: libc::pid_t) -> Option<usize> {
            if let Some(index) = self.find(pid) {
                return Some(index);
            }
            if self.processes.len() >= MAX_TRACED {
                return None;
            }
            let depth = match self.find(parent) {
                Some(index) => self
                    .processes
                    .get(index)
                    .map_or(0, |process| process.depth.saturating_add(1)),
                None => 0,
            };
            self.processes.push(Traced {
                pid,
                depth,
                entering: true,
                initial_stop: parent != 0,
            });
            Some(self.processes.len() - 1)
        }

        fn remove(&mut self, pid: libc::pid_t) {
            if let Some(index) = self.find(pid) {
                self.processes.swap_remove(index);
            }
        }

        fn depth(&self, index: usize) -> u32 {
            self.processes.get(index).map_or(0, |process| process.depth)
        }
    }

    struct Output<'a> {
        out: BufWriter<StdoutLock<'a>>,
    }

    impl Output<'_> {
        /// Write one indented line; a stdout failure ends the tracer with status 1.
        fn line(&mut self, depth: u32, text: std::fmt::Arguments<'_>) {
            let mut result = Ok(());
            for _ in 0..depth.min(MAX_INDENT) {
                result = result.and_then(|()| self.out.write_all(b"  "));
            }
            if result
                .and_then(|()| self.out.write_fmt(text))
                .and_then(|()| self.out.write_all(b"\n"))
                .is_err()
            {
                std::process::exit(1);
            }
        }

        fn finish(&mut self) {
            if self.out.flush().is_err() {
                std::process::exit(1);
            }
        }
    }

    fn errno() -> i32 {
        io::Error::last_os_error().raw_os_error().unwrap_or(0)
    }

    fn resume(pid: libc::pid_t, signal: i32) -> Result<(), String> {
        let data = usize::try_from(signal).unwrap_or(0) as *mut libc::c_void;
        // SAFETY: PTRACE_SYSCALL takes no address and a signal number as data; `pid` is a tracee.
        let result = unsafe {
            libc::ptrace(
                libc::PTRACE_SYSCALL,
                pid,
                ptr::null_mut::<libc::c_void>(),
                data,
            )
        };
        if result == -1 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::ESRCH) {
                return Ok(());
            }
            return Err(format!("cannot resume {pid}: {error}"));
        }
        Ok(())
    }

    fn report_syscall(output: &mut Output<'_>, table: &mut Table, index: usize, pid: libc::pid_t) {
        // SAFETY: user_regs_struct is plain old data, so the all-zero pattern is valid.
        let mut registers: libc::user_regs_struct = unsafe { std::mem::zeroed() };
        let data = ptr::addr_of_mut!(registers).cast::<libc::c_void>();
        // SAFETY: PTRACE_GETREGS writes one user_regs_struct to `data`, which points to one.
        let result = unsafe {
            libc::ptrace(
                libc::PTRACE_GETREGS,
                pid,
                ptr::null_mut::<libc::c_void>(),
                data,
            )
        };
        if result == -1 {
            return;
        }
        let depth = table.depth(index);
        let Some(process) = table.processes.get_mut(index) else {
            return;
        };
        if process.entering {
            let number = registers.orig_rax as i64;
            output.line(
                depth,
                format_args!("|- pid={pid} {}({number})", syscall_name(number)),
            );
        } else {
            output.line(depth, format_args!("|  -> {}", registers.rax as i64));
        }
        process.entering = !process.entering;
    }

    fn trace_loop(output: &mut Output<'_>, table: &mut Table, root: libc::pid_t) -> i32 {
        let mut root_status = 1;
        while !table.processes.is_empty() {
            let mut status: libc::c_int = 0;
            // SAFETY: waitpid writes the status of a child to the valid `status` integer.
            let pid = unsafe { libc::waitpid(-1, &mut status, libc::__WALL) };
            if pid == -1 {
                let code = errno();
                if code == libc::EINTR {
                    continue;
                }
                if code == libc::ECHILD {
                    break;
                }
                output.finish();
                TOOL.fail(format!("waitpid: {}", io::Error::from_raw_os_error(code)));
            }
            let index = match table.find(pid).or_else(|| table.add(pid, root)) {
                Some(index) => index,
                None => {
                    output.finish();
                    TOOL.warn("process limit reached");
                    // SAFETY: PTRACE_KILL on a stopped tracee takes no address or data.
                    unsafe {
                        libc::ptrace(
                            libc::PTRACE_KILL,
                            pid,
                            ptr::null_mut::<libc::c_void>(),
                            ptr::null_mut::<libc::c_void>(),
                        );
                    }
                    continue;
                }
            };
            let depth = table.depth(index);
            if libc::WIFEXITED(status) || libc::WIFSIGNALED(status) {
                if libc::WIFEXITED(status) {
                    let code = libc::WEXITSTATUS(status);
                    output.line(depth, format_args!("`- pid={pid} exited={code}"));
                    if pid == root {
                        root_status = code;
                    }
                } else {
                    let signal = libc::WTERMSIG(status);
                    output.line(depth, format_args!("`- pid={pid} signal={signal}"));
                    if pid == root {
                        root_status = 128 + signal;
                    }
                }
                table.remove(pid);
                continue;
            }
            let mut deliver = 0;
            if libc::WIFSTOPPED(status) {
                let stop_signal = libc::WSTOPSIG(status);
                let event = (status as u32) >> 16;
                if stop_signal == (libc::SIGTRAP | 0x80) {
                    report_syscall(output, table, index, pid);
                } else if stop_signal == libc::SIGTRAP && event != 0 {
                    let event = event as libc::c_int;
                    if event == libc::PTRACE_EVENT_FORK
                        || event == libc::PTRACE_EVENT_VFORK
                        || event == libc::PTRACE_EVENT_CLONE
                    {
                        let mut child_value: libc::c_ulong = 0;
                        let data = ptr::addr_of_mut!(child_value).cast::<libc::c_void>();
                        // SAFETY: PTRACE_GETEVENTMSG writes one unsigned long to `data`.
                        let result = unsafe {
                            libc::ptrace(
                                libc::PTRACE_GETEVENTMSG,
                                pid,
                                ptr::null_mut::<libc::c_void>(),
                                data,
                            )
                        };
                        if result == 0 {
                            let child = child_value as libc::pid_t;
                            let added = table.add(child, pid).is_some();
                            let note = if added { "" } else { " (not tracked: limit)" };
                            output.line(
                                depth,
                                format_args!("+- pid={pid} created child={child}{note}"),
                            );
                        }
                    } else if event == libc::PTRACE_EVENT_EXEC {
                        output.line(depth, format_args!("+- pid={pid} exec"));
                    }
                } else {
                    // With PTRACE_O_TRACESYSGOOD, syscall stops are SIGTRAP|0x80 and
                    // events carry a code, so this is a real signal or a group-stop.
                    // PTRACE_GETSIGINFO fails only for a group-stop, which must not be
                    // re-sent. The attach SIGSTOP of a new child is the one signal that
                    // ptrace itself generated, and it is suppressed exactly once.
                    // SAFETY: siginfo_t is plain old data, so all-zero is a valid value.
                    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
                    let data = ptr::addr_of_mut!(info).cast::<libc::c_void>();
                    // SAFETY: PTRACE_GETSIGINFO writes one siginfo_t to `data`.
                    let result = unsafe {
                        libc::ptrace(
                            libc::PTRACE_GETSIGINFO,
                            pid,
                            ptr::null_mut::<libc::c_void>(),
                            data,
                        )
                    };
                    let initial = table
                        .processes
                        .get_mut(index)
                        .filter(|process| stop_signal == libc::SIGSTOP && process.initial_stop);
                    if result == -1 {
                        deliver = 0;
                    } else if let Some(process) = initial {
                        process.initial_stop = false;
                    } else {
                        deliver = stop_signal;
                    }
                }
            }
            if let Err(message) = resume(pid, deliver) {
                output.finish();
                TOOL.fail(message);
            }
        }
        root_status
    }

    pub fn run(args: Vec<OsString>) -> i32 {
        // Everything the child needs is prepared before fork: no allocation afterwards.
        let mut owned = Vec::with_capacity(args.len());
        for arg in &args {
            match CString::new(arg.as_bytes()) {
                Ok(value) => owned.push(value),
                Err(_) => TOOL.usage_error("arguments must not contain NUL bytes"),
            }
        }
        let mut argv: Vec<*const libc::c_char> = owned.iter().map(|value| value.as_ptr()).collect();
        argv.push(ptr::null());
        let Some(program) = owned.first() else {
            TOOL.usage()
        };
        let options = libc::PTRACE_O_TRACESYSGOOD
            | libc::PTRACE_O_TRACEFORK
            | libc::PTRACE_O_TRACEVFORK
            | libc::PTRACE_O_TRACECLONE
            | libc::PTRACE_O_TRACEEXEC
            | libc::PTRACE_O_TRACEEXIT;

        // SAFETY: fork has no preconditions; the child only calls async-signal-safe functions
        // (ptrace, signal, raise, execvp, _exit) on data prepared before the fork.
        let child = unsafe { libc::fork() };
        if child == -1 {
            TOOL.fail(format!("fork: {}", io::Error::last_os_error()));
        }
        if child == 0 {
            // SAFETY: see above; argv is a NUL-terminated array of valid C strings, and the
            // Rust runtime's ignored SIGPIPE is restored to the default for the traced command.
            unsafe {
                if libc::ptrace(
                    libc::PTRACE_TRACEME,
                    0,
                    ptr::null_mut::<libc::c_void>(),
                    ptr::null_mut::<libc::c_void>(),
                ) == -1
                {
                    libc::_exit(126);
                }
                libc::signal(libc::SIGPIPE, libc::SIG_DFL);
                if libc::raise(libc::SIGSTOP) != 0 {
                    libc::_exit(126);
                }
                libc::execvp(program.as_ptr(), argv.as_ptr());
                libc::_exit(if *libc::__errno_location() == libc::ENOENT {
                    127
                } else {
                    126
                });
            }
        }

        let mut status: libc::c_int = 0;
        // SAFETY: waitpid writes the child's status to the valid `status` integer.
        let waited = unsafe { libc::waitpid(child, &mut status, 0) };
        if waited == -1 || !libc::WIFSTOPPED(status) {
            TOOL.fail("child did not enter trace stop");
        }
        let data = options as usize as *mut libc::c_void;
        // SAFETY: PTRACE_SETOPTIONS takes the option bit mask as data; `child` is our stopped tracee.
        let result = unsafe {
            libc::ptrace(
                libc::PTRACE_SETOPTIONS,
                child,
                ptr::null_mut::<libc::c_void>(),
                data,
            )
        };
        if result == -1 {
            let error = io::Error::last_os_error();
            // SAFETY: kill and waitpid on our own child; a null status pointer is allowed.
            unsafe {
                libc::kill(child, libc::SIGKILL);
                libc::waitpid(child, ptr::null_mut(), 0);
            }
            TOOL.fail(format!("ptrace options: {error}"));
        }

        let mut table = Table {
            processes: Vec::with_capacity(64),
        };
        let _ = table.add(child, 0);
        let mut output = Output {
            out: BufWriter::new(io::stdout().lock()),
        };
        let name = pydev::text::escape_os(&args[0]);
        output.line(0, format_args!("pid={child} {name}"));
        if let Err(message) = resume(child, 0) {
            output.finish();
            TOOL.fail(message);
        }
        let code = trace_loop(&mut output, &mut table, child);
        output.finish();
        code
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn main() {
    let args = TOOL.args();
    if args.is_empty() {
        TOOL.usage();
    }
    std::process::exit(tracer::run(args));
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {
    let _ = TOOL.args();
    let _ = syscall_name(0);
    TOOL.fail("supported on Linux x86-64 only");
}

#[cfg(test)]
mod tests {
    use super::syscall_name;

    #[test]
    fn names_match_the_c_table() {
        assert_eq!(syscall_name(0), "read");
        assert_eq!(syscall_name(59), "execve");
        assert_eq!(syscall_name(99), "sysinfo");
        assert_eq!(syscall_name(100), "unknown");
        assert_eq!(syscall_name(-1), "unknown");
        assert_eq!(syscall_name(i64::MAX), "unknown");
    }
}
