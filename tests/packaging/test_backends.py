#!/usr/bin/env python3
"""Every library tools/fetch-backends.py ships can be loaded.

    python3 tests/packaging/test_backends.py <assembled backend directory>

Reads the import table of each .dll and .exe with objdump (binutils or
MinGW-w64) and requires every imported library to be in the directory or to be
part of Windows.
"""

import pathlib
import re
import shutil
import subprocess
import sys

# The Windows libraries the backends import. A new name here needs a check that
# Windows itself provides it.
WINDOWS = {
    "advapi32.dll", "avicap32.dll", "avrt.dll", "bcrypt.dll", "bcryptprimitives.dll", "cfgmgr32.dll",
    "comctl32.dll", "comdlg32.dll", "crypt32.dll", "d2d1.dll", "dbghelp.dll", "dnsapi.dll",
    "dwrite.dll", "gdi32.dll", "gdiplus.dll", "imm32.dll", "iphlpapi.dll", "kernel32.dll",
    "mfplat.dll", "mpr.dll", "msimg32.dll", "msvcrt.dll", "ncrypt.dll", "ntdll.dll", "ole32.dll",
    "oleaut32.dll", "psapi.dll", "rpcrt4.dll", "secur32.dll", "setupapi.dll", "shell32.dll",
    "shlwapi.dll", "urlmon.dll", "user32.dll", "userenv.dll", "usp10.dll", "version.dll", "windowscodecs.dll",
    "winmm.dll", "winspool.drv", "ws2_32.dll", "wsock32.dll",
}


# The Visual C++ runtime, which gsdll64.dll and gswin64c.exe need and neither the
# original nor this installer provides (docs/rewrite/RELEASE.md).
PREREQUISITES = {"msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"}


def imports(objdump, library):
    headers = subprocess.run(
        [objdump, "-p", str(library)], check=True, capture_output=True, encoding="utf-8",
        errors="replace",
    ).stdout
    return re.findall(r"^\s*DLL Name: (\S+)", headers, re.MULTILINE)


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    root = pathlib.Path(sys.argv[1]).resolve()
    objdump = shutil.which("x86_64-w64-mingw32-objdump") or shutil.which("objdump")
    if not objdump:
        raise SystemExit("objdump not found")

    libraries = [p for p in root.rglob("*") if p.suffix.lower() in (".dll", ".exe")]
    if not libraries:
        raise SystemExit(f"no libraries below {root}")
    shipped = {p.name.lower() for p in libraries}
    missing = sorted(
        f"{library.relative_to(root)} imports {name}"
        for library in libraries
        for name in imports(objdump, library)
        if name.lower() not in shipped | WINDOWS | PREREQUISITES
        and not name.lower().startswith(("api-ms-win-", "ext-ms-"))
    )
    if missing:
        raise SystemExit("\n".join(missing))
    print(f"{len(libraries)} libraries, every import is shipped or part of Windows")


if __name__ == "__main__":
    main()
