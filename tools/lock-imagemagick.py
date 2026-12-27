#!/usr/bin/env python3
"""Resolve the ImageMagick runtime closure from the MSYS2 ucrt64 repository.

Writes tools/imagemagick.lock.json (package file names and SHA-256 digests).
Run only when deliberately moving to a new ImageMagick; fetch-backends.py
consumes the lock file and never consults the repository database.

Needs `tar` with zstd support.
"""

import json
import pathlib
import re
import subprocess
import tempfile
import urllib.request

REPOSITORY = "https://repo.msys2.org/mingw/ucrt64"
ROOT_PACKAGES = ["mingw-w64-ucrt-x86_64-imagemagick"]
# Optional ImageMagick delegates that the original build had and users may rely
# on (HEIC, RAW, SVG, JPEG XL, OpenEXR).
EXTRA_PACKAGES = [
    "mingw-w64-ucrt-x86_64-libheif",
    "mingw-w64-ucrt-x86_64-libraw",
    "mingw-w64-ucrt-x86_64-librsvg",
    "mingw-w64-ucrt-x86_64-libjxl",
    "mingw-w64-ucrt-x86_64-openexr",
]


def fields(text):
    result, key = {}, None
    for line in text.splitlines():
        if line.startswith("%") and line.endswith("%"):
            key = line.strip("%")
            result[key] = []
        elif line and key:
            result[key].append(line)
    return result


def load_database(directory):
    packages, provides = {}, {}
    for desc in directory.glob("*/desc"):
        entry = fields(desc.read_text(encoding="utf-8"))
        name = entry["NAME"][0]
        packages[name] = entry
        for provided in entry.get("PROVIDES", []):
            provides.setdefault(re.split(r"[<>=]", provided)[0], name)
    return packages, provides


def resolve(packages, provides, roots):
    seen, queue = set(), list(roots)
    while queue:
        wanted = re.split(r"[<>=]", queue.pop())[0]
        name = wanted if wanted in packages else provides.get(wanted)
        if name is None:
            raise SystemExit(f"unresolvable dependency: {wanted}")
        if name not in seen:
            seen.add(name)
            queue.extend(packages[name].get("DEPENDS", []))
    return sorted(seen)


def main():
    with tempfile.TemporaryDirectory() as temporary:
        work = pathlib.Path(temporary)
        database = work / "ucrt64.db"
        urllib.request.urlretrieve(f"{REPOSITORY}/ucrt64.db", database)
        (work / "db").mkdir()
        subprocess.run(["tar", "-xf", database, "-C", work / "db"], check=True)
        packages, provides = load_database(work / "db")

    lock = [
        {
            "name": name,
            "version": packages[name]["VERSION"][0],
            "file": packages[name]["FILENAME"][0],
            "sha256": packages[name]["SHA256SUM"][0],
            "license": packages[name].get("LICENSE", []),
        }
        for name in resolve(packages, provides, ROOT_PACKAGES + EXTRA_PACKAGES)
    ]
    target = pathlib.Path(__file__).with_name("imagemagick.lock.json")
    target.write_text(json.dumps({"repository": REPOSITORY, "packages": lock}, indent=1) + "\n", encoding="utf-8")
    print(f"locked {len(lock)} packages")


if __name__ == "__main__":
    main()
