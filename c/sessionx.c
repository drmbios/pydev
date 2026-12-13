#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE /* syscall() for pidfd_open/pidfd_send_signal */

#include <stdio.h>

#include "cli.h"

static const struct pydev_tool tool = {"sessionx", "[--terminate USER [--confirm]]",
    "Without arguments, list interactive login sessions (utmpx) and the processes of each "
    "session's user. With --terminate USER, list that user's processes and show which would "
    "receive SIGTERM; nothing is signalled unless --confirm is also given. root, PID 1 and "
    "sessionx itself are always refused, and ownership is checked again just before each signal "
    "(through a pidfd on Linux, so a reused PID is never signalled). At most 131072 processes are "
    "scanned."};

#if defined(__linux__)
#include <ctype.h>
#include <dirent.h>
#include <errno.h>
#include <pwd.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <unistd.h>
#include <utmpx.h>

#define MAX_PROCESSES 131072U

static int numeric_name(const char *text) {
    if (!*text) return 0;
    while (*text) if (!isdigit((unsigned char)*text++)) return 0;
    return 1;
}

static int process_uid(pid_t pid, uid_t *uid) {
    char path[64];
    struct stat info;
    if (snprintf(path, sizeof path, "/proc/%ld", (long)pid) >= (int)sizeof path) return -1;
    if (stat(path, &info) != 0) return -1;
    *uid = info.st_uid;
    return 0;
}

/* Send SIGTERM only if pid still belongs to wanted. On Linux a pidfd pins the
   process: ownership is rechecked after the pidfd is opened and the signal is
   sent through it, so a PID recycled after the check cannot be signalled.
   Returns 0 when sent, 1 when ownership changed, -1 on error (errno set). */
static int terminate_owned(pid_t pid, uid_t wanted) {
    uid_t actual;
#if defined(SYS_pidfd_open) && defined(SYS_pidfd_send_signal)
    long pidfd = syscall(SYS_pidfd_open, (long)pid, 0L);
    if (pidfd >= 0) {
        int result = 0;
        if (process_uid(pid, &actual) != 0 || actual != wanted) result = 1;
        else if (syscall(SYS_pidfd_send_signal, (int)pidfd, SIGTERM, NULL, 0U) != 0) result = -1;
        {
            int saved = errno;
            (void)close((int)pidfd);
            errno = saved;
        }
        return result;
    }
    if (errno == ESRCH) return 1; /* already gone */
    if (errno != ENOSYS && errno != EPERM) return -1;
#endif
    /* Fallback without pidfd support: revalidate immediately before kill. */
    if (process_uid(pid, &actual) != 0 || actual != wanted) return 1;
    return kill(pid, SIGTERM) == 0 ? 0 : -1;
}

static void process_command(pid_t pid, char output[256]) {
    char path[64];
    FILE *file;
    size_t length;
    output[0] = '\0';
    if (snprintf(path, sizeof path, "/proc/%ld/comm", (long)pid) >= (int)sizeof path) return;
    file = fopen(path, "r");
    if (!file) return;
    if (fgets(output, 256, file)) {
        length = strcspn(output, "\r\n");
        output[length] = '\0';
    }
    (void)fclose(file);
}

static int walk_processes(uid_t wanted, int terminate, int confirmed) {
    DIR *directory = opendir("/proc");
    struct dirent *entry;
    unsigned seen = 0;
    int failures = 0;
    pid_t self = getpid();
    if (!directory) { perror("sessionx: /proc"); return 1; }
    while ((entry = readdir(directory)) != NULL && seen < MAX_PROCESSES) {
        long value;
        char *end;
        pid_t pid;
        uid_t actual;
        char command[256];
        if (!numeric_name(entry->d_name)) continue;
        errno = 0;
        value = strtol(entry->d_name, &end, 10);
        if (errno || *end || value < 1L || value > 2147483647L) continue;
        pid = (pid_t)value;
        ++seen;
        if (process_uid(pid, &actual) != 0 || actual != wanted) continue;
        process_command(pid, command);
        printf("  pid=%ld command=", (long)pid);
        if (command[0]) pydev_fputs_escaped(stdout, command); else putchar('?');
        if (terminate) {
            if (pid == 1 || pid == self) {
                fputs(" protected\n", stdout);
                continue;
            }
            if (!confirmed) { fputs(" would-send=SIGTERM\n", stdout); continue; }
            /* Revalidate ownership immediately before signaling to resist PID reuse. */
            switch (terminate_owned(pid, wanted)) {
                case 0: fputs(" sent=SIGTERM\n", stdout); break;
                case 1: fputs(" skipped=ownership-changed\n", stdout); ++failures; break;
                default: printf(" error=%s\n", strerror(errno)); ++failures; break;
            }
        } else putchar('\n');
    }
    (void)closedir(directory);
    if (seen >= MAX_PROCESSES) fputs("sessionx: process scan limit reached\n", stderr);
    return failures ? 1 : 0;
}

static int list_sessions(void) {
    struct utmpx *record;
    unsigned count = 0;
    setutxent();
    while ((record = getutxent()) != NULL) {
        struct passwd *account;
        char user[sizeof record->ut_user + 1U];
        if (record->ut_type != USER_PROCESS) continue;
        memcpy(user, record->ut_user, sizeof record->ut_user);
        user[sizeof record->ut_user] = '\0';
        user[strnlen(user, sizeof record->ut_user)] = '\0';
        account = getpwnam(user);
        /* utmpx fields are not trusted: escape them for the terminal. */
        fputs("user=", stdout);
        pydev_fputs_escaped(stdout, user);
        fputs(" tty=", stdout);
        pydev_fwrite_escaped(stdout, record->ut_line, strnlen(record->ut_line, sizeof record->ut_line));
        fputs(" host=", stdout);
        pydev_fwrite_escaped(stdout, record->ut_host, strnlen(record->ut_host, sizeof record->ut_host));
        printf(" uid=%s\n", account ? "known" : "unknown");
        if (account) (void)walk_processes(account->pw_uid, 0, 0);
        ++count;
    }
    endutxent();
    if (count == 0U) puts("No interactive login sessions found.");
    return 0;
}

int main(int argc, char **argv) {
    struct passwd *account;
    int confirmed = 0;
    pydev_cli_begin(&tool, argc, argv);
    if (argc == 1) return list_sessions();
    if (argc < 3 || argc > 4 || strcmp(argv[1], "--terminate") != 0 ||
        (argc == 4 && strcmp(argv[3], "--confirm") != 0)) pydev_usage(&tool);
    confirmed = argc == 4;
    account = getpwnam(argv[2]);
    if (!account) {
        fputs("sessionx: unknown user: ", stderr);
        pydev_fputs_escaped(stderr, argv[2]);
        putc('\n', stderr);
        return 1;
    }
    if (account->pw_uid == 0) { fputs("sessionx: refusing to terminate root processes\n", stderr); return 1; }
    fputs("user=", stdout);
    pydev_fputs_escaped(stdout, account->pw_name);
    printf(" uid=%lu mode=%s\n", (unsigned long)account->pw_uid, confirmed ? "SIGTERM" : "dry-run");
    return walk_processes(account->pw_uid, 1, confirmed);
}

#else
int main(int argc, char **argv) {
    pydev_cli_begin(&tool, argc, argv);
    fputs("sessionx: supported on Linux only\n", stderr);
    return 1;
}
#endif
