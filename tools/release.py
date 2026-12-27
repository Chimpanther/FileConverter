#!/usr/bin/env python3
"""Build File Converter and its installer.

    tools/release.py [--target TRIPLE] [--out DIR] [--wixl PATH] [--skip-build]

Run it through tools/build-release.sh or tools/build-release.ps1. Steps:

1. cargo build --release --locked of FileConverter.exe and
   FileConverterExtension.dll,
2. assemble the files to install in <out>/stage,
3. build the MSI from installer/*.wxs with msitools' wixl,
4. print the SHA-256 of the artefacts.

<out> defaults to <cargo target directory>/package/<triple>. See
docs/rewrite/RELEASE.md.
"""

import argparse
import hashlib
import json
import os
import pathlib
import shutil
import struct
import subprocess
import sys
from xml.sax.saxutils import quoteattr

# No __pycache__ in the checkout.
sys.dont_write_bytecode = True

import installer_notices  # noqa: E402

REPOSITORY = pathlib.Path(__file__).resolve().parents[1]
INSTALLER = REPOSITORY / "installer"

# Bitmaps and icons the original installer used in place of the WiX defaults,
# under the names wixl's dialogs load them by.
DIALOG_ART = {
    "bannrbmp.bmp": "Banner.bmp",
    "dlgbmp.bmp": "UI.bmp",
    "exclamic.ico": "ErrorIcon.ico",
    "info.ico": "WarningIcon.ico",
}


def fail(message):
    raise SystemExit(f"release.py: {message}")


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def cargo_metadata():
    output = subprocess.run(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
        cwd=REPOSITORY, check=True, capture_output=True, encoding="utf-8",
    ).stdout
    return json.loads(output)


def source_date_epoch():
    """The time of the last commit, unless the caller chose one."""
    chosen = os.environ.get("SOURCE_DATE_EPOCH")
    if chosen:
        return int(chosen)
    result = subprocess.run(
        ["git", "log", "-1", "--format=%ct"],
        cwd=REPOSITORY, capture_output=True, encoding="utf-8",
    )
    if result.returncode != 0:
        fail("not a git checkout: set SOURCE_DATE_EPOCH")
    return int(result.stdout)


def build(target, target_directory, epoch):
    cargo_home = pathlib.Path(os.environ.get("CARGO_HOME") or pathlib.Path.home() / ".cargo")
    # Later prefixes win, and the target directory may be inside the checkout.
    flags = [
        f"--remap-path-prefix={REPOSITORY}=/fileconverter",
        f"--remap-path-prefix={cargo_home}=/cargo",
        f"--remap-path-prefix={target_directory}=/target",
    ]
    if target.endswith("-msvc"):
        # No dependency on the Visual C++ runtime, and no link time stamps.
        flags += ["-Ctarget-feature=+crt-static", "-Clink-arg=/Brepro"]
    elif target.endswith("-gnu"):
        flags.append("-Clink-arg=-Wl,--no-insert-timestamp")
    for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"):
        if os.environ.get(name):
            print(f"release.py: {name} is replaced for this build", file=sys.stderr)

    environment = dict(os.environ)
    environment.pop("RUSTFLAGS", None)
    environment["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    environment["SOURCE_DATE_EPOCH"] = str(epoch)
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--target", target,
         "--package", "fc-app", "--package", "fc-shell"],
        cwd=REPOSITORY, env=environment, check=True,
    )


def pe_file_version(path):
    """The fixed file version of a PE image, or None if it has no version resource.

    wixl does not read version resources, but Windows Installer compares them
    when it decides whether to replace a file, so the File table needs them.
    """
    data = path.read_bytes()

    def u16(at):
        return struct.unpack_from("<H", data, at)[0]

    def u32(at):
        return struct.unpack_from("<I", data, at)[0]

    if data[:2] != b"MZ" or data[u32(0x3C):u32(0x3C) + 4] != b"PE\0\0":
        return None
    header = u32(0x3C)
    optional = header + 24
    directories = optional + (112 if u16(optional) == 0x20B else 96)
    resources = u32(directories + 2 * 8)
    if resources == 0:
        return None

    sections = []
    table = optional + u16(header + 20)
    for index in range(u16(header + 6)):
        entry = table + 40 * index
        sections.append((u32(entry + 12), max(u32(entry + 8), u32(entry + 16)), u32(entry + 20)))

    def offset(rva):
        for start, size, raw in sections:
            if start <= rva < start + size:
                return raw + rva - start
        fail(f"{path.name}: resource address outside every section")

    root = offset(resources)

    def entries(directory):
        count = u16(directory + 12) + u16(directory + 14)
        for index in range(count):
            yield u32(directory + 16 + 8 * index), u32(directory + 20 + 8 * index)

    # Type 16 is RT_VERSION; below it, the first name and the first language.
    node = next((value for name, value in entries(root) if name == 16), None)
    if node is None:
        return None
    while node & 0x80000000:
        node = next(entries(root + (node & 0x7FFFFFFF)))[1]
    start = offset(u32(root + node))
    blob = data[start:start + u32(root + node + 4)]
    fixed = blob.find(struct.pack("<I", 0xFEEF04BD))
    if fixed < 0:
        return None
    high, low = struct.unpack_from("<II", blob, fixed + 8)
    return f"{high >> 16}.{high & 0xFFFF}.{low >> 16}.{low & 0xFFFF}"


def stage_payload(stage, binaries, target):
    """Assembles exactly what the MSI installs, laid out as installed."""
    subprocess.run(
        [sys.executable, str(REPOSITORY / "tools" / "fetch-backends.py"), str(stage)], check=True
    )
    for name in ("FileConverter.exe", "FileConverterExtension.dll"):
        source = binaries / name
        if not source.is_file():
            fail(f"{source} is missing; run without --skip-build")
        shutil.copyfile(source, stage / name)
    shutil.copyfile(
        REPOSITORY / "Application" / "FileConverter" / "Settings.default.xml",
        stage / "Settings.default.xml",
    )
    for name in ("README.md", "CHANGELOG.md", "LICENSE.md"):
        shutil.copyfile(REPOSITORY / name, stage / name)

    licenses = stage / "licenses"
    shutil.copytree(INSTALLER / "licenses", licenses, dirs_exist_ok=True)
    notices = {
        "rust-crates.txt": installer_notices.rust_notice(target),
        "imagemagick-NOTICE.txt": installer_notices.imagemagick_notice(),
    }
    for name, text in notices.items():
        (licenses / name).write_text(text, encoding="utf-8", newline="\r\n")

    # The standard library's own notices, when the toolchain carries them.
    sysroot = subprocess.run(
        ["rustc", "--print", "sysroot"],
        cwd=REPOSITORY, check=True, capture_output=True, encoding="utf-8",
    ).stdout.strip()
    library = pathlib.Path(sysroot) / "share" / "doc" / "rust" / "COPYRIGHT-library.html"
    if library.is_file():
        shutil.copyfile(library, licenses / "rust-standard-library.html")
    else:
        print("release.py: rust-docs is not installed; "
              "rust-standard-library.html is left out", file=sys.stderr)

    # The GNU targets link the MinGW-w64 runtime into the binaries.
    if target.endswith("-gnu"):
        runtime = pathlib.Path("/usr/share/doc/mingw-w64-x86-64-dev/copyright")
        if runtime.is_file():
            shutil.copyfile(runtime, licenses / "mingw-w64-runtime.txt")
        else:
            print("release.py: the MinGW-w64 runtime licence was not found; "
                  "add it before distributing this build", file=sys.stderr)


def identifier(prefix, path):
    return prefix + hashlib.sha1(path.encode("utf-8")).hexdigest().upper()[:32]


def attribute(value):
    # "$" starts a preprocessor variable.
    return quoteattr(value.replace("$", "$$"))


def harvest(stage, trees):
    """A WiX fragment with one component per file below the given directories.

    Identifiers derive from the relative path, and wixl derives a component's
    GUID ("*") from them, so both are the same in every build.
    """
    components = []

    def directory(path, indent):
        relative = path.relative_to(stage).as_posix()
        lines = [f"{indent}<Directory Id={attribute(identifier('d', relative))} "
                 f"Name={attribute(path.name)}>"]
        for child in sorted(path.iterdir(), key=lambda item: item.name):
            if child.is_dir():
                lines += directory(child, indent + "  ")
                continue
            name = child.relative_to(stage).as_posix()
            component = identifier("c", name)
            components.append(component)
            version = pe_file_version(child) if child.suffix.lower() in (".dll", ".exe") else None
            versioned = f" DefaultVersion={attribute(version)}" if version else ""
            lines += [
                f"{indent}  <Component Id={attribute(component)} Guid=\"*\">",
                f"{indent}    <File Id={attribute(identifier('f', name))} "
                f"Source={attribute('stage/' + name)} KeyPath=\"yes\"{versioned} />",
                f"{indent}  </Component>",
            ]
        lines.append(f"{indent}</Directory>")
        return lines

    body = []
    for tree in trees:
        body += directory(stage / tree, "      ")
    lines = [
        '<?xml version="1.0" encoding="utf-8"?>',
        "<!-- Generated by tools/release.py. -->",
        '<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">',
        "  <Fragment>",
        '    <DirectoryRef Id="INSTALLFOLDER">',
        *body,
        "    </DirectoryRef>",
        '    <ComponentGroup Id="Harvested">',
        *(f"      <ComponentRef Id={attribute(name)} />" for name in components),
        "    </ComponentGroup>",
        "  </Fragment>",
        "</Wix>",
    ]
    return "\n".join(lines) + "\n"


def find_wixl(chosen):
    found = chosen or os.environ.get("WIXL") or shutil.which("wixl")
    if not found:
        fail("wixl (msitools) not found; see docs/rewrite/RELEASE.md")
    wixl = pathlib.Path(found).resolve()
    version = subprocess.run(
        [str(wixl), "--version"], check=True, capture_output=True, encoding="utf-8"
    ).stdout.strip()
    # A relocated build, as on MSYS2, does not find these on its own.
    share = wixl.parent.parent / "share" / f"wixl-{version}"
    if not (share / "ext" / "ui").is_dir():
        fail(f"{share / 'ext' / 'ui'} not found next to {wixl}")
    return wixl, version, share


def build_msi(wixl, share, out, version, msi):
    stage = out / "stage"
    bitmaps = out / "ui" / "bitmaps"
    bitmaps.mkdir(parents=True)
    for name, source in DIALOG_ART.items():
        shutil.copyfile(REPOSITORY / "Resources" / "Installer" / source, bitmaps / name)
    shutil.copyfile(REPOSITORY / "Installer" / "License.rtf", out / "License.rtf")
    shutil.copyfile(REPOSITORY / "Resources" / "Icons" / "ApplicationIcon.ico", out / "arp.ico")
    shutil.copyfile(
        REPOSITORY / "Application" / "FileConverter" / "Resources" / "ApplicationIcon.ico",
        out / "shortcut.ico",
    )
    (out / "files.wxs").write_text(harvest(stage, ["licenses", "magick"]), encoding="utf-8")

    variables = {"ProductVersion": version}
    for variable, name in (
        ("FileConverterVersion", "FileConverter.exe"),
        ("ExtensionVersion", "FileConverterExtension.dll"),
        ("GsdllVersion", "gsdll64.dll"),
        ("GswinVersion", "gswin64c.exe"),
    ):
        file_version = pe_file_version(stage / name)
        if file_version is None:
            fail(f"{name} has no version resource")
        variables[variable] = file_version
    # An upgrade from 2.2.0 keeps any installed file with a higher version.
    for variable in ("FileConverterVersion", "ExtensionVersion"):
        if variables[variable] != f"{version}.0":
            fail(f"{variable} is {variables[variable]}, expected {version}.0")

    command = [
        str(wixl), "--arch", "x64", "--ext", "ui",
        "--extdir", str(share / "ext"), "--wxidir", str(share / "include"),
        "--output", str(msi),
    ]
    for name, value in variables.items():
        command += ["--define", f"{name}={value}"]
    command += [str(INSTALLER / "FileConverter.wxs"), str(INSTALLER / "ui.wxs"), "files.wxs"]
    result = subprocess.run(command, cwd=out, capture_output=True, encoding="utf-8")
    sys.stderr.write(result.stdout + result.stderr)
    # wixl reports an unknown attribute or element as a warning and goes on.
    complained = any(word in result.stderr for word in ("WARNING", "CRITICAL", "ERROR"))
    if result.returncode != 0 or complained:
        msi.unlink(missing_ok=True)
        fail("wixl failed or warned (see above)")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    host = "x86_64-pc-windows-msvc" if os.name == "nt" else "x86_64-pc-windows-gnu"
    parser.add_argument("--target", default=host, help=f"Windows x64 triple (default {host})")
    parser.add_argument("--out", type=pathlib.Path, help="output directory")
    parser.add_argument("--wixl", help="path of wixl (default: from PATH or $WIXL)")
    parser.add_argument(
        "--skip-build", action="store_true",
        help="package the binaries already in the target directory, for example signed ones",
    )
    arguments = parser.parse_args()
    if not arguments.target.startswith("x86_64-") or "windows" not in arguments.target:
        fail("the installer is x64 only: choose an x86_64 Windows target")

    wixl, wixl_version, share = find_wixl(arguments.wixl)
    metadata = cargo_metadata()
    target_directory = pathlib.Path(metadata["target_directory"])
    version = next(p["version"] for p in metadata["packages"] if p["name"] == "fc-app")
    epoch = source_date_epoch()

    if not arguments.skip_build:
        build(arguments.target, target_directory, epoch)

    out = (arguments.out or target_directory / "package" / arguments.target).resolve()
    msi = out / f"FileConverter-{version}-x64-setup.msi"
    # Only what this script writes is removed.
    for name in ("stage", "ui"):
        if (out / name).exists():
            shutil.rmtree(out / name)
    msi.unlink(missing_ok=True)
    stage = out / "stage"
    stage.mkdir(parents=True)

    stage_payload(stage, target_directory / arguments.target / "release", arguments.target)
    # The cabinet records modification times.
    for path in stage.rglob("*"):
        os.utime(path, (epoch, epoch))
    build_msi(wixl, share, out, version, msi)

    payload = sorted(
        (path for path in stage.rglob("*") if path.is_file()),
        key=lambda path: path.relative_to(stage).as_posix(),
    )
    (out / "payload-SHA256SUMS.txt").write_text(
        "".join(f"{sha256(path)}  {path.relative_to(stage).as_posix()}\n" for path in payload),
        encoding="utf-8", newline="\n",
    )
    artefacts = [
        (msi, msi.name),
        (stage / "FileConverter.exe", "stage/FileConverter.exe"),
        (stage / "FileConverterExtension.dll", "stage/FileConverterExtension.dll"),
    ]
    sums = "".join(f"{sha256(path)}  {name}\n" for path, name in artefacts)
    (out / "SHA256SUMS.txt").write_text(sums, encoding="utf-8", newline="\n")

    print(f"\ntarget {arguments.target}, wixl {wixl_version}, {len(payload)} files to install")
    print(f"output in {out}")
    print(sums, end="")


if __name__ == "__main__":
    main()
