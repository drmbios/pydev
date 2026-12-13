#define _POSIX_C_SOURCE 200809L

#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

#include "cli.h"

static int show_clock(const char *name, clockid_t identifier) {
    struct timespec resolution;
    if (clock_getres(identifier, &resolution) != 0) {
        printf("%-12s unavailable (%s)\n", name, strerror(errno));
        return 1;
    }
    printf("%-12s %lld.%09ld seconds\n", name, (long long)resolution.tv_sec,
           resolution.tv_nsec);
    return 0;
}

int main(int argc, char **argv) {
    int failures = 0;
    static const struct pydev_tool tool = {"clockres", "",
        "Print the resolution reported by clock_getres(2) for the realtime, monotonic, process-CPU "
        "and thread-CPU clocks. This is the operating system's clock granularity, not scheduling "
        "latency."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc != 1) pydev_usage(&tool);
    failures += show_clock("realtime", CLOCK_REALTIME);
    failures += show_clock("monotonic", CLOCK_MONOTONIC);
#ifdef CLOCK_PROCESS_CPUTIME_ID
    failures += show_clock("process-cpu", CLOCK_PROCESS_CPUTIME_ID);
#endif
#ifdef CLOCK_THREAD_CPUTIME_ID
    failures += show_clock("thread-cpu", CLOCK_THREAD_CPUTIME_ID);
#endif
    if (fflush(stdout) != 0 || ferror(stdout)) return 1;
    return failures == 0 ? 0 : 1;
}
