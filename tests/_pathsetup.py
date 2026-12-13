"""Put the Python section (python/) on sys.path for the test modules."""

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PYTHON_DIR = ROOT / "python"
C_BIN = ROOT / "bin" / "c"
RUST_BIN = ROOT / "rust" / "target" / "release"

if str(PYTHON_DIR) not in sys.path:
    sys.path.insert(0, str(PYTHON_DIR))
