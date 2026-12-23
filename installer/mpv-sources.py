#!/usr/bin/env python3
"""Collects the source of the mpv in the installer, which the GPL asks for:
mpv, its build scripts and the libraries that are built into it.

    python installer/mpv-sources.py mpv-0.42.0-source.tar

The mpv project builds most libraries from their newest source. So this takes
what was the newest when it built this mpv. FFmpeg is the exact commit that
mpv.exe names.
"""

import configparser
import hashlib
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

VERSION = "0.42.0"
BUILT = "2026-11-04T23:55:00Z"

# name: (repository, branch, commit or None for the newest at BUILT)
REPOSITORIES = {
    "ffmpeg": ("https://gitlab.freedesktop.org/gstreamer/meson-ports/ffmpeg.git", "meson-9.0", "7cb5051"),
    "libass": ("https://github.com/libass/libass", "master", None),
    "libplacebo": ("https://code.videolan.org/videolan/libplacebo.git", "master", None),
    "dav1d": ("https://code.videolan.org/videolan/dav1d.git", "master", None),
    "aom": ("https://aomedia.googlesource.com/aom", "main", None),
    "libjxl": ("https://github.com/libjxl/libjxl", "main", None),
    "subrandr": ("https://github.com/afishhh/subrandr", "master", None),
    "shaderc": ("https://github.com/google/shaderc", "main", None),
    "glslang": ("https://github.com/KhronosGroup/glslang", "main", None),
    "spirv-tools": ("https://github.com/KhronosGroup/SPIRV-Tools", "main", None),
    "spirv-headers": ("https://github.com/KhronosGroup/SPIRV-Headers", "main", None),
    "spirv-cross": ("https://github.com/KhronosGroup/SPIRV-Cross", "main", None),
    "vulkan-loader": ("https://github.com/KhronosGroup/Vulkan-Loader", "main", None),
    # Where the build finds the libraries below, with its changes to them.
    "wrapdb": ("https://github.com/mesonbuild/wrapdb", "master", None),
}
# What libjxl has inside, at the commits that it names.
INSIDE_LIBJXL = {
    "brotli": "https://github.com/google/brotli",
    "highway": "https://github.com/google/highway",
    "skcms": "https://skia.googlesource.com/skcms",
}
WRAPS = [
    "curl", "expat", "freetype2", "fribidi", "google-brotli", "harfbuzz", "lcms2",
    "libjpeg-turbo", "libpng", "libpsl", "luajit", "mujs", "nghttp2", "uchardet", "xxhash",
    "zlib",
]  # fmt: skip
FILES = {
    f"mpv-{VERSION}.tar.gz": f"https://github.com/mpv-player/mpv/archive/refs/tags/v{VERSION}.tar.gz",
    "vapoursynth-R80.tar.gz": "https://github.com/vapoursynth/vapoursynth/archive/refs/tags/R80.tar.gz",
    "AMF-headers-1.5.0.tar.gz": "https://github.com/GPUOpen-LibrariesAndSDKs/AMF/releases/download/v1.5.0/AMF-headers-v1.5.0.tar.gz",
}


def git(folder, *args):
    done = subprocess.run(["git", "-C", str(folder), *args], capture_output=True, text=True)
    if done.returncode:
        raise RuntimeError(f"git {' '.join(args)}: {done.stderr.strip()}")
    return done.stdout.strip()


def download(url, to):
    request = urllib.request.Request(url, headers={"User-Agent": "curl/8"})
    with urllib.request.urlopen(request, timeout=120) as answer:
        to.write_bytes(answer.read())


def repository(name, out, work):
    url, branch, commit = REPOSITORIES[name]
    history = work / name
    history.mkdir()
    git(history, "init", "--quiet", "--bare")
    git(history, "remote", "add", "origin", url)
    # Only the list of commits.
    git(history, "fetch", "--quiet", "--filter=tree:0", "origin", branch)
    if commit:
        commit = git(history, "rev-parse", f"{commit}^{{commit}}")
    else:
        commit = git(history, "rev-list", "-1", f"--before={BUILT}", "FETCH_HEAD")
    return archive(name, url, commit, out, work)


def archive(name, url, commit, out, work):
    # Not from the list of commits, which would load every file by itself.
    files = work / f"{name}-files"
    files.mkdir()
    git(files, "init", "--quiet", "--bare")
    git(files, "fetch", "--quiet", "--depth=1", url, commit)
    to = out / f"{name}-{commit[:12]}.tar.gz"
    git(files, "archive", f"--prefix={name}/", f"--output={to.resolve()}", "FETCH_HEAD")
    print(f"{name}: {commit}", flush=True)
    return f"{name}: {url} {commit}"


def inside_libjxl(name, out, work):
    # "160000 commit <id>\t<path>"
    entry = git(work / "libjxl-files", "ls-tree", "FETCH_HEAD", f"third_party/{name}")
    return archive(f"libjxl-{name}", INSIDE_LIBJXL[name], entry.split()[2], out, work)


def wrap(name, out, wrapdb):
    text = git(wrapdb, "show", f"FETCH_HEAD:subprojects/{name}.wrap")
    parser = configparser.ConfigParser(interpolation=None)
    parser.read_string(text)
    about = parser["wrap-file"]
    to = out / about["source_filename"]
    # The first address may be gone, or answer with a page instead of the file.
    for address in ("source_url", "source_fallback_url"):
        url = about.get(address)
        try:
            if url:
                download(url, to)
                if hashlib.sha256(to.read_bytes()).hexdigest() == about["source_hash"]:
                    break
                print(f"{url} is not the expected file", flush=True)
        except OSError as error:
            print(f"{url}: {error}", flush=True)
    else:
        raise RuntimeError(f"no address has the expected {to.name}")
    print(to.name, flush=True)
    return f"{name}: {url}"


def main():
    target = Path(sys.argv[1])
    folder = f"mpv-{VERSION}-source"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        out, work = Path(temp, folder), Path(temp, "work")
        out.mkdir()
        work.mkdir()
        with ThreadPoolExecutor(6) as pool:
            files = [pool.submit(download, url, out / name) for name, url in FILES.items()]
            found = list(pool.map(lambda name: repository(name, out, work), REPOSITORIES))
            found += pool.map(lambda name: inside_libjxl(name, out, work), INSIDE_LIBJXL)
            found += pool.map(lambda name: wrap(name, out, work / "wrapdb-files"), WRAPS)
            for file in files:
                file.result()
        (out / "README.txt").write_text(
            f"Source of mpv {VERSION} for Windows (x86_64-pc-windows-msvc), as built by the mpv\n"
            f"project and shipped unchanged with BeaverTV.\n\n"
            f"The build is ci/build-win32.ps1 in mpv-{VERSION}.tar.gz.\n\n"
            + "\n".join([*found, *(f"{name}: {url}" for name, url in FILES.items())])
            + "\n",
            encoding="utf-8",
        )
        with tarfile.open(target, "w") as tar:
            tar.add(out, folder)
    print(f"{target}: {target.stat().st_size / 1e6:.0f} MB")


if __name__ == "__main__":
    main()
