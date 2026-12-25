#!/usr/bin/env python3
"""Collects the license texts for the installer.

    python installer/licenses.py target/licenses

The Rust libraries come from `cargo metadata`, the texts of mpv from its
source at the version of get-mpv.ps1.
"""

import json
import re
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OWN = {
    "BeaverTV.txt": "LICENSE",
    "CatTube.txt": "crates/cattube-core/LICENSE",
    "Catfyn.txt": "crates/catfyn-core/LICENSE",
    "CatOS TV.txt": "crates/tv-ui/LICENSE-CatOSTV.txt",
    "Logos.txt": "crates/tv-ui/assets/logos/README.md",
    "Inter font.txt": "crates/tv-ui/assets/fonts/LICENSE-Inter.txt",
    "Upscaling shaders.txt": "assets/shaders/LICENSE.txt",
    "Upscaling shaders LGPL 3.txt": "assets/shaders/LICENSE-RAVU.txt",
}
TARGET = "x86_64-pc-windows-msvc"
LINE = "=" * 78
INTRO = """The Rust libraries in BeaverTV and their licenses. A few come without a text
of their own. For those, the text of the same license further down counts.

"""


def rust_libraries():
    data = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--format-version=1", "--locked", f"--filter-platform={TARGET}"],
            cwd=ROOT, check=True, capture_output=True, encoding="utf-8",
        ).stdout
    )  # fmt: skip
    needed = {node["id"] for node in data["resolve"]["nodes"]}
    for package in sorted(data["packages"], key=lambda p: (p["name"], p["version"])):
        if package["id"] not in needed or not package["source"]:
            continue
        folder = Path(package["manifest_path"]).parent
        texts = [
            file.read_text(encoding="utf-8", errors="replace").strip()
            for file in sorted(folder.iterdir())
            if file.is_file() and re.match(r"(?i)(licen[cs]e|copying|notice|unlicense|ofl)", file.name)
        ] + [
            # The fonts of egui have theirs beside them.
            f"{file.stem}\n\n" + file.read_text(encoding="utf-8", errors="replace").strip()
            for file in sorted((folder / "fonts").glob("*.txt"))
        ]
        about = f"{package['name']} {package['version']} ({package['license'] or 'see below'})"
        where = package["repository"] or package["homepage"] or ""
        yield "\n".join([LINE, about, where, LINE, "", *texts, ""])


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    for name, source in OWN.items():
        shutil.copyfile(ROOT / source, out / name)
    (out / "Rust libraries.txt").write_text(INTRO + "\n".join(rust_libraries()), encoding="utf-8")

    version = re.search(r"\$version = '(.+)'", (ROOT / "installer/get-mpv.ps1").read_text())[1]
    for name, file in {
        "mpv GPL 2.txt": f"mpv-player/mpv/v{version}/LICENSE.GPL",
        "mpv GPL 3.txt": "FFmpeg/FFmpeg/n8.0/COPYING.GPLv3",
        "mpv Copyright.txt": f"mpv-player/mpv/v{version}/Copyright",
    }.items():
        url = f"https://raw.githubusercontent.com/{file}"
        with urllib.request.urlopen(url, timeout=60) as answer:
            (out / name).write_bytes(answer.read())
    (out / "mpv.txt").write_text(
        f"mpv {version} is a separate program in the folder \"mpv\". It is the unchanged build of\n"
        f"the mpv project (https://mpv.io), under the GNU General Public License, version 2 or\n"
        f"later. Built into it are FFmpeg, also under the GPL, and other libraries.\n\n"
        f"Its complete source is next to every download of BeaverTV:\n"
        f"mpv-{version}-source.tar on https://github.com/MarkVebeer/beavertv/releases\n\n"
        f"You may replace mpv.exe with another build.\n\n"
        f"The files msvcp140*.dll and vcruntime140*.dll beside it are the Microsoft Visual C++\n"
        f"runtime, under Microsoft's license for redistributable code.\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
