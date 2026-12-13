#define _POSIX_C_SOURCE 200809L

#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cli.h"

static const struct pydev_tool tool = {"syswatch",
    "[--interval SEC] [--count N] [--log DIR] | --sar TEXT_FILE",
    "Show CPU, memory, network, disk and load figures sampled from Linux /proc every SEC seconds "
    "(1-86400, default 1) for N samples (1-86400, default: until interrupted). Disk figures count "
    "whole disks only (devices listed in /sys/block), so partitions are not counted twice. --log "
    "appends CSV files to DIR, which must be a real directory, not a symbolic link. --sar prints a "
    "saved sar text report (regular file up to 16 MiB, symbolic links refused) with non-printable "
    "bytes replaced by '?'."};

#if defined(__linux__)
#include <fcntl.h>
#include <limits.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#define TEXT_LIMIT (16U * 1024U * 1024U)

struct sample {
    unsigned long long cpu_total;
    unsigned long long cpu_idle;
    unsigned long long mem_total_kb;
    unsigned long long mem_available_kb;
    unsigned long long net_rx;
    unsigned long long net_tx;
    unsigned long long disk_read_sectors;
    unsigned long long disk_write_sectors;
    double load1;
    unsigned processes;
};

static int read_first_line(const char *path, char *buffer, size_t capacity) {
    FILE *file = fopen(path, "r");
    if (!file) return -1;
    if (!fgets(buffer, (int)capacity, file)) {
        (void)fclose(file);
        return -1;
    }
    return fclose(file) == 0 ? 0 : -1;
}

static int read_cpu(struct sample *sample) {
    char line[1024];
    unsigned long long values[10] = {0};
    int count;
    size_t index;
    if (read_first_line("/proc/stat", line, sizeof line) != 0) return -1;
    count = sscanf(line, "cpu %llu %llu %llu %llu %llu %llu %llu %llu %llu %llu",
                   &values[0], &values[1], &values[2], &values[3], &values[4],
                   &values[5], &values[6], &values[7], &values[8], &values[9]);
    if (count < 4) return -1;
    sample->cpu_total = 0;
    /* guest/guest_nice are already included in user/nice. */
    for (index = 0; index < (size_t)count && index < 8U; ++index) sample->cpu_total += values[index];
    sample->cpu_idle = values[3] + values[4];
    return 0;
}

static int read_memory(struct sample *sample) {
    FILE *file = fopen("/proc/meminfo", "r");
    char line[256];
    int found_total = 0;
    int found_available = 0;
    if (!file) return -1;
    /* Line by line: a unit-less line (e.g. HugePages_Total) must not shift fields. */
    while (fgets(line, sizeof line, file)) {
        char key[64];
        unsigned long long value;
        if (sscanf(line, "%63s %llu", key, &value) != 2) continue;
        if (strcmp(key, "MemTotal:") == 0) { sample->mem_total_kb = value; found_total = 1; }
        else if (strcmp(key, "MemAvailable:") == 0) { sample->mem_available_kb = value; found_available = 1; }
        if (found_total && found_available) break;
    }
    (void)fclose(file);
    return found_total && found_available ? 0 : -1;
}

static int read_network(struct sample *sample) {
    FILE *file = fopen("/proc/net/dev", "r");
    char line[1024];
    unsigned line_number = 0;
    if (!file) return -1;
    sample->net_rx = 0;
    sample->net_tx = 0;
    while (fgets(line, sizeof line, file)) {
        char interface_name[64];
        unsigned long long rx, tx;
        int matched;
        ++line_number;
        if (line_number <= 2U) continue;
        matched = sscanf(line, " %63[^:]: %llu %*u %*u %*u %*u %*u %*u %*u %llu",
                         interface_name, &rx, &tx);
        if (matched == 3 && strcmp(interface_name, "lo") != 0) {
            sample->net_rx += rx;
            sample->net_tx += tx;
        }
    }
    (void)fclose(file);
    return 0;
}

/* Whole disks appear in /sys/block; partitions only below their disk. Counting
   partitions too would add the same I/O twice. Without /sys every device but
   RAM (1) and loop (7) disks is counted, as before. */
static int whole_disk(const char *name) {
    char path[128];
    struct stat info;
    size_t index;
    if (snprintf(path, sizeof path, "/sys/block/%s", name) >= (int)sizeof path) return 0;
    for (index = sizeof "/sys/block/" - 1U; path[index]; ++index)
        if (path[index] == '/') path[index] = '!'; /* sysfs spelling, e.g. cciss!c0d0 */
    if (lstat(path, &info) == 0) return 1;
    return lstat("/sys/block", &info) != 0;
}

static int read_disk(struct sample *sample) {
    FILE *file = fopen("/proc/diskstats", "r");
    char line[1024];
    if (!file) return -1;
    sample->disk_read_sectors = 0;
    sample->disk_write_sectors = 0;
    while (fgets(line, sizeof line, file)) {
        unsigned major, minor;
        char name[64];
        unsigned long long reads, merged_reads, read_sectors, read_ms;
        unsigned long long writes, merged_writes, write_sectors;
        int fields = sscanf(line, "%u %u %63s %llu %llu %llu %llu %llu %llu %llu",
                            &major, &minor, name, &reads, &merged_reads, &read_sectors,
                            &read_ms, &writes, &merged_writes, &write_sectors);
        (void)minor; (void)reads; (void)merged_reads; (void)read_ms;
        (void)writes; (void)merged_writes;
        if (fields == 10 && major != 1U && major != 7U && whole_disk(name)) {
            sample->disk_read_sectors += read_sectors;
            sample->disk_write_sectors += write_sectors;
        }
    }
    (void)fclose(file);
    return 0;
}

static int take_sample(struct sample *sample) {
    char line[256];
    memset(sample, 0, sizeof *sample);
    if (read_cpu(sample) != 0 || read_memory(sample) != 0 ||
        read_network(sample) != 0 || read_disk(sample) != 0) return -1;
    if (read_first_line("/proc/loadavg", line, sizeof line) != 0 ||
        sscanf(line, "%lf %*f %*f %*u/%u", &sample->load1, &sample->processes) != 2)
        return -1;
    return 0;
}

static void bar(const char *label, double percentage) {
    unsigned filled;
    unsigned index;
    if (percentage < 0.0) percentage = 0.0;
    if (percentage > 100.0) percentage = 100.0;
    filled = (unsigned)(percentage / 5.0 + 0.5);
    printf("%-7s [", label);
    for (index = 0; index < 20U; ++index) putchar(index < filled ? '#' : '.');
    printf("] %6.2f%%\n", percentage);
}

/* Create a CSV relative to the already-verified directory descriptor, so the
   directory cannot be swapped for a symlink between the check and the open. */
static FILE *open_log(int directory, const char *name, const char *header) {
    struct stat info;
    int descriptor;
    FILE *file;
    descriptor = openat(directory, name, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK, 0600);
    if (descriptor == -1) return NULL;
    if (fstat(descriptor, &info) != 0 || !S_ISREG(info.st_mode)) { (void)close(descriptor); return NULL; }
    file = fdopen(descriptor, "a");
    if (!file) { (void)close(descriptor); return NULL; }
    if (info.st_size == 0 && (fputs(header, file) == EOF || fflush(file) != 0)) { (void)fclose(file); return NULL; }
    return file;
}

static unsigned long long safe_delta(unsigned long long current,
                                     unsigned long long previous) {
    return current >= previous ? current - previous : 0ULL;
}

static unsigned long long sectors_to_bytes_per_second(unsigned long long current,
                                                       unsigned long long previous,
                                                       unsigned interval) {
    unsigned long long sectors = safe_delta(current, previous);
    if (sectors > ULLONG_MAX / 512ULL) return ULLONG_MAX;
    return sectors * 512ULL / interval;
}

static void close_logs(FILE **logs, size_t count) {
    size_t index;
    for (index = 0; index < count; ++index) if (logs[index]) (void)fclose(logs[index]);
}

static int show_sar(const char *path) {
    struct stat info;
    FILE *file;
    int descriptor;
    char buffer[4096];
    size_t total = 0;
    descriptor = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    if (descriptor == -1 || fstat(descriptor, &info) != 0 || !S_ISREG(info.st_mode) ||
        info.st_size < 0 || (unsigned long long)info.st_size > TEXT_LIMIT) {
        if (descriptor != -1) (void)close(descriptor);
        fputs("syswatch: SAR input must be a regular text file up to 16 MiB\n", stderr);
        return 1;
    }
    file = fdopen(descriptor, "r");
    if (!file) { (void)close(descriptor); return 1; }
    fputs("SAR report: ", stdout);
    pydev_fputs_escaped(stdout, path);
    putchar('\n');
    for (;;) {
        size_t index;
        size_t length = fread(buffer, 1U, sizeof buffer, file);
        if (length == 0U) break;
        total += length;
        if (total > TEXT_LIMIT) {
            fputs("syswatch: SAR input must be a regular text file up to 16 MiB\n", stderr);
            (void)fclose(file);
            return 1;
        }
        for (index = 0; index < length; ++index) {
            unsigned char byte = (unsigned char)buffer[index];
            if (byte == '\t' || byte == '\n' || (byte >= 32U && byte <= 126U)) putchar((int)byte);
            else putchar('?');
        }
    }
    {
        int failed = ferror(file);
        if (fclose(file) != 0) failed = 1;
        if (fflush(stdout) != 0 || ferror(stdout)) failed = 1;
        return failed ? 1 : 0;
    }
}

int main(int argc, char **argv) {
    unsigned interval = 1U, count = 0U, iteration = 0U;
    const char *log_directory = NULL;
    struct sample previous, current;
    FILE *logs[5] = {NULL, NULL, NULL, NULL, NULL};
    int index;
    pydev_cli_begin(&tool, argc, argv);
    for (index = 1; index < argc; ++index) {
        char *end = NULL;
        unsigned long value;
        if (strcmp(argv[index], "--sar") == 0 && index + 1 < argc) return show_sar(argv[index + 1]);
        if ((strcmp(argv[index], "--interval") == 0 || strcmp(argv[index], "--count") == 0) && index + 1 < argc) {
            value = strtoul(argv[++index], &end, 10);
            if (!end || end == argv[index] || *end != '\0' || argv[index][0] < '0' || argv[index][0] > '9' ||
                value < 1UL || value > 86400UL) pydev_usage_error(&tool, "invalid numeric option");
            if (strcmp(argv[index - 1], "--interval") == 0) interval = (unsigned)value;
            else count = (unsigned)value;
        } else if (strcmp(argv[index], "--log") == 0 && index + 1 < argc) {
            log_directory = argv[++index];
        } else pydev_usage(&tool);
    }
    if (log_directory) {
        struct stat directory_info;
        int directory;
        if (mkdir(log_directory, 0700) != 0 && errno != EEXIST) { perror("syswatch: log directory"); return 1; }
        /* Open once without following a symlink; everything below is relative to this handle. */
        directory = open(log_directory, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
        if (directory == -1 || fstat(directory, &directory_info) != 0 || !S_ISDIR(directory_info.st_mode)) {
            if (directory != -1) (void)close(directory);
            fputs("syswatch: log target must be a real directory\n", stderr);
            return 1;
        }
        logs[0] = open_log(directory, "cpu.csv", "time,cpu_percent\n");
        logs[1] = open_log(directory, "memory.csv", "time,used_kb,total_kb,percent\n");
        logs[2] = open_log(directory, "network.csv", "time,rx_bytes_per_sec,tx_bytes_per_sec\n");
        logs[3] = open_log(directory, "disk.csv", "time,read_bytes_per_sec,write_bytes_per_sec\n");
        logs[4] = open_log(directory, "load.csv", "time,load1,processes\n");
        (void)close(directory);
        for (index = 0; index < 5; ++index) if (!logs[index]) { fputs("syswatch: cannot safely open log files\n", stderr); close_logs(logs, 5); return 1; }
    }
    if (take_sample(&previous) != 0) { fputs("syswatch: cannot read Linux /proc metrics\n", stderr); close_logs(logs, 5); return 1; }
    while (count == 0U || iteration < count) {
        struct timespec delay = {(time_t)interval, 0};
        unsigned long long total_delta, idle_delta, rx_rate, tx_rate, read_rate, write_rate, used_kb;
        double cpu_percent, memory_percent;
        time_t now;
        while (nanosleep(&delay, &delay) != 0 && errno == EINTR) {}
        if (take_sample(&current) != 0) {
            fputs("syswatch: cannot read Linux /proc metrics\n", stderr);
            close_logs(logs, 5);
            return 1;
        }
        total_delta = safe_delta(current.cpu_total, previous.cpu_total);
        idle_delta = safe_delta(current.cpu_idle, previous.cpu_idle);
        if (idle_delta > total_delta) idle_delta = total_delta;
        cpu_percent = total_delta ? 100.0 * (double)(total_delta - idle_delta) / (double)total_delta : 0.0;
        /* MemAvailable can exceed MemTotal transiently: clamp instead of wrapping. */
        used_kb = safe_delta(current.mem_total_kb, current.mem_available_kb);
        memory_percent = current.mem_total_kb ? 100.0 * (double)used_kb / (double)current.mem_total_kb : 0.0;
        rx_rate = safe_delta(current.net_rx, previous.net_rx) / interval;
        tx_rate = safe_delta(current.net_tx, previous.net_tx) / interval;
        read_rate = sectors_to_bytes_per_second(current.disk_read_sectors,
                                                previous.disk_read_sectors, interval);
        write_rate = sectors_to_bytes_per_second(current.disk_write_sectors,
                                                 previous.disk_write_sectors, interval);
        now = time(NULL);
        printf("\033[2J\033[Hsyswatch  load %.2f  processes %u\n", current.load1, current.processes);
        bar("CPU", cpu_percent); bar("Memory", memory_percent);
        printf("Network RX %llu B/s  TX %llu B/s\nDisk    R  %llu B/s  W  %llu B/s\n",
               rx_rate, tx_rate, read_rate, write_rate);
        if (logs[0]) {
            fprintf(logs[0], "%lld,%.2f\n", (long long)now, cpu_percent);
            fprintf(logs[1], "%lld,%llu,%llu,%.2f\n", (long long)now,
                    used_kb, current.mem_total_kb, memory_percent);
            fprintf(logs[2], "%lld,%llu,%llu\n", (long long)now, rx_rate, tx_rate);
            fprintf(logs[3], "%lld,%llu,%llu\n", (long long)now, read_rate, write_rate);
            fprintf(logs[4], "%lld,%.2f,%u\n", (long long)now, current.load1, current.processes);
            for (index = 0; index < 5; ++index) {
                if (fflush(logs[index]) != 0 || ferror(logs[index])) {
                    fputs("syswatch: cannot write log files\n", stderr);
                    close_logs(logs, 5);
                    return 1;
                }
            }
        }
        previous = current;
        ++iteration;
    }
    close_logs(logs, 5);
    return fflush(stdout) == 0 && !ferror(stdout) ? 0 : 1;
}

#else
int main(int argc, char **argv) {
    pydev_cli_begin(&tool, argc, argv);
    fputs("syswatch: supported on Linux only\n", stderr);
    return 1;
}
#endif
