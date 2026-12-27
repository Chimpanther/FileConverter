#!/usr/bin/env python3
"""Assemble the third-party Windows backends next to the Rust binaries.

    python3 tools/fetch-backends.py <output directory>

* ffmpeg.exe, gsdll64.dll and gswin64c.exe are copied from Middleware/, the
  same binaries the C# product ships.
* ImageMagick (which replaces the in-process Magick.NET of the C# product) is
  downloaded from the MSYS2 ucrt64 repository exactly as pinned in
  imagemagick.lock.json and verified against its SHA-256 digests.

Needs `tar` with zstd support (bsdtar on Windows 11, or GNU tar + zstd).
"""

import hashlib
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import urllib.request

REPOSITORY_ROOT = pathlib.Path(__file__).resolve().parents[1]
MIDDLEWARE = REPOSITORY_ROOT / "Middleware"
LOCK = REPOSITORY_ROOT / "tools" / "imagemagick.lock.json"


# Libraries whose own dependencies are not shipped (graphviz, libuhdr, Python),
# so they cannot be loaded. None serves an input or output type of the product,
# and nothing shipped imports them. The .la files announce the coder modules.
UNLOADABLE = {
    "dot.dll",
    "dot.la",
    "uhdr.dll",
    "uhdr.la",
    "libPyImath_Python3_14-3_2.dll",
}


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def fetch(repository, package, cache):
    target = cache / package["file"]
    if not target.exists() or sha256(target) != package["sha256"]:
        url = f"{repository}/{package['file'].replace('~', '%7E')}"
        partial = target.with_suffix(".partial")
        urllib.request.urlretrieve(url, partial)
        partial.replace(target)
    actual = sha256(target)
    if actual != package["sha256"]:
        target.unlink()
        raise SystemExit(f"digest mismatch for {package['file']}: {actual}")
    return target


def wanted(relative):
    """Runtime files only: no headers, import libraries, docs or tools."""
    parts = relative.parts
    if relative.name in UNLOADABLE:
        return False
    if parts[0] == "bin":
        return relative.suffix.lower() == ".dll" or relative.name == "magick.exe"
    if parts[0] == "lib" and len(parts) > 1 and parts[1].startswith(("ImageMagick", "libheif")):
        return relative.suffix.lower() in {".dll", ".xml", ".la"}
    if parts[0] in {"etc", "share"} and len(parts) > 1 and parts[1].startswith("ImageMagick"):
        return relative.suffix.lower() == ".xml"
    return parts[0] == "share" and len(parts) > 1 and parts[1] == "licenses"


def main():
    if len(sys.argv) != 2 or sys.argv[1].startswith("-"):
        raise SystemExit(__doc__)
    output = pathlib.Path(sys.argv[1]).resolve()
    output.mkdir(parents=True, exist_ok=True)

    for source in ["ffmpeg/ffmpeg.exe", "gs/gsdll64.dll", "gs/gswin64c.exe"]:
        shutil.copy2(MIDDLEWARE / source, output / pathlib.Path(source).name)
    licenses = output / "licenses"
    licenses.mkdir(exist_ok=True)
    shutil.copy2(MIDDLEWARE / "ffmpeg" / "LICENSE", licenses / "ffmpeg-LICENSE.txt")

    lock = json.loads(LOCK.read_text(encoding="utf-8"))
    cache = REPOSITORY_ROOT / "target" / "backend-cache"
    cache.mkdir(parents=True, exist_ok=True)
    magick = output / "magick"
    if magick.exists():
        shutil.rmtree(magick)

    for package in lock["packages"]:
        archive = fetch(lock["repository"], package, cache)
        with tempfile.TemporaryDirectory() as temporary:
            subprocess.run(["tar", "-xf", str(archive), "-C", temporary], check=True)
            # Meta packages have no ucrt64/ tree at all.
            root = pathlib.Path(temporary) / "ucrt64"
            for path in root.rglob("*"):
                if path.is_file() and wanted(path.relative_to(root)):
                    destination = magick / path.relative_to(root)
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(path, destination)

    print(f"backends assembled in {output}")


if __name__ == "__main__":
    main()
