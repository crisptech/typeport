"""Build the library and put it beside the Python package.

Usage: python tools/build.py
"""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main() -> int:
    done = subprocess.run(["cargo", "build", "--release"], cwd=ROOT, check=False)
    if done.returncode:
        return done.returncode
    name = "typeport.dll" if sys.platform == "win32" else ("libtypeport.dylib" if sys.platform == "darwin" else "libtypeport.so")
    built = ROOT / "target" / "release" / name
    shutil.copy2(built, ROOT / "python" / "typeport" / name)
    print(f"{name}: {built.stat().st_size} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
