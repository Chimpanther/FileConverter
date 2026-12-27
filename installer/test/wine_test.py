#!/usr/bin/env python3
"""Install, upgrade, downgrade, roll back and uninstall the MSI under Wine.

    xvfb-run -a python3 installer/test/wine_test.py \
        --package <release.py output directory> --work <new directory>

Wine is not Windows. What a pass here does and does not show is listed in
docs/rewrite/RELEASE.md. Everything is written below --work; each scenario
gets its own copy of a fresh Wine prefix.

Needs wine64, wixl, msiinfo, msibuild and x86_64-w64-mingw32-gcc.
"""

import argparse
import hashlib
import math
import os
import pathlib
import shutil
import struct
import subprocess
import sys
import time
import wave

HERE = pathlib.Path(__file__).resolve().parent
WINE_DIRECTORY = pathlib.Path("/usr/lib/wine")

CLSID = "{AF9B72B5-F4E4-44B0-A3D9-B55B748EFE90}"
CLASSES = r"HKLM\SOFTWARE\Classes"
CLSID_KEY = rf"{CLASSES}\CLSID\{CLSID}"
HANDLER_KEY = rf"{CLASSES}\*\shellex\ContextMenuHandlers\FileConverterExtension"
PROGID_KEY = rf"{CLASSES}\FileConverterExtension.FileConverterExtension"
SETTINGS_KEY = r"HKCU\Software\FileConverter"
NT_VERSION_KEY = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion"
UNINSTALL_KEY = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"

INSTALL_DIR = "Program Files/File Converter"
# The common Start menu, and the per-user one: Wine picks the folders before it
# has read ALLUSERS from the package.
START_MENUS = (
    "ProgramData/Microsoft/Windows/Start Menu/Programs/File Converter",
    "users/root/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/File Converter",
)

failures = []


def check(condition, text):
    print(f"  {'ok  ' if condition else 'FAIL'} {text}")
    if not condition:
        failures.append(text)
    return condition


def note(text):
    print(f"  note {text}")


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


class Prefix:
    """A disposable Wine prefix."""

    def __init__(self, directory, home):
        self.directory = directory
        self.environment = {
            "HOME": str(home),
            "PATH": "/usr/bin:/bin",
            "LANG": "C.UTF-8",
            "WINEPREFIX": str(directory),
            # No menu entries in the host's desktop.
            "WINEDLLOVERRIDES": "winemenubuilder.exe=d",
            **{name: os.environ[name] for name in ("DISPLAY", "XAUTHORITY") if name in os.environ},
        }

    @property
    def c(self):
        return self.directory / "drive_c"

    def run(self, *arguments, debug="-all", log=None, timeout=900):
        environment = dict(self.environment, WINEDEBUG=debug)
        with open(log or os.devnull, "ab") as errors:
            return subprocess.run(
                [str(WINE_DIRECTORY / "wine64"), *arguments], env=environment,
                stdout=subprocess.PIPE, stderr=errors, timeout=timeout,
            )

    def settle(self):
        subprocess.run([str(WINE_DIRECTORY / "wineserver64"), "-w"],
                       env=self.environment, timeout=600, check=False)

    def msiexec(self, action, msi, log, *properties):
        """Returns the exit status: the Windows Installer code modulo 256."""
        result = self.run("msiexec", action, windows_path(msi), "/qn", "/l*v",
                          windows_path(log.with_suffix(".msi.log")), *properties,
                          debug="-all,+msi", log=log)
        self.settle()
        return result.returncode

    def query(self, key, value=None):
        """reg query as {name: data}, or None if the key or value is missing."""
        arguments = ["reg", "query", key]
        if value is not None:
            arguments += ["/ve"] if value == "" else ["/v", value]
        result = self.run(*arguments)
        if result.returncode != 0:
            return None
        values = {}
        for line in decode(result.stdout).splitlines():
            if line.startswith("    "):
                fields = line.strip().split("    ")
                if len(fields) >= 2:
                    values[fields[0]] = fields[2] if len(fields) > 2 else ""
        return values

    def set_value(self, key, name, data):
        target = ["/ve"] if name == "" else ["/v", name]
        if self.run("reg", "add", key, *target, "/t", "REG_SZ", "/d", data, "/f").returncode:
            raise RuntimeError(f"reg add {key} failed")

    def installed_products(self):
        """{ProductCode: DisplayVersion} of File Converter entries."""
        products = {}
        result = self.run("reg", "query", UNINSTALL_KEY, "/s")
        key = None
        entries = {}
        for line in result.stdout.decode("utf-8", "replace").splitlines():
            if line.startswith("HKEY"):
                key = line.rsplit("\\", 1)[-1]
            elif line.startswith("    ") and key:
                fields = line.strip().split("    ")
                if len(fields) > 2:
                    entries.setdefault(key, {})[fields[0]] = fields[2]
        for code, values in entries.items():
            if values.get("DisplayName") == "File Converter":
                products[code] = values.get("DisplayVersion")
        return products


def decode(output):
    """reg.exe writes the OEM code page, 437 in a fresh prefix."""
    return output.decode("cp437")


def windows_path(path):
    return "Z:" + str(path.resolve()).replace("/", "\\")


def handler_of(prefix):
    return (prefix.query(HANDLER_KEY, "") or {}).get("(Default)", "").lower()


# ---------------------------------------------------------------- assertions

def payload(package):
    lines = (package / "payload-SHA256SUMS.txt").read_text(encoding="utf-8").splitlines()
    return dict(reversed(line.split("  ", 1)) for line in lines)


def check_installed_files(prefix, package, directory=INSTALL_DIR):
    root = prefix.c / directory
    expected = payload(package)
    present = {p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()} \
        if root.is_dir() else set()
    missing = sorted(set(expected) - present)
    extra = sorted(present - set(expected))
    changed = sorted(n for n in set(expected) & present if sha256(root / n) != expected[n])
    check(not missing, f"all {len(expected)} payload files installed; missing: {missing[:8]}")
    check(not extra, f"no other file in the install directory; extra: {extra[:8]}")
    check(not changed, f"installed contents match the staged files; differ: {changed[:8]}")


def check_registration(prefix, version="3.0.0"):
    path = r"C:\Program Files\File Converter\FileConverter.exe"
    check((prefix.query(SETTINGS_KEY, "Path") or {}).get("Path") == path, "HKCU Path value")
    server = prefix.query(CLSID_KEY + r"\InprocServer32") or {}
    dll = r"C:\Program Files\File Converter\FileConverterExtension.dll"
    check(server.get("(Default)") == dll and server.get("ThreadingModel") == "Apartment",
          f"native COM server registered: {server}")
    check(not any(n in server for n in ("Assembly", "Class", "CodeBase", "RuntimeVersion")),
          "no .NET registration values left")
    check(handler_of(prefix) == CLSID.lower(), "context menu handler registered")
    check(list(prefix.installed_products().values()) == [version],
          f"one Add/Remove Programs entry, version {version}: {prefix.installed_products()}")


def check_unregistered(prefix):
    check(prefix.query(CLSID_KEY) is None, "no CLSID key")
    check(prefix.query(HANDLER_KEY) is None, "no context menu handler key")
    check(prefix.query(PROGID_KEY) is None, "no ProgId key")


def check_nothing_installed(prefix):
    root = prefix.c / INSTALL_DIR
    left = [p.relative_to(root).as_posix() for p in root.rglob("*")] if root.exists() else []
    check(not root.exists(), f"install directory removed; left: {left[:8]}")
    check(not any((prefix.c / menu).exists() for menu in START_MENUS), "Start menu folder removed")
    check(prefix.query(SETTINGS_KEY) is None, "HKCU\\Software\\FileConverter removed")
    check(prefix.installed_products() == {}, "no Add/Remove Programs entry")


def user_settings(prefix):
    found = list(prefix.c.glob("users/*/AppData/Local/FileConverter/Settings.user.xml"))
    return found[0] if found else None


# ---------------------------------------------------------------- fixtures

def run_tool(arguments, cwd=None):
    result = subprocess.run(arguments, cwd=cwd, capture_output=True, text=True)
    if result.returncode != 0 or "CRITICAL" in result.stderr:
        raise RuntimeError(f"{arguments[0]} failed:\n{result.stdout}{result.stderr}")


def build_fixtures(package, work):
    """The stand-ins for the old and a newer release, and the COM probe."""
    fixtures = work / "fixtures"
    old = fixtures / "old"
    old.mkdir(parents=True)
    (fixtures / "stage").symlink_to(package / "stage")
    for name, version in (("FileConverter.exe", "2,2,0,0"), ("FileConverterExtension.dll", "1,2,1,0")):
        resource = fixtures / f"{name}.res.o"
        run_tool(["x86_64-w64-mingw32-windres", f"-DVERSION={version}",
                  str(HERE / "legacy_stub.rc"), str(resource)])
        run_tool(["x86_64-w64-mingw32-gcc", "-O1", "-s", str(HERE / "legacy_stub.c"),
                  str(resource), "-o", str(old / name)])
    for name in ("SharpShell.dll", "FileConverter.exe.config", "FileConverter.resources.dll"):
        (old / name).write_text(f"stand-in for {name} of 2.2.0\n", encoding="utf-8")
    for name in ("fake-2.2.0", "fake-newer"):
        run_tool(["wixl", "--arch", "x64", "-o", str(fixtures / f"{name}.msi"),
                  str(HERE / f"{name}.wxs")], cwd=fixtures)
    run_tool(["x86_64-w64-mingw32-gcc", "-O1", "-s", str(HERE / "com_probe.c"),
              "-o", str(fixtures / "com_probe.exe"), "-lole32", "-luuid"])
    return fixtures


def variant(msi, work, name, *statements):
    """A copy of the MSI changed with SQL, to provoke what it cannot do itself."""
    copy = work / "fixtures" / f"{name}.msi"
    shutil.copyfile(msi, copy)
    for statement in statements:
        run_tool(["msibuild", str(copy), "-q", statement])
    return copy


def failing_action(sequence, condition):
    """SQL for a deferred action that runs cmd /c exit 1."""
    return (
        r"INSERT INTO `Property` (`Property`, `Value`) VALUES ('FailExe', 'C:\windows\system32\cmd.exe')",
        "INSERT INTO `CustomAction` (`Action`, `Type`, `Source`, `Target`) "
        "VALUES ('FailNow', 3122, 'FailExe', '/c exit 1')",
        "INSERT INTO `InstallExecuteSequence` (`Action`, `Condition`, `Sequence`) "
        f"VALUES ('FailNow', '{condition}', {sequence})",
    )


def ran_in_rollback(log, action):
    """Whether Wine's msi trace shows the custom action run by the rollback."""
    text = log.read_text(encoding="utf-8", errors="replace")
    _, marker, rollback = text.partition("running rollback script")
    return bool(marker) and f'Handling custom action L"{action}"' in rollback


# ---------------------------------------------------------------- scenarios

def fresh_install(prefix, msi, package, work, fixtures):
    log = work / "logs" / "install.log"
    code = prefix.msiexec("/i", msi, log)
    check(code == 0, f"msiexec /i /qn exit status {code}")
    check_installed_files(prefix, package)
    check_registration(prefix)
    menu = next((prefix.c / m for m in START_MENUS if (prefix.c / m).is_dir()), None)
    shortcuts = sorted(p.name for p in menu.glob("*")) if menu else []
    check(shortcuts == ["File Converter Settings.lnk", "File Converter.lnk"],
          f"Start menu shortcuts: {shortcuts}")
    if menu:
        note(f"Start menu folder used: {menu.relative_to(prefix.c)}")
    check(user_settings(prefix) is not None, "--post-install-init wrote Settings.user.xml")

    probe = prefix.run(str(fixtures / "com_probe.exe"))
    check(probe.returncode == 0,
          f"CoCreateInstance of the registered CLSID: {probe.stdout.decode().strip()}")

    executable = r"C:\Program Files\File Converter\FileConverter.exe"
    version = prefix.run(executable, "--version", timeout=120)
    # The application echoes its diagnostics to the console as the original did.
    check(version.returncode == 0 and b"3.0" in version.stdout.splitlines(),
          f"installed exe --version prints 3.0 (exit {version.returncode})")

    settings = user_settings(prefix)
    if settings is None:
        return
    text = settings.read_text(encoding="utf-8")
    old = "<ExitApplicationWhenConversionsFinished>false<"
    if old in text:
        text = text.replace(old, "<ExitApplicationWhenConversionsFinished>true<")
    else:
        text = text.replace("<ConversionPreset ", "<ExitApplicationWhenConversionsFinished>true"
                            "</ExitApplicationWhenConversionsFinished>\r\n    <ConversionPreset ", 1)
    # No update check: the test has no network.
    text = text.replace("<CheckUpgradeAtStartup>true<", "<CheckUpgradeAtStartup>false<")
    settings.write_text(text, encoding="utf-8", newline="")
    (prefix.c / "work").mkdir()
    with wave.open(str(prefix.c / "work" / "tone.wav"), "wb") as sound:
        sound.setnchannels(1)
        sound.setsampwidth(2)
        sound.setframerate(22050)
        sound.writeframes(b"".join(
            struct.pack("<h", int(8000 * math.sin(i / 8))) for i in range(22050)))
    result = prefix.run(executable, "--conversion-preset", "To Flac", r"C:\work\tone.wav",
                        timeout=300)
    output = prefix.c / "work" / "tone.flac"
    check(result.returncode == 0 and output.is_file() and output.read_bytes()[:4] == b"fLaC",
          f"installed application converts WAV to FLAC (exit {result.returncode})")


def uninstall(prefix, msi, work):
    """Continues from fresh_install."""
    log = work / "logs" / "uninstall.log"
    settings = user_settings(prefix)
    before = settings.read_bytes() if settings else None
    code = prefix.msiexec("/x", msi, log)
    check(code == 0, f"msiexec /x /qn exit status {code}")
    check_nothing_installed(prefix)
    check_unregistered(prefix)
    check(settings is not None and settings.is_file() and settings.read_bytes() == before,
          "user settings are kept")


def seed_legacy_registration(prefix):
    """What regasm /codebase wrote for the 2.2.0 extension."""
    server = CLSID_KEY + r"\InprocServer32"
    codebase = "file:///C:/Program Files/File Converter/FileConverterExtension.dll"
    name = "FileConverterExtension.FileConverterExtension"
    prefix.set_value(CLSID_KEY, "", name)
    prefix.set_value(server, "", "mscoree.dll")
    prefix.set_value(server, "ThreadingModel", "Both")
    for key in (server, server + r"\1.2.1.0"):
        for value, data in (("Class", name), ("Assembly", "FileConverterExtension, Version=1.2.1.0"),
                            ("RuntimeVersion", "v4.0.30319"), ("CodeBase", codebase)):
            prefix.set_value(key, value, data)
    prefix.set_value(CLSID_KEY + r"\ProgId", "", name)
    prefix.set_value(PROGID_KEY + r"\CLSID", "", CLSID)
    prefix.set_value(HANDLER_KEY, "", CLSID)


def stub_log(prefix):
    log = prefix.c / "users" / "Public" / "legacy-stub.log"
    return log.read_text(encoding="utf-8", errors="replace") if log.is_file() else ""


def install_old(prefix, work, fixtures, name):
    code = prefix.msiexec("/i", fixtures / "fake-2.2.0.msi", work / "logs" / f"{name}-old.log")
    check(code == 0, f"stand-in 2.2.0 installed (exit {code})")
    check((prefix.c / INSTALL_DIR / "SharpShell.dll").is_file(), "2.2.0 files present")
    seed_legacy_registration(prefix)
    prefix.set_value(SETTINGS_KEY, "DisplayPresetIcons", "True")
    (prefix.c / "users" / "Public" / "legacy-stub.log").unlink(missing_ok=True)


def upgrade(prefix, msi, package, work, fixtures):
    install_old(prefix, work, fixtures, "upgrade")
    log = work / "logs" / "upgrade.log"
    code = prefix.msiexec("/i", msi, log)
    check(code == 0, f"upgrade to 3.0.0 exit status {code}")
    check_installed_files(prefix, package)
    check_registration(prefix)
    check(prefix.query(SETTINGS_KEY, "DisplayPresetIcons") is None,
          "the old key was removed with the old product (DisplayPresetIcons is gone, "
          "as in an upgrade of the original)")
    if "--unregister-shell-extension" in stub_log(prefix):
        note("Wine removes the old product without setting UPGRADINGPRODUCTCODE, so 2.2.0 "
             "unregistered itself; Windows Installer sets it and skips that action")


def downgrade(prefix, msi, package, work, fixtures):
    code = prefix.msiexec("/i", fixtures / "fake-newer.msi", work / "logs" / "newer.log")
    check(code == 0, f"stand-in 3.1.0 installed (exit {code})")
    code = prefix.msiexec("/i", msi, work / "logs" / "downgrade.log")
    check(code == 1603 % 256, f"3.0.0 over 3.1.0 is refused (exit {code}, 1603 expected)")
    check(list(prefix.installed_products().values()) == ["3.1.0"], "3.1.0 is still installed")
    check(not (prefix.c / INSTALL_DIR / "FileConverter.exe").exists(), "nothing of 3.0.0 copied")


def old_over_new(prefix, msi, package, work, fixtures):
    code = prefix.msiexec("/i", msi, work / "logs" / "new.log")
    check(code == 0, f"3.0.0 installed (exit {code})")
    code = prefix.msiexec("/i", fixtures / "fake-2.2.0.msi", work / "logs" / "old-over-new.log")
    check(code != 0, f"the 2.2.0 stand-in is refused over 3.0.0 (exit {code})")
    check(list(prefix.installed_products().values()) == ["3.0.0"], "3.0.0 is still installed")


def old_windows(prefix, msi, package, work, fixtures):
    """The launch condition, with the build number of Windows 8.1."""
    install_old(prefix, work, fixtures, "old-windows")
    before = prefix.installed_products()
    prefix.set_value(NT_VERSION_KEY, "CurrentBuildNumber", "9600")
    code = prefix.msiexec("/i", msi, work / "logs" / "old-windows.log")
    check(code == 1603 % 256, f"3.0.0 is refused before Windows 10 (exit {code}, 1603 expected)")
    check(prefix.installed_products() == before, "2.2.0 stays installed")
    check((prefix.c / INSTALL_DIR / "SharpShell.dll").is_file(), "with its files")


def custom_directory(prefix, msi, package, work, fixtures):
    log = work / "logs" / "custom.log"
    code = prefix.msiexec("/i", msi, log, r"INSTALLFOLDER=C:\Apps\FC é")
    check(code == 0, f"install to another directory (exit {code})")
    check_installed_files(prefix, package, "Apps/FC é")
    path = (prefix.query(SETTINGS_KEY, "Path") or {}).get("Path")
    check(path is not None and path.endswith("FileConverter.exe") and "Apps" in path,
          f"Path value follows: {path!r}")
    check(path == r"C:\Apps\FC é\FileConverter.exe", "with the non-ASCII directory intact")
    # Wine does not look up where the components were installed and would
    # remove from the default directory, so the removal is told.
    code = prefix.msiexec("/x", msi, work / "logs" / "custom-remove.log",
                          r"INSTALLFOLDER=C:\Apps\FC é")
    check(code == 0 and not (prefix.c / "Apps" / "FC é").exists(), "and is removed on uninstall")


def removal_by_upgrade(prefix, msi, package, work, fixtures):
    """The removal a later major upgrade performs, which Wine cannot produce."""
    code = prefix.msiexec("/i", msi, work / "logs" / "upgraded.log")
    check(code == 0, f"installed (exit {code})")
    code = prefix.msiexec("/x", msi, work / "logs" / "upgraded-removal.log",
                          "UPGRADINGPRODUCTCODE={00000000-0000-0000-0000-000000000001}")
    check(code == 0, f"removed as part of an upgrade (exit {code})")
    check(handler_of(prefix) == CLSID.lower(), "the registration is left for the new version")


def rollback_install(prefix, msi, package, work, fixtures):
    broken = variant(msi, work, "fail-install", *failing_action(5003, "NOT Installed"))
    log = work / "logs" / "rollback-install.log"
    code = prefix.msiexec("/i", broken, log)
    check(code != 0, f"the provoked failure fails the installation (exit {code})")
    check(ran_in_rollback(log, "RollbackInstallShell"), "RollbackInstallShell runs on rollback")
    # Wine replays the rollback script forwards, so the files, the program
    # among them, are gone before this action starts.
    note("whether it unregisters cannot be shown here: Wine has deleted the program first; "
         f"registration left: {prefix.query(CLSID_KEY) is not None}")


def rollback_uninstall(prefix, msi, package, work, fixtures):
    broken = variant(msi, work, "fail-uninstall", *failing_action(2601, 'REMOVE~="ALL"'))
    code = prefix.msiexec("/i", broken, work / "logs" / "rollback-un-install.log")
    check(code == 0, f"installed (exit {code})")
    log = work / "logs" / "rollback-uninstall.log"
    code = prefix.msiexec("/x", broken, log)
    check(code != 0, f"the provoked failure fails the uninstall (exit {code})")
    check(ran_in_rollback(log, "RollbackUninstallShell"), "RollbackUninstallShell runs on rollback")
    check(handler_of(prefix) == CLSID.lower(), "the extension is registered again")


def rollback_upgrade(prefix, msi, package, work, fixtures):
    install_old(prefix, work, fixtures, "rollback-upgrade")
    broken = variant(msi, work, "fail-upgrade", *failing_action(5003, "NOT Installed"))
    log = work / "logs" / "rollback-upgrade.log"
    code = prefix.msiexec("/i", broken, log)
    check(code != 0, f"the provoked failure fails the upgrade (exit {code})")
    check(ran_in_rollback(log, "RollbackUpgradeShell"), "RollbackUpgradeShell runs on rollback")
    check(not ran_in_rollback(log, "RollbackInstallShell"),
          "the unregistering rollback is not scheduled for an upgrade")
    note("Wine does not restore the removed 2.2.0 files, so the action has nothing to run; "
         "that the restored application registers itself needs real Windows")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--package", type=pathlib.Path, required=True)
    parser.add_argument("--work", type=pathlib.Path, required=True)
    parser.add_argument("--only", action="append", help="scenario name; repeatable")
    arguments = parser.parse_args()
    package, work = arguments.package.resolve(), arguments.work.resolve()
    if work.exists():
        sys.exit(f"{work} exists; --work must be a new directory")
    if "DISPLAY" not in os.environ:
        sys.exit("run under xvfb-run")
    (work / "logs").mkdir(parents=True)
    (work / "home").mkdir()
    msi = next(package.glob("FileConverter-*-x64-setup.msi"))

    fixtures = build_fixtures(package, work)
    base = Prefix(work / "base", work / "home")
    base.run("wineboot", "--init", log=work / "logs" / "wineboot.log")
    base.settle()

    def prefix_for(name):
        directory = work / f"prefix-{name}"
        shutil.copytree(base.directory, directory, symlinks=True)
        return Prefix(directory, work / "home")

    scenarios = {
        "fresh": fresh_install,
        "upgrade": upgrade,
        "downgrade": downgrade,
        "old-over-new": old_over_new,
        "old-windows": old_windows,
        "directory": custom_directory,
        "removal-by-upgrade": removal_by_upgrade,
        "rollback-install": rollback_install,
        "rollback-uninstall": rollback_uninstall,
        "rollback-upgrade": rollback_upgrade,
    }
    for name, scenario in scenarios.items():
        if arguments.only and name not in arguments.only:
            continue
        print(f"\n== {name}")
        started = time.monotonic()
        prefix = prefix_for(name)
        try:
            scenario(prefix, msi, package, work, fixtures)
            if name == "fresh":
                print("\n== uninstall")
                uninstall(prefix, msi, work)
        except (RuntimeError, subprocess.TimeoutExpired, OSError) as error:
            check(False, f"{name}: {error}")
        finally:
            subprocess.run([str(WINE_DIRECTORY / "wineserver64"), "-k"],
                           env=prefix.environment, check=False)
        print(f"  ({time.monotonic() - started:.0f} s)")

    print(f"\n{len(failures)} failed checks" + "".join(f"\n  - {text}" for text in failures))
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
