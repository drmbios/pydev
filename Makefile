CC ?= cc
CPPFLAGS ?=
CFLAGS ?= -std=c11 -O2 -Wall -Wextra -Wpedantic -Wconversion -Wshadow
LDFLAGS ?=
BIN_DIR := bin/c
COMMON := c/common.c
TOOLS := cntr codebreaker parser_html qpipper rdr2dot0 readjson sql contacts ttt write2file \
	checksum hexview stringsx randpass syscallx lsx traceflow syswatch sessionx procexp \
	coreinfo clockres numconv linkscan autostartx whoisx antivermis \
	pqcheck pqkey qasmcheck qsim qbudget
SQLITE_PROBE_CFLAGS := $(filter-out -g,$(CFLAGS))
SQLITE_AVAILABLE ?= $(shell $(CC) $(CPPFLAGS) $(SQLITE_PROBE_CFLAGS) c/sqlite_probe.c $(LDFLAGS) -lsqlite3 -o /dev/null >/dev/null 2>&1 && echo 1 || echo 0)
CURL_AVAILABLE ?= $(shell $(CC) $(CPPFLAGS) $(SQLITE_PROBE_CFLAGS) c/curl_probe.c $(LDFLAGS) -lcurl -o /dev/null >/dev/null 2>&1 && echo 1 || echo 0)

ifeq ($(SQLITE_AVAILABLE),1)
SQLITE_CPPFLAGS := -DPYDEV_HAVE_SQLITE3=1
SQLITE_LIBS := -lsqlite3
else
SQLITE_CPPFLAGS := -DPYDEV_HAVE_SQLITE3=0
SQLITE_LIBS :=
endif

ifeq ($(CURL_AVAILABLE),1)
CURL_CPPFLAGS := -DPYDEV_HAVE_CURL=1
CURL_LIBS := -lcurl
else
CURL_CPPFLAGS := -DPYDEV_HAVE_CURL=0
CURL_LIBS :=
endif

.PHONY: all clean check python-check mcp-check check-no-sqlite check-no-curl sanitize
all: $(TOOLS:%=$(BIN_DIR)/%)

$(BIN_DIR):
	mkdir -p $@

$(BIN_DIR)/cntr: c/cntr.c $(COMMON) c/common.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< $(COMMON) $(LDFLAGS) -o $@
$(BIN_DIR)/codebreaker: c/codebreaker.c $(COMMON) c/common.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< $(COMMON) $(LDFLAGS) -o $@
$(BIN_DIR)/parser_html: c/parser_html.c $(COMMON) c/common.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< $(COMMON) $(LDFLAGS) -o $@
$(BIN_DIR)/rdr2dot0: c/rdr2dot0.c c/jsonfmt.c $(COMMON) | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $^ $(LDFLAGS) -o $@
$(BIN_DIR)/readjson: c/readjson.c c/jsonfmt.c $(COMMON) | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $^ $(LDFLAGS) -o $@
$(BIN_DIR)/contacts: c/contacts.c $(COMMON) | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $^ $(LDFLAGS) -o $@
$(BIN_DIR)/checksum: c/checksum.c $(COMMON) c/common.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< $(COMMON) $(LDFLAGS) -o $@
$(BIN_DIR)/hexview: c/hexview.c $(COMMON) c/common.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< $(COMMON) $(LDFLAGS) -o $@
$(BIN_DIR)/stringsx: c/stringsx.c $(COMMON) c/common.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< $(COMMON) $(LDFLAGS) -o $@
$(BIN_DIR)/randpass: c/randpass.c $(COMMON) c/common.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< $(COMMON) $(LDFLAGS) -o $@
$(BIN_DIR)/syscallx: c/syscallx.c $(COMMON) c/common.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< $(COMMON) $(LDFLAGS) -o $@
$(BIN_DIR)/antivermis: c/antivermis.c c/av_sha256.c c/av_update.c $(COMMON) c/av_sha256.h c/av_update.h c/common.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CURL_CPPFLAGS) $(CFLAGS) c/antivermis.c c/av_sha256.c c/av_update.c $(COMMON) $(LDFLAGS) $(CURL_LIBS) -o $@
$(BIN_DIR)/sql: c/sql.c | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(SQLITE_CPPFLAGS) $(CFLAGS) $< $(LDFLAGS) $(SQLITE_LIBS) -o $@
$(BIN_DIR)/pqcheck $(BIN_DIR)/pqkey: $(BIN_DIR)/%: c/%.c c/pqcommon.c c/pqcommon.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< c/pqcommon.c $(LDFLAGS) -o $@
$(BIN_DIR)/qasmcheck $(BIN_DIR)/qsim $(BIN_DIR)/qbudget: $(BIN_DIR)/%: c/%.c c/quantum.c c/quantum.h | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< c/quantum.c $(LDFLAGS) -lm -o $@
$(BIN_DIR)/%: c/%.c | $(BIN_DIR)
	$(CC) $(CPPFLAGS) $(CFLAGS) $< $(LDFLAGS) -o $@

check: all
	sh tests/test_c_tools.sh
	python3 -m unittest discover -v -s tests -p 'test_quantum.py'

python-check:
	python3 -m compileall -q .
	python3 -m unittest -v test_apps.py
	python3 -m unittest discover -v -s tests -p 'test_*.py'

mcp-check:
	python3 tests/mcp_integration.py

check-no-sqlite: clean
	$(MAKE) SQLITE_AVAILABLE=0 $(BIN_DIR)/sql
	$(BIN_DIR)/sql --backend | grep -q '^unavailable'
	! $(BIN_DIR)/sql test.db list >/dev/null 2>&1

check-no-curl: clean
	$(MAKE) CURL_AVAILABLE=0 $(BIN_DIR)/antivermis
	! $(BIN_DIR)/antivermis --update-capability | grep -q '^https'
	printf clean > $(BIN_DIR)/antivermis-clean-test
	$(BIN_DIR)/antivermis $(BIN_DIR)/antivermis-clean-test | grep -q 'findings=0'

sanitize: clean
	$(MAKE) CFLAGS="-std=c11 -O1 -g -Wall -Wextra -Wpedantic -fsanitize=address,undefined -fno-omit-frame-pointer" LDFLAGS="-fsanitize=address,undefined" check

clean:
	rm -rf $(BIN_DIR)
