#if defined(__APPLE__)
#define _DARWIN_C_SOURCE
#else
#define _POSIX_C_SOURCE 200809L
#endif

#include <errno.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>
#include <sys/types.h>
#include <sys/utsname.h>
#include <time.h>
#include <unistd.h>

#include "cli.h"

#if defined(__APPLE__)
#include <sys/sysctl.h>
#endif

/* JSON string body: quote, backslash and every byte outside printable ASCII
   escaped, so uname fields can never break or inject into the document. */
static void print_json_text(const char *text) {
    const unsigned char *cursor = (const unsigned char *)text;
    for (; *cursor; ++cursor) {
        if (*cursor == '"' || *cursor == '\\') { putchar('\\'); putchar(*cursor); }
        else if (*cursor >= 0x20U && *cursor <= 0x7eU) putchar(*cursor);
        else printf("\\u%04x", (unsigned)*cursor);
    }
}

static void print_bytes(const char *label, unsigned long long bytes) {
    printf("%-16s %llu bytes (%.2f GiB)\n", label, bytes,
           (double)bytes / (1024.0 * 1024.0 * 1024.0));
}

#if defined(__linux__)
static void linux_details(void) {
    FILE *file = fopen("/proc/cpuinfo", "r");
    char line[1024];
    int model_printed = 0;
    if (file) {
        while (fgets(line, sizeof line, file)) {
            if (!model_printed && (strncmp(line, "model name", 10) == 0 ||
                                   strncmp(line, "Hardware", 8) == 0)) {
                char *colon = strchr(line, ':');
                if (colon) {
                    colon += 1;
                    colon[strcspn(colon, "\r\n")] = '\0';
                    printf("%-16s", "processor");
                    pydev_fputs_escaped(stdout, colon);
                    putchar('\n');
                    model_printed = 1;
                }
            }
        }
        (void)fclose(file);
    }
    file = fopen("/proc/meminfo", "r");
    if (file) {
        unsigned long long kb;
        if (fscanf(file, "MemTotal: %llu kB", &kb) == 1 && kb <= ULLONG_MAX / 1024ULL)
            print_bytes("physical-memory", kb * 1024ULL);
        (void)fclose(file);
    }
}
#elif defined(__APPLE__)
static void apple_details(void) {
    char model[256];
    size_t model_size = sizeof model;
    uint64_t memory = 0;
    size_t memory_size = sizeof memory;
    if (sysctlbyname("machdep.cpu.brand_string", model, &model_size, NULL, 0) != 0) {
        model_size = sizeof model;
        if (sysctlbyname("hw.model", model, &model_size, NULL, 0) != 0) model[0] = '\0';
    }
    model[sizeof model - 1U] = '\0';
    if (model[0]) { printf("%-16s ", "processor"); pydev_fputs_escaped(stdout, model); putchar('\n'); }
    if (sysctlbyname("hw.memsize", &memory, &memory_size, NULL, 0) == 0) print_bytes("physical-memory", memory);
}
#endif

int main(int argc, char **argv) {
    struct utsname system_info;
    long processors = -1;
    long page_size = sysconf(_SC_PAGESIZE);
    int json_output = argc == 2 && strcmp(argv[1], "--json") == 0;
    char timestamp[32];
    time_t now;
    struct tm utc;
    static const struct pydev_tool tool = {"coreinfo", "[--json]",
        "Show the host's kernel, architecture, logical CPU count, page size, processor model and "
        "physical memory. --json prints the get_system_info response (schema 1.0) instead. This "
        "inspects the classical host only."};
    pydev_cli_begin(&tool, argc, argv);
    if (argc > 2 || (argc == 2 && !json_output)) pydev_usage(&tool);
    if (uname(&system_info) != 0) { fprintf(stderr, "coreinfo: uname: %s\n", strerror(errno)); return 1; }
#if defined(__APPLE__)
    {
        int logical = 0;
        size_t logical_size = sizeof logical;
        if (sysctlbyname("hw.logicalcpu", &logical, &logical_size, NULL, 0) == 0) processors = logical;
    }
#elif defined(_SC_NPROCESSORS_ONLN)
    processors = sysconf(_SC_NPROCESSORS_ONLN);
#endif
    if (json_output) {
        now = time(NULL);
        if (gmtime_r(&now, &utc) == NULL || strftime(timestamp, sizeof timestamp, "%Y-%m-%dT%H:%M:%SZ", &utc) == 0U)
            snprintf(timestamp, sizeof timestamp, "1970-01-01T00:00:00Z");
        printf("{\"schema_version\":\"1.0\",\"tool\":\"get_system_info\",\"implementation_version\":\"c-1.0\","
               "\"request_id\":\"c-%ld-%lld\",\"observed_at_utc\":\"%s\",\"completed_at_utc\":\"%s\",\"duration_ms\":0.0,"
               "\"platform\":{\"system\":\"", (long)getpid(), (long long)now, timestamp, timestamp);
        print_json_text(system_info.sysname); fputs("\",\"release\":\"", stdout);
        print_json_text(system_info.release); fputs("\",\"machine\":\"", stdout);
        print_json_text(system_info.machine);
        fputs("\"},\"capabilities\":{\"cross_platform\":true},\"status\":\"success\",\"data\":{\"system\":\"", stdout);
        print_json_text(system_info.sysname); fputs("\",\"kernel\":\"", stdout);
        print_json_text(system_info.release); fputs("\",\"architecture\":\"", stdout);
        print_json_text(system_info.machine);
        printf("\",\"logical_cpus\":%ld,\"page_size_bytes\":%ld,\"evidence_id\":\"E0001\"},"
               "\"evidence\":[{\"evidence_id\":\"E0001\",\"kind\":\"system_info\",\"source\":\"uname/sysconf\"}],"
               "\"warnings\":[],\"errors\":[],\"coverage\":{\"scanned\":1,\"skipped\":0,\"failed\":0,\"truncated\":0,\"limit_reasons\":[]}}\n",
               processors, page_size);
        return fflush(stdout) == 0 && !ferror(stdout) ? 0 : 1;
    }
    printf("%-16s ", "system"); pydev_fputs_escaped(stdout, system_info.sysname);
    putchar(' '); pydev_fputs_escaped(stdout, system_info.release);
    printf("\n%-16s ", "architecture"); pydev_fputs_escaped(stdout, system_info.machine);
    putchar('\n');
    if (processors > 0) printf("%-16s %ld\n", "logical-cpus", processors);
    if (page_size > 0) printf("%-16s %ld bytes\n", "page-size", page_size);
#if defined(__linux__)
    linux_details();
#elif defined(__APPLE__)
    apple_details();
#endif
    return fflush(stdout) == 0 && !ferror(stdout) ? 0 : 1;
}
