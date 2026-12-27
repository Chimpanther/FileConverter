"""Third-party licence notices that are generated while packaging.

Both notices are derived from what is actually shipped: the Rust crates linked
into the two binaries (from Cargo.lock) and the MSYS2 packages that
contributed files to magick\\ (from imagemagick.lock.json).
"""

import importlib.util
import json
import pathlib
import re
import subprocess

TOOLS = pathlib.Path(__file__).resolve().parent
REPOSITORY = TOOLS.parent

# Licence files a crate may carry, at its root or in a LICENSES/ directory.
LICENCE_FILE = re.compile(r"(?i)^(licen[sc]e|copying|copyright|notice|unlicense)")
# SPDX identifiers whose text is in installer/licenses/standard/.
STANDARD_TEXTS = {"MIT", "Apache-2.0", "BSL-1.0"}


def run(arguments):
    return subprocess.run(
        arguments, cwd=REPOSITORY, check=True, capture_output=True, encoding="utf-8"
    ).stdout


def linked_crates(target):
    """(name, version) of every crate compiled into the shipped binaries."""
    listing = run([
        "cargo", "tree", "--locked", "--edges", "normal,no-proc-macro",
        "--package", "fc-app", "--package", "fc-shell", "--target", target,
        "--prefix", "none", "--format", "{p}",
    ])
    found = set()
    for line in listing.splitlines():
        fields = line.split()
        if len(fields) >= 2 and fields[1].startswith("v"):
            found.add((fields[0], fields[1][1:]))
    return found


def licence_files(directory):
    for path in sorted(directory.iterdir()):
        if path.is_file() and LICENCE_FILE.match(path.name):
            yield path
        elif path.is_dir() and LICENCE_FILE.match(path.name):
            yield from sorted(item for item in path.rglob("*") if item.is_file())


def rust_notice(target):
    metadata = json.loads(run(["cargo", "metadata", "--locked", "--format-version", "1"]))
    wanted = linked_crates(target)
    packages = sorted(
        (
            package for package in metadata["packages"]
            # Workspace members have no source; they are File Converter itself.
            if package["source"] and (package["name"], package["version"]) in wanted
        ),
        key=lambda package: (package["name"], package["version"]),
    )
    if not packages:
        raise SystemExit("no third-party crates found: the cargo tree output changed")

    listing, without_text = [], []
    texts = {}
    for package in packages:
        label = f"{package['name']} {package['version']}"
        expression = package["license"] or "see licence file"
        authors = ", ".join(package["authors"])
        listing.append(f"{label}\n    licence: {expression}")
        if authors:
            listing.append(f"    authors: {authors}")
        if package["repository"]:
            listing.append(f"    source:  {package['repository']}")
        listing.append(f"    crate:   https://crates.io/crates/{package['name']}/{package['version']}")

        directory = pathlib.Path(package["manifest_path"]).parent
        files = list(licence_files(directory))
        if package["license_file"]:
            named = (directory / package["license_file"]).resolve()
            if named.is_file() and named not in (path.resolve() for path in files):
                files.append(named)
        if not files:
            identifiers = set(re.findall(r"[A-Za-z0-9.\-]+", expression))
            if not identifiers & STANDARD_TEXTS:
                raise SystemExit(
                    f"{label} ({expression}) ships no licence file and there is no "
                    "standard text for it in installer/licenses/standard/"
                )
            without_text.append(f"  {label} ({expression})")
        for path in files:
            text = path.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            owners = texts.setdefault(text, [])
            if label not in owners:
                owners.append(label)

    lines = [
        "Rust crates compiled into FileConverter.exe and FileConverterExtension.dll",
        f"Target: {target}. Versions are those of Cargo.lock.",
        "",
        "Where a crate offers a choice of licences, File Converter may be distributed",
        "under any of them. Slint and its i-slint-* crates are used under",
        "GPL-3.0-only, so FileConverter.exe as a whole is distributed under version 3",
        "of the GNU General Public License.",
        "",
        "The Rust standard library (https://github.com/rust-lang/rust) is also linked,",
        "under MIT OR Apache-2.0.",
        "",
        "=" * 72,
        "CRATES",
        "=" * 72,
        *listing,
    ]
    if without_text:
        lines += [
            "",
            "=" * 72,
            "Crates whose package contains no licence file. Their licences are named",
            "above; the standard texts are in the standard\\ folder next to this file.",
            "=" * 72,
            *without_text,
        ]
    for text, owners in sorted(texts.items(), key=lambda item: item[1]):
        lines += ["", "=" * 72, "Licence text of: " + ", ".join(owners), "=" * 72, text]
    return "\n".join(lines) + "\n"


def fetch_backends():
    """tools/fetch-backends.py as a module, to share its file selection."""
    specification = importlib.util.spec_from_file_location(
        "fetch_backends", TOOLS / "fetch-backends.py"
    )
    module = importlib.util.module_from_spec(specification)
    specification.loader.exec_module(module)
    return module


def imagemagick_notice():
    """Lists the packages behind magick\\; needs the archives fetch-backends cached."""
    backends = fetch_backends()
    lock = json.loads(backends.LOCK.read_text(encoding="utf-8"))
    cache = backends.REPOSITORY_ROOT / "target" / "backend-cache"

    entries = []
    for package in lock["packages"]:
        members = subprocess.run(
            ["tar", "-tf", str(cache / package["file"])],
            check=True, capture_output=True, encoding="utf-8",
        ).stdout.splitlines()
        shipped, licences = False, []
        for member in members:
            parts = pathlib.PurePosixPath(member).parts
            if member.endswith("/") or len(parts) < 2 or parts[0] != "ucrt64":
                continue
            relative = pathlib.PurePosixPath(*parts[1:])
            if relative.parts[:2] == ("share", "licenses"):
                licences.append("magick\\" + "\\".join(relative.parts))
            elif backends.wanted(relative):
                shipped = True
        if not shipped:
            continue
        name = package["name"].removeprefix("mingw-w64-ucrt-x86_64-")
        entries.append(f"{name} {package['version']}")
        entries.append(f"    licence: {', '.join(package['license']) or 'not stated by MSYS2'}")
        if licences:
            entries += [f"    text:    {path}" for path in licences]
        else:
            entries.append("    text:    the package has none; see the standard\\ folder")

    lines = [
        "ImageMagick and its libraries",
        "",
        "The magick\\ folder is the unmodified ImageMagick command line tool and the",
        "libraries it needs, as built by the MSYS2 project for its ucrt64",
        "environment. File Converter runs magick.exe as a separate program.",
        "",
        "ImageMagick is distributed under the ImageMagick License; its text is in",
        "magick\\share\\licenses\\imagemagick\\. Several of the libraries are under the",
        "GPL or LGPL, among them the x264 and x265 encoders.",
        "",
        "Source code and build recipes of these packages:",
        "  https://repo.msys2.org/mingw/sources/",
        "  https://github.com/msys2/MINGW-packages",
        "",
        "=" * 72,
        "PACKAGES",
        "=" * 72,
        *entries,
    ]
    return "\n".join(lines) + "\n"
