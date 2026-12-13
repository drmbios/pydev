#include <stdio.h>
#include <string.h>

#include "cli.h"

#ifndef PYDEV_HAVE_SQLITE3
#define PYDEV_HAVE_SQLITE3 0
#endif

static const struct pydev_tool tool = {"sql",
    "--backend\n       sql DATABASE list\n       sql DATABASE add NAME ANSWER",
    "Store question-and-answer categories in an SQLite database and list them. 'add' inserts NAME "
    "with ANSWER or replaces the answer of an existing NAME (NAME at most 4096 bytes, ANSWER at "
    "most 65536 bytes); 'list' prints every entry ordered by name. '--backend' reports the linked "
    "SQLite version, or 'unavailable' when this build has no SQLite support. Stored text is "
    "escaped before it is printed."};

#if PYDEV_HAVE_SQLITE3

#include <sqlite3.h>

static int initialize(sqlite3 *database) {
    const char *query =
        "CREATE TABLE IF NOT EXISTS category ("
        "id INTEGER PRIMARY KEY AUTOINCREMENT,"
        "name TEXT NOT NULL UNIQUE,"
        "answer TEXT NOT NULL)";
    char *error = NULL;
    int result = sqlite3_exec(database, query, NULL, NULL, &error);

    if (result != SQLITE_OK) {
        fprintf(stderr, "sql: sqlite: %s\n", error ? error : sqlite3_errmsg(database));
        sqlite3_free(error);
    }
    return result;
}

static int add_category(sqlite3 *database, const char *name, const char *answer) {
    const char *query =
        "INSERT INTO category(name,answer) VALUES(?,?) "
        "ON CONFLICT(name) DO UPDATE SET answer=excluded.answer";
    sqlite3_stmt *statement = NULL;
    int result = 1;

    if (sqlite3_prepare_v2(database, query, -1, &statement, NULL) != SQLITE_OK ||
        sqlite3_bind_text(statement, 1, name, -1, SQLITE_TRANSIENT) != SQLITE_OK ||
        sqlite3_bind_text(statement, 2, answer, -1, SQLITE_TRANSIENT) != SQLITE_OK ||
        sqlite3_step(statement) != SQLITE_DONE) {
        fprintf(stderr, "sql: sqlite: %s\n", sqlite3_errmsg(database));
    } else {
        fputs("Saved: ", stdout);
        pydev_fputs_escaped(stdout, name);
        putchar('\n');
        result = 0;
    }
    if (statement) sqlite3_finalize(statement);
    return result;
}

static int list_categories(sqlite3 *database) {
    const char *query =
        "SELECT id,name,answer FROM category ORDER BY name COLLATE NOCASE";
    sqlite3_stmt *statement = NULL;
    int step;
    int result = 1;

    if (sqlite3_prepare_v2(database, query, -1, &statement, NULL) != SQLITE_OK) {
        fprintf(stderr, "sql: sqlite: %s\n", sqlite3_errmsg(database));
        return 1;
    }
    while ((step = sqlite3_step(statement)) == SQLITE_ROW) {
        const unsigned char *name = sqlite3_column_text(statement, 1);
        const unsigned char *answer = sqlite3_column_text(statement, 2);
        /* Stored text is untrusted (any writer of the database): escape it,
           including embedded NULs, using the column byte lengths. */
        printf("%lld: ", sqlite3_column_int64(statement, 0));
        pydev_fwrite_escaped(stdout, name ? (const void *)name : "",
                             name ? (size_t)sqlite3_column_bytes(statement, 1) : 0U);
        fputs(" - ", stdout);
        pydev_fwrite_escaped(stdout, answer ? (const void *)answer : "",
                             answer ? (size_t)sqlite3_column_bytes(statement, 2) : 0U);
        putchar('\n');
    }
    if (step == SQLITE_DONE) result = 0;
    else fprintf(stderr, "sql: sqlite: %s\n", sqlite3_errmsg(database));
    sqlite3_finalize(statement);
    return result;
}

int main(int argc, char **argv) {
    sqlite3 *database = NULL;
    int result = 1;

    pydev_cli_begin(&tool, argc, argv);
    if (argc == 2 && strcmp(argv[1], "--backend") == 0) {
        printf("sqlite3 %s\n", sqlite3_libversion());
        return 0;
    }
    if (argc < 3 || argc > 5 ||
        (strcmp(argv[2], "list") != 0 && strcmp(argv[2], "add") != 0))
        pydev_usage(&tool);
    if ((!strcmp(argv[2], "list") && argc != 3) ||
        (!strcmp(argv[2], "add") && argc != 5))
        pydev_usage(&tool);
    if (argc == 5 && (strlen(argv[3]) > 4096U || strlen(argv[4]) > 65536U))
        pydev_usage_error(&tool, "name or answer exceeds size limit");
    if (sqlite3_open_v2(argv[1], &database,
                        SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, NULL) != SQLITE_OK) {
        fprintf(stderr, "sql: sqlite: %s\n", database ? sqlite3_errmsg(database) : "open failed");
        goto done;
    }
    if (sqlite3_busy_timeout(database, 3000) != SQLITE_OK) {
        fprintf(stderr, "sql: sqlite: %s\n", sqlite3_errmsg(database));
        goto done;
    }
    if (initialize(database) != SQLITE_OK) goto done;
    result = !strcmp(argv[2], "add")
        ? add_category(database, argv[3], argv[4])
        : list_categories(database);

done:
    if (database && sqlite3_close(database) != SQLITE_OK) {
        fputs("sql: sqlite: failed to close database cleanly\n", stderr);
        result = 1;
    }
    if (fflush(stdout) != 0 || ferror(stdout)) result = 1;
    return result;
}

#else

int main(int argc, char **argv) {
    pydev_cli_begin(&tool, argc, argv);
    if (argc == 2 && strcmp(argv[1], "--backend") == 0) {
        puts("unavailable (SQLite 3 headers or library not found at build time)");
        return 0;
    }
    fputs(
        "sql: SQLite 3 support is unavailable in this build.\n"
        "Install the SQLite development package and rebuild:\n"
        "  Debian/Ubuntu: libsqlite3-dev\n"
        "  Fedora/RHEL:   sqlite-devel\n"
        "  Arch Linux:    sqlite\n",
        stderr);
    return 3;
}

#endif
