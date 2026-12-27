"""Sizes of the shipped files, what the installed size consists of, and which of
the ImageMagick files are imported by anything.

    python3 sizes.py --package DIR --work DIR [--original-msi FILE]

Prints Markdown. With the published 2.2.0 MSI (--original-msi, or a file named
FileConverter-2.2*.msi in --work) the original is broken down too. The MSI is
only unpacked, never run. Needs msitools and MinGW's objdump.
"""

import argparse
import collections
import lzma
import pathlib
import shutil
import subprocess
import zlib

MIB = 1024 * 1024
OBJDUMP = "x86_64-w64-mingw32-objdump"


def files_below(root):
    return {path.relative_to(root).as_posix(): path.stat().st_size
            for path in sorted(root.rglob("*")) if path.is_file()}


def mib(size):
    return f"{size / MIB:.2f}"


def group(name):
    lower = name.lower()
    base = lower.rsplit("/", 1)[-1]
    if base == "ffmpeg.exe":
        return "FFmpeg"
    if base in ("gsdll64.dll", "gswin64c.exe"):
        return "Ghostscript"
    if base.startswith("magick.") or lower.startswith("magick/"):
        return "ImageMagick"
    if base in ("fileconverter.exe", "fileconverterextension.dll"):
        return "File Converter program and extension"
    if lower.startswith("languages/"):
        return "Translations (satellite assemblies)"
    if lower.startswith("licenses/"):
        return "Licence texts"
    if base.endswith((".dll", ".config")):
        return ".NET libraries and configuration"
    return "Settings, readme, change log, licence"


def mszip_size(data):
    """What wixl's MSZIP makes of `data`: deflate at the default level in
    32 KiB blocks, each on its own. (This reproduces the size of the cabinet
    wixl wrote to within 0.1 %.)"""
    total = 0
    for offset in range(0, len(data), 32768):
        compressor = zlib.compressobj(6, zlib.DEFLATED, -15)
        block = data[offset:offset + 32768]
        # Block signature and CFDATA header.
        total += len(compressor.compress(block) + compressor.flush()) + 2 + 8
    return total


def compressed(root, names):
    data = b"".join((root / name).read_bytes() for name in names)
    return mszip_size(data), len(lzma.compress(data, preset=6))


def breakdown(title, root, tree):
    groups = collections.defaultdict(list)
    for name in tree:
        groups[group(name)].append(name)
    print(f"\n### {title}\n")
    print("| Part | Files | Installed MiB | MSZIP MiB | LZMA MiB |")
    print("|---|---:|---:|---:|---:|")
    for part, names in sorted(groups.items(), key=lambda item: -sum(tree[n] for n in item[1])):
        mszip, xz = compressed(root, names)
        print(f"| {part} | {len(names)} | {mib(sum(tree[n] for n in names))} | {mib(mszip)} | {mib(xz)} |")
    mszip, xz = compressed(root, sorted(tree))
    print(f"| Total | {len(tree)} | {mib(sum(tree.values()))} | {mib(mszip)} | {mib(xz)} |")


def msi_streams(msi):
    names = subprocess.run(["msiinfo", "streams", str(msi)], check=True, capture_output=True,
                           text=True).stdout.splitlines()
    result = {}
    for name in names:
        result[name] = subprocess.run(["msiinfo", "extract", str(msi), name], check=True,
                                      capture_output=True).stdout
    return result


def cabinet_compression(data):
    # CFHEADER is 36 bytes plus optional reserve fields; CFFOLDER follows.
    offset = 36
    if data[30] & 4:
        offset += 4 + int.from_bytes(data[36:38], "little")
    kind = int.from_bytes(data[offset + 6:offset + 8], "little")
    name = {0: "none", 1: "MSZIP", 2: "Quantum", 3: "LZX"}[kind & 0xF]
    return f"{name}:{kind >> 8}" if kind & 0xF == 3 else name


def describe_msi(title, msi):
    streams = msi_streams(msi)
    cabinet = max(streams.values(), key=len)
    print(f"| {title} | {msi.stat().st_size} | {mib(msi.stat().st_size)} | {len(cabinet)} "
          f"| {cabinet_compression(cabinet)} | {mib(msi.stat().st_size - len(cabinet))} |")


def imports(path):
    output = subprocess.run([OBJDUMP, "-p", str(path)], check=True, capture_output=True,
                            text=True, errors="replace").stdout
    return [line.split(":", 1)[1].strip().lower()
            for line in output.splitlines() if "DLL Name:" in line]


def closure(starts, available, table):
    """The bundled files reached from `starts` through import tables."""
    seen, queue = set(), list(starts)
    while queue:
        path = queue.pop()
        if path in seen:
            continue
        seen.add(path)
        if path not in table:
            table[path] = imports(path)
        queue += [available[name] for name in table[path] if name in available]
    return seen


def total(paths):
    return sum(path.stat().st_size for path in paths)


def magick_closure(stage):
    magick = stage / "magick"
    libraries = {p.name.lower(): p for p in sorted((magick / "bin").glob("*.dll"))}
    modules = sorted(p for p in (magick / "lib").rglob("*.dll"))
    coders = [p for p in modules if p.parent.name == "coders"]
    table = {}
    every_binary = [magick / "bin/magick.exe", *libraries.values(), *modules]
    program = closure([magick / "bin/magick.exe"], libraries, table)
    loaded = closure([magick / "bin/magick.exe", *modules], libraries, table)
    unreached = [p for p in every_binary if p not in loaded]

    print("\n### What magick.exe and its modules import\n")
    print(f"`magick\\` holds {len(files_below(magick))} files, {mib(sum(files_below(magick).values()))} MiB; "
          f"{len(every_binary)} of them are executables, {mib(total(every_binary))} MiB.\n")
    print("| Set (import tables only, `objdump -p`) | Files | MiB |")
    print("|---|---:|---:|")
    print(f"| magick.exe and what it imports, directly or indirectly | {len(program)} | {mib(total(program))} |")
    print(f"| The {len(coders)} coder and {len(modules) - len(coders)} other modules, "
          f"with what only they import | {len(loaded - program)} | {mib(total(loaded - program))} |")
    print(f"| Imported by none of these | {len(unreached)} | {mib(total(unreached))} |")

    print("\nImported by neither magick.exe nor any module:\n")
    print("| File | MiB |")
    print("|---|---:|")
    for path in sorted(unreached, key=lambda p: -p.stat().st_size):
        print(f"| {path.name} | {mib(path.stat().st_size)} |")

    # What each module adds: files that would be unreached without it.
    print("\nLargest sets that only one module needs:\n")
    print("| Module | Files only it needs | MiB | Largest of them |")
    print("|---|---:|---:|---|")
    reach = {module: closure([module], libraries, table) for module in modules}
    use = collections.Counter(path for paths in reach.values() for path in paths)
    exclusive = {module: [p for p in paths if use[p] == 1 and p not in program]
                 for module, paths in reach.items()}
    for module, paths in sorted(exclusive.items(), key=lambda item: -total(item[1]))[:10]:
        largest = ", ".join(p.name for p in sorted(paths, key=lambda p: -p.stat().st_size)[:3])
        print(f"| {module.stem} | {len(paths)} | {mib(total(paths))} | {largest} |")

    print("\nLargest files that magick.exe itself pulls in:\n")
    print("| File | MiB |")
    print("|---|---:|")
    for path in sorted(program, key=lambda p: -p.stat().st_size)[:10]:
        print(f"| {path.name} | {mib(path.stat().st_size)} |")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--package", required=True)
    parser.add_argument("--work", required=True)
    parser.add_argument("--original-msi")
    arguments = parser.parse_args()
    package = pathlib.Path(arguments.package).resolve()
    stage = package / "stage"
    work = pathlib.Path(arguments.work).resolve()
    port_msi = next(package.glob("*.msi"))
    original_msi = (pathlib.Path(arguments.original_msi) if arguments.original_msi
                    else next(iter(sorted(work.glob("**/FileConverter-2.2*.msi"))), None))

    print("## Sizes\n")
    print("| File | Bytes | MiB |")
    print("|---|---:|---:|")
    for path in [stage / "FileConverter.exe", stage / "FileConverterExtension.dll", port_msi]:
        print(f"| {path.name} | {path.stat().st_size} | {mib(path.stat().st_size)} |")

    print("\n| MSI | Bytes | MiB | Cabinet bytes | Cabinet compression | Rest of the MSI, MiB |")
    print("|---|---:|---:|---:|---|---:|")
    if original_msi:
        describe_msi("2.2.0 (published)", original_msi)
    describe_msi("3.0.0 (this build)", port_msi)

    print("\nMSZIP and LZMA columns below: the files of one row compressed together here, "
          "to compare the rows.\nMSZIP is what wixl writes; LZMA stands in for LZX, which "
          "has no compressor here.")
    if original_msi:
        unpacked = work / "original-msi-files"
        shutil.rmtree(unpacked, ignore_errors=True)
        unpacked.mkdir(parents=True)
        subprocess.run(["msiextract", "-C", str(unpacked), str(original_msi)], check=True,
                       capture_output=True)
        root = next(unpacked.rglob("FileConverter.exe")).parent
        breakdown("Installed by 2.2.0", root, files_below(root))
    breakdown("Installed by 3.0.0", stage, files_below(stage))
    magick_closure(stage)


if __name__ == "__main__":
    main()
