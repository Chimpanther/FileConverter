# Rust rewrite: handover

## State

**Not finished.** The Rust replacement is implemented and passes everything that
can be run on Linux, but nothing has run on real Windows.

Branch `rust-it` (renamed from `dev/nifty-feynman-s1mygh`), pushed to `origin`
with the owner's approval of 2026-12-27. No pull request: opening one, merging
or releasing needs separate approval. The C# sources are untouched and stay
until the owner approves their removal.

## Release blockers

1. The Windows checks: `PARITY.md` (column "Not shown") and "Needs real Windows"
   in `RELEASE.md`. Start with install and upgrade from the published 2.2.0, the
   Explorer menu (including Windows 11), Office conversion and CD extraction.
2. Image conversion speed. Under Wine the port takes 1.2 to 2.9 times as long as
   the original for one image, and up to 4.6 times for a batch of small ones.
   It has to be measured on Windows. See `BENCHMARKS.md`.
3. Signing: the binaries and the MSI are unsigned, 2.2.0 was signed (W09).
4. Corresponding source for the shipped GPL, LGPL and AGPL binaries is not
   archived, and there has been no licence review (W07).
5. The owner questions O1 to O4 in `DECISIONS.md`. O1 (which `version.xml` the
   update check reads) and O4 (Windows 7 and 8.1) affect users of a release.

## Known gaps that are not blockers

- `build-release.ps1` has not run on Windows, and the MSVC build has never run.
- `gsdll64.dll` and `gswin64c.exe` need the Visual C++ runtime, which neither
  the original installer nor this one installs.
- `installer/` and the original `Installer/` differ only in case, so a Windows
  checkout merges them into one folder.
- Under Wine the "Remove" button of the installer wizard did nothing
  (`msiexec /x` works), context menu icons had a black background, and the
  Slint software renderer panicked at start.
- Date formats with non-Gregorian calendars (fa-IR) are not implemented.
- 41 shipped ImageMagick libraries are imported by nothing. Removing them would
  shrink the MSI by roughly 12 MiB but needs testing (`BENCHMARKS.md`).
- A session that ends after the last window is closed, while conversions still
  run, is not heard of. `Registry.xml` is saved before that wait; a downloaded
  installer is not started.
- The preserved defects K1 to K13 include data loss (K1, K2, K11, K12).

## Resume

1. Read `PROGRESS.md`, then `PARITY.md` for open rows.
2. `cargo test` replays the golden files.
3. `tests/oracle/regenerate.sh` re-records them from the C# sources (needs the
   .NET 8 SDK and 64-bit Wine).
4. `RELEASE.md` builds the package and lists the ignored test suites and the
   dependency audit.

## Environment notes

- `wine64` aborts in the cloud container unless started with a clean
  environment (`env -i`); `regenerate.sh` does this. A test runner for
  `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER`:

  ```sh
  #!/bin/sh
  exec env -i HOME="$HOME" PATH=/usr/bin:/bin WINEPREFIX="$HOME/.wine64" \
      WINEDEBUG=-all LANG=C.UTF-8 DISPLAY="${DISPLAY:-}" \
      XAUTHORITY="${XAUTHORITY:-}" /usr/lib/wine/wine64 "$@"
  ```

- Tests that create windows need `DISPLAY` and `XAUTHORITY` (`xvfb-run`).
- `FC_BACKENDS` for the engine tests is read at compile time, as a Windows path
  (`Z:\...`).
- `.gitignore` excludes `bin/`, so do not use `src/bin/` in Rust crates.
