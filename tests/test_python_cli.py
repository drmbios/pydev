"""Terminal-safety and CLI-contract regression tests for the Python edition.

Every tool that prints file names, file contents, /proc data or database values is run on input
whose name or content holds an ESC byte; no raw ESC may reach stdout or stderr.
"""

import _pathsetup  # noqa: F401  (adds python/ to sys.path)
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from pycommon import question_marks, terminal_text

ROOT = Path(__file__).resolve().parents[1]
ESC = "\x1b"
EICAR = b"X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*"


class PythonCliSafety(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path = Path(self.tmp.name)
        self.bad = self.path / f"bad{ESC}[2Jname"

    def run_tool(self, name, *args, env=None, stdin=b""):
        result = subprocess.run([sys.executable, str(ROOT / "python" / f"{name}.py"), *map(str, args)],
                                input=stdin, capture_output=True, timeout=60, cwd=self.path,
                                env=dict(os.environ, **(env or {})))
        for stream, data in (("stdout", result.stdout), ("stderr", result.stderr)):
            self.assertNotIn(b"\x1b", data, f"{name} {args}: raw ESC on {stream}")
        return result

    def test_helpers_match_rust_escaping(self):
        self.assertEqual(terminal_text(b"a\x1b[2J\\b\xff"), "a\\x1b[2J\\\\b\\xff")
        self.assertEqual(terminal_text("é"), "\\xc3\\xa9")
        self.assertEqual(question_marks(b"\x01ok"), "?ok")

    def test_file_names_and_contents_are_escaped(self):
        self.bad.write_bytes(b"ABC\x1b[2Jxyz\n")
        for name in ("cntr", "checksum", "hexview", "stringsx", "readjson", "rdr2dot0", "parser_html",
                     "contacts", "qasmcheck", "qsim"):
            with self.subTest(tool=name):
                self.run_tool(name, self.bad)
        self.assertIn(b"bad\\x1b[2Jname", self.run_tool("checksum", self.bad).stdout)
        missing = self.path / f"missing{ESC}"
        for name in ("cntr", "checksum", "hexview", "stringsx", "readjson", "linkscan", "lsx"):
            with self.subTest(tool=name, missing=True):
                self.assertNotEqual(self.run_tool(name, missing).returncode, 0)
        self.assertNotEqual(self.run_tool("numconv", f"1{ESC}").returncode, 0)
        self.assertEqual(self.run_tool("syscallx", f"1{ESC}").returncode, 2)

    def test_parsed_values_are_escaped(self):
        html = self.path / "page.html"
        html.write_bytes(b'<a href="x\x1b[2Jy">')
        self.assertIn(b"x\\x1b[2Jy", self.run_tool("parser_html", html).stdout)
        vcard = self.path / "card.vcf"
        vcard.write_bytes(b"BEGIN:VCARD\nFN:A\x1bB\nTEL:1\x1b2\nEND:VCARD\n")
        self.assertIn(b"A\\x1bB", self.run_tool("contacts", vcard).stdout)
        document = self.path / "data.json"
        document.write_bytes(b'{"k":"a\x7f\xc2\x9bb"}')
        for name in ("readjson", "rdr2dot0"):
            self.assertIn(b"\\u009b", self.run_tool(name, document).stdout)
        header = self.path / "unistd.h"
        header.write_bytes(b"#define __NR_evil\x1b[2J 500\n")
        self.assertIn(b"evil\\x1b[2J", self.run_tool("syscallx", "--table", header, "500").stdout)
        sar = self.path / "sar.txt"
        sar.write_bytes(b"line\x1b[2J\n")
        self.assertIn(b"line?[2J", self.run_tool("syswatch", "--sar", sar).stdout)

    def test_directory_tools_escape_names(self):
        self.bad.write_bytes(EICAR)
        os.link(self.bad, self.path / "alias")
        self.assertIn(b"\\x1b", self.run_tool("lsx", self.path).stdout)
        self.assertIn(b"bad?[2Jname", self.run_tool("linkscan", self.bad, self.path).stdout)
        self.assertIn(b"AV-TEST-001", self.run_tool("antivermis", self.bad).stdout)
        self.assertIn(b"out\\x1b", self.run_tool("write2file", self.path / f"out{ESC}", "text").stdout)
        autostart = self.path / ".config" / "autostart"
        autostart.mkdir(parents=True)
        (autostart / f"entry{ESC}").write_text("x")
        self.assertIn(b"entry?", self.run_tool("autostartx", env={"HOME": str(self.path)}).stdout)

    def test_database_values_are_escaped(self):
        database = self.path / "app.db"
        self.run_tool("sql", database, "add", f"name{ESC}", f"answer{ESC}")
        self.assertIn(b"name\\x1b - answer\\x1b", self.run_tool("sql", database, "list").stdout)

    def test_signature_labels_are_escaped(self):
        sample = self.path / "sample"
        sample.write_bytes(b"abc")
        database = self.path / "signatures.db"
        database.write_bytes(b"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad:3:lab\x1bel\n")
        result = self.run_tool("antivermis", "--db", database, sample)
        self.assertEqual(result.returncode, 1)
        self.assertIn(b"lab\\x1bel", result.stdout)
        database.write_bytes(b"ANTIVERMIS-SIGDB 1\n")
        self.assertEqual(self.run_tool("antivermis", "--db", database, sample).returncode, 2)

    @unittest.skipUnless(sys.platform.startswith("linux") and shutil.which("strace"), "needs Linux strace")
    def test_traceflow_escapes_command(self):
        program = self.path / f"t{ESC}rue"
        program.symlink_to(shutil.which("true"))
        result = self.run_tool("traceflow", program)
        self.assertEqual(result.returncode, 0)
        self.assertIn(b"exited=0", result.stdout)

    def test_usage_errors_are_escaped(self):
        result = self.run_tool("lsx", f"-{ESC}")
        self.assertEqual(result.returncode, 2)
        self.assertTrue(result.stderr.startswith(b"usage: lsx"))


if __name__ == "__main__":
    unittest.main()
