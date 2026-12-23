#!/usr/bin/env python3
"""Prints the text of a release: what CHANGELOG.md says about the version, and
how to install it. Fails when the version has no section there.

    python installer/notes.py 0.1.0
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main():
    version = sys.argv[1]
    changes = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    section = re.search(rf"^## {re.escape(version)}\n(.*?)(?=^## |\Z)", changes, re.M | re.S)
    if not section or not re.search(r"^- ", section[1], re.M):
        sys.exit(f"CHANGELOG.md does not say what changed in {version}")
    install = (ROOT / "installer/release-notes.md").read_text(encoding="utf-8")
    text = f"{section[1].strip()}\n\n### Install\n\n{install}"
    sys.stdout.buffer.write(text.encode("utf-8"))


if __name__ == "__main__":
    main()
