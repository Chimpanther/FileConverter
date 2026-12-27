# Rust rewrite: building and releasing

Status on 2026-12-27: the installer has been built on Linux and exercised under
Wine 9. Nothing below has been run on real Windows, and the MSVC build has not
been linked. Do not publish a build before the checks under
[Needs real Windows](#needs-real-windows) have passed.

## What a build produces

`FileConverter-3.0.0-x64-setup.msi`, a per-machine x64 package that replaces
2.2.0, plus:

| File in the output directory | Content |
|---|---|
| `SHA256SUMS.txt` | the MSI, `FileConverter.exe`, `FileConverterExtension.dll` |
| `payload-SHA256SUMS.txt` | every file the MSI installs |
| `stage/` | those files, laid out as installed |

The output directory is `<cargo target dir>/package/<triple>` unless `--out`
names another. The MSI is about 119 MiB; the published 2.2.0 MSI is 58 MiB.
The growth is mostly the ImageMagick tool and its libraries in place of one
.NET assembly, and wixl only offers MSZIP compression.

## Build on Linux

Tested on Ubuntu 24.04.

```sh
sudo apt-get install wixl msitools mingw-w64 zstd python3
rustup target add x86_64-pc-windows-gnu
tools/build-release.sh
```

## Build on Windows

The same scripts and the same installer sources are used, with wixl from MSYS2.

1. Rust with the Visual Studio C++ build tools, Python 3.9 or later, and a
   `tar` that reads zstd (the one in Windows 11 should; not checked here).
2. In MSYS2: `pacman -S mingw-w64-ucrt-x86_64-msitools`.
3. In PowerShell, in the repository:

```powershell
tools\build-release.ps1 --wixl C:\msys64\ucrt64\bin\wixl.exe
```

What was checked: the MSYS2 `wixl.exe` 0.106, run under Wine with the arguments
`release.py` uses, builds without warnings, and its tables equal those of the
Linux build apart from package identifiers, time stamps and two empty tables.
`build-release.ps1` was run with PowerShell 7.4 on Linux. Neither script has
been run on Windows.

Building with the WiX toolset (`candle`/`light` or `wix build`) is not
supported and was not tried. The sources are WiX 3 syntax, but they rely on
wixl's behaviour (its dialog set, `RemoveFolder`, the `-` registry row, the
`DefaultVersion` attributes).

## Options

| Option | Meaning |
|---|---|
| `--target` | `x86_64-pc-windows-gnu` or `-msvc`. Default: gnu on Linux, msvc on Windows |
| `--out` | output directory |
| `--wixl` | path of wixl (also `$WIXL`) |
| `--skip-build` | package the binaries already in the target directory |

Both binaries are built with `cargo build --release --locked`. The build sets
its own `RUSTFLAGS`: path remapping, no link time stamps and, for MSVC, a
static C runtime so that neither binary needs the Visual C++ redistributable.
The MinGW build imports only Windows system DLLs.

MSVC is the usual choice for a shipped Windows product, but all testing here
used the MinGW build. Whichever is shipped is the one to test.

## Signing

The published 2.2.0 MSI is signed with a Certum open source certificate that is
not in the repository. An unsigned 3.0.0 shows an unknown publisher in the
elevation prompt and SmartScreen. To sign:

1. `tools\build-release.ps1`
2. sign `target\<triple>\release\FileConverter.exe` and
   `FileConverterExtension.dll` with `signtool sign /fd SHA256 /tr <url> /td SHA256`
3. `tools\build-release.ps1 --skip-build --wixl ...`
4. sign the MSI, then take its SHA-256 again (`SHA256SUMS.txt` is from before)

## Releasing a new version

- The version is `workspace.package.version` in the root `Cargo.toml`.
  `crates/fc-app/resources/FileConverter.rc` and `app.manifest` repeat it.
  The build stops if the two binaries do not carry `<version>.0`, because an
  upgrade keeps any installed file that has a higher version.
- Never publish two different builds with one version. Windows Installer does
  not treat the same version as an upgrade and installs both side by side (as
  with the original package).
- `README.md` and `CHANGELOG.md` are installed. The change log has the 3.0
  entry and the README names what 3.0 uses, but its development setup section
  still describes the Visual Studio solution of 2.x.
- Installed 2.2.0 clients learn about updates from `version.xml`. Changing it is
  a publishing step, see open question O1 in `DECISIONS.md`.

## The installer compared with the original

Same: `UpgradeCode`, per-machine x64, `Program Files\File Converter` with a
choice of folder, the two Start menu shortcuts, `HKCU\Software\FileConverter\Path`,
removal of that key on uninstall, the three custom actions with the same
conditions, the downgrade message, the licence text and dialog art, the
component GUIDs of files both versions install, Restart Manager disabled, and no
remembering of a chosen folder across upgrades.

Different:

| Difference | Reason |
|---|---|
| The launch condition asks for Windows 10 (build 10240) instead of .NET Framework 4.8 | Nothing needs .NET; the binaries do not load on older Windows (decision D10) |
| `licenses\` and `magick\` folders; no .NET assemblies or `Languages\` | New payload; strings are built into the program |
| `REINSTALLMODE=amus` | Files are compared before the old product is removed, so one with an unchanged version or content could be skipped and then deleted. Follows from the documented versioning rules; Wine does not show the loss |
| Rollback custom actions | The original had none, see below |
| Licence, folder and browse dialogs are authored in `installer/ui.wxs`, without Print button or path check | wixl has no `WixUI_InstallDir`, and both need WiX's custom action DLL |
| Shortcut icons come from the `.ico` file, not from a copy of the executable | Same picture, much smaller |
| `ARPINSTALLLOCATION` is not set | The original set it to an undefined property, so it was empty |
| The Start menu folder has its own component | wixl applies `RemoveFolder` to the component's directory |
| `RemoveExistingProducts` at 1510 instead of 1501, `InstallShell` at 5002 | Room for the rollback actions |

### Custom actions

| Sequence | Action | Runs `FileConverter.exe` with | Condition |
|---|---|---|---|
| 1002, 1505 | `RollbackUpgradeShell` (rollback) | `--register-shell-extension` | `NOT Installed AND WIX_UPGRADE_DETECTED` |
| 2598 | `RollbackUninstallShell` (rollback) | `--register-shell-extension` | as `UninstallShell` |
| 2599 | `UninstallShell` | `--unregister-shell-extension` | `(NOT UPGRADINGPRODUCTCODE) AND (REMOVE~="ALL")` |
| 5001 | `RollbackInstallShell` (rollback) | `--unregister-shell-extension` | `NOT Installed AND NOT WIX_UPGRADE_DETECTED` |
| 5002 | `InstallShell` | `--register-shell-extension` | `NOT Installed` |
| 6601 | `PostInstallInit` (installing user) | `--post-install-init` | `NOT Installed` |

wixl supports rollback actions. Two limits remain:

- `PostInstallInit` runs after `InstallFinalize`, as in the original. If it
  fails, the files stay installed.
- After a failed upgrade, `RollbackUpgradeShell` asks the restored previous
  version to register itself again. It looks in the folder chosen for the new
  installation, so it does nothing if 2.2.0 was in another folder.

## Licences

The package installs these notices in `licenses\`:

| Component | Notice |
|---|---|
| File Converter (GPL-3.0-or-later) | `LICENSE.md` in the install folder |
| FFmpeg (GPL-3.0) | `ffmpeg-NOTICE.txt`, `ffmpeg-LICENSE.txt` |
| Ghostscript (AGPL-3.0-or-later) | `ghostscript-NOTICE.txt`, `-LICENSE.txt`, `-AGPL-3.0.txt` |
| ImageMagick and its libraries | `imagemagick-NOTICE.txt` (generated from the lock file), `magick\share\licenses\` |
| Rust crates, Slint under GPL-3.0 | `rust-crates.txt` (generated from `Cargo.lock`) |
| Rust standard library, MinGW-w64 runtime | `rust-standard-library.html`, `mingw-w64-runtime.txt` (when the build host has them) |

A few MSYS2 packages ship no licence file (among them x264 and x265); the
texts in `licenses\standard\` cover them.

Publishing the MSI also means offering the corresponding source of the GPL, LGPL
and AGPL parts. MSYS2 drops old package sources over time, so archive the source
packages of the versions in `tools/imagemagick.lock.json`, the FFmpeg build's
sources and Ghostscript 10.02.1 with each release. The notices link to upstream
locations; they are not an archive. This is an engineering summary, not legal
advice.

`gsdll64.dll` needs the Visual C++ runtime, which neither the original nor this
package installs.

## Reproducibility

Measured, on one machine with one toolchain:

- Two release builds in separate target directories gave identical
  `FileConverter.exe` and `FileConverterExtension.dll`.
- Packaging one payload twice gave a byte-identical cabinet, so the same file
  contents, names and times inside the MSI.

Not reproducible:

- The MSI itself. wixl gives every build a new product code and package code and
  stamps the current time. The product code must change between releases; fixing
  it would make a second build of one version fail to install over the first.
  Compare `payload-SHA256SUMS.txt` instead.

Not guaranteed:

- Binaries across toolchains. `rust-toolchain.toml` follows `stable` and the
  MinGW or MSVC linker comes from the host. Record `rustc -V` and the linker
  version with a release.
- Binaries from another checkout path or operating system. Paths are remapped,
  but only the same path was compared.
- Text files. A Windows checkout with line ending conversion changes
  `README.md`, `Settings.default.xml` and the others.
- The third-party binaries are pinned (by the repository and by SHA-256 in the
  lock file), but MSYS2 may remove a pinned package. Keep
  `target/backend-cache/` with the release.

Time stamps inside the payload use `SOURCE_DATE_EPOCH`, by default the time of
the last commit.

## Testing under Wine

After a change to the backend versions, check that every library in the payload
can be loaded:

```sh
python3 tests/packaging/test_backends.py target/package/x86_64-pc-windows-gnu/stage
```

Some suites are ignored by default. The engine tests run the real backends;
`FC_BACKENDS` is the folder `tools/fetch-backends.py` assembled, as a Windows
path, and is read when the tests are built. The Explorer and registry tests
change the registry, so use a disposable `WINEPREFIX`:

```sh
FC_BACKENDS='Z:\path\to\backends' cargo test --target x86_64-pc-windows-gnu -p fc-engine --test windows -- --ignored
FC_BACKENDS='Z:\path\to\backends' cargo test --target x86_64-pc-windows-gnu -p fc-engine --test scenarios -- --ignored
xvfb-run -a cargo test --target x86_64-pc-windows-gnu -p fc-shell --test explorer -- --ignored
cargo test --target x86_64-pc-windows-gnu -p fc-windows --lib machine_registration -- --ignored
```

Three tests in two suites create windows. The runner must pass `DISPLAY` and
`XAUTHORITY` on to Wine:

```sh
xvfb-run -a cargo test --target x86_64-pc-windows-gnu -p fc-windows --lib session_end -- --ignored
xvfb-run -a cargo test --target x86_64-pc-windows-gnu -p fc-app --test session_end -- --ignored
```

The installer:

```sh
xvfb-run -a python3 installer/test/wine_test.py \
    --package target/package/x86_64-pc-windows-gnu --work /tmp/fc-wine-test
```

`--work` must not exist. The test builds a stand-in 2.2.0 package (same upgrade
code, component GUIDs, file versions and registry value; a stub as the
application) and a stand-in 3.1.0, and uses `msibuild` to add a failing action
for the rollback cases.

Wine can show:

- silent install: every payload file byte for byte, `Path`, native COM
  registration, shortcuts, the CLSID resolving through `CoCreateInstance`, the
  installed program converting a file
- upgrade over the stand-in: old files and .NET registry values gone
- downgrade refusal in both directions
- refusal when the build number is below 10240, with 2.2.0 left installed
- uninstall leaving no files or keys, with user settings kept
- a chosen folder with a non-ASCII name
- that each rollback action is run by a failing installation, and for uninstall
  that it registers the extension again
- the wizard pages, navigated by hand (not part of the script)

Wine cannot show, because it behaves differently from Windows Installer:

| Wine | Effect on the test |
|---|---|
| Removes the old product without `UPGRADINGPRODUCTCODE` | 2.2.0's unregister action runs during the upgrade. The test checks our own condition by passing the property to a removal |
| Replays the rollback script forwards and restores no files | The effect of the install and upgrade rollback actions cannot be seen |
| Reads `ALLUSERS` too late for folder selection | Shortcuts land in the user's Start menu |
| Does not look up installed component folders on removal | The test passes `INSTALLFOLDER` when removing from a chosen folder |
| Matches only the upper-case `ALL` in the wizard's Remove event, and removed nothing even with that spelling | Remove from the maintenance wizard finishes without removing; `msiexec /x` works. Repair was not tried |

## Dependency audit

Run on 2026-12-27 against `Cargo.lock` (603 crates):

| Command | Result |
|---|---|
| `cargo deny check` (0.22.3, Windows targets, `deny.toml`) | advisories, bans, licences and sources ok; one licence allowance (MPL-2.0) is unused |
| `cargo audit` (0.23.0, every target) | 1 vulnerability, RUSTSEC-2026-0724 in `zbus` 5.19.0 (published 2026-12-26), and 7 unmaintained warnings |

`zbus` comes in through Slint's accessibility support on Linux and is not
compiled for either Windows target. Run both again before a release.

## Needs real Windows

Run on a clean Windows 10 and 11 virtual machine:

1. Install with the wizard as an administrator: elevation prompt, common Start
   menu, both shortcuts, Add/Remove Programs entry and icon, Explorer menu.
2. Upgrade from the published 2.2.0 with Explorer holding the old extension.
   With Restart Manager disabled the DLL may be replaced only after a restart;
   check the menu before and after it.
3. Force a failure during install, upgrade and uninstall, and check files,
   registry and menu afterwards.
4. Uninstall from a chosen folder, from Add/Remove Programs.
5. Repair and Remove from the maintenance wizard.
6. Silent install with `msiexec /qn` from a deployment context. The application
   reports registration errors in a message box; in a system-context custom
   action nobody can close it, and the installation would hang.
7. Validate the package (ICE checks in Orca or `msival2`); msitools has none.
8. A standard user's install with another administrator's credentials. As in the
   original, `Path` is written for one user only.
9. Log off and shut down with the application open, also during a conversion
   and after choosing to install an update: `Registry.xml` is saved and no
   installer starts.
10. The update check on a network that needs a PAC script or proxy detection.
11. Convert two large images with the same name and different extensions (for
    example `a.jpg` and `a.bmp`) to PNG at the same time, with at least two jobs
    at once. Where their writing overlaps, one job fails and the other reports
    success. The port's handling of this rests on Windows share modes, which
    have only been run under Wine (`DECISIONS.md`, D13 and K2).

## Note on the directory name

The new `installer/` and the original `Installer/` differ only in case. On
Windows they become one folder. No file names collide, and the build refers to
both correctly there, but the folders cannot be told apart until the original
is removed.
