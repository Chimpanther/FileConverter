# Rust rewrite: architecture

Cargo workspace at the repository root. Dependencies point downwards only.

```
fc-app (FileConverter.exe)        fc-shell (FileConverterExtension.dll)
  | GUI, CLI, updater, logs          | IShellExtInit + IContextMenu
  |                                  |
  +-- fc-windows   +-- fc-queue      +-- fc-settings
  |      |         |      |                |
  |      +---------+--> fc-engine           |
  |                        |                |
  +-- fc-i18n              +------> fc-core <+
```

| Crate | Owns | May use OS APIs |
|---|---|---|
| `fc-core` | Presets, settings rules, categories, Windows path rules, output templates, .NET date formats, FFmpeg command planning, progress parsing, job routing | No |
| `fc-settings` | XML formats (settings, presets import/export, Registry.xml, version.xml), load/save/migrate/post-install | Filesystem only |
| `fc-i18n` | String tables generated from the original `.resx` files | No |
| `fc-engine` | One job: prepare, convert, post-process. Runs FFmpeg and ImageMagick as child processes. `Platform` trait for OS services | Processes, filesystem |
| `fc-queue` | Ordering, concurrency limit, CD gating, cancellation, events | Threads |
| `fc-windows` | `Platform` implementation: registry, known folders, locale data, file times, clipboard, Office COM, CD ripping, message boxes, console, taskbar, session end, automatic proxy settings | Yes (`unsafe` confined here) |
| `fc-shell` | Explorer menu model (pure, testable) and the COM server | Yes (`unsafe` in the COM module) |
| `fc-app` | Command line, Slint GUI, update check, diagnostics, registration | Through `fc-windows` |

## Process model

Explorer loads only `FileConverterExtension.dll`. It reads preset names and
input types, shows the menu and starts `FileConverter.exe`. Conversions never
run inside Explorer. FFmpeg and ImageMagick run as child processes of the
application, so a codec crash fails one job.

## Backends

| Backend | Form | Source |
|---|---|---|
| FFmpeg 8.0.1 (gyan essentials) | `ffmpeg.exe` | `Middleware/`, unchanged |
| ImageMagick | `magick\bin\magick.exe` + DLLs | `tools/imagemagick.lock.json` |
| Ghostscript 10.02.1 | `gsdll64.dll`, `gswin64c.exe` | `Middleware/`, unchanged |
| Microsoft Office | COM automation | Installed by the user |
| CD drive | Windows IOCTLs | Replaces `Ripper.dll` and `yeti.mmedia.dll` |

## Unsafe code

The workspace denies `unsafe_code`. `fc-windows` and the COM module of
`fc-shell` opt out locally; every block states its safety invariant
(`clippy::undocumented_unsafe_blocks` is denied).

## Error handling

Libraries return `Result` with `thiserror` types. A panic inside a job must not
take down the queue, and a panic must never cross the COM boundary.
