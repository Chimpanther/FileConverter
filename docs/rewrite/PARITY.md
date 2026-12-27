# Rust rewrite: feature parity matrix

Status values: **Open** (not implemented), **Built** (implemented, no parity
evidence yet), **Golden** (matches behaviour recorded from the original),
**Wine** (exercised as a Windows binary under Wine), **Windows** (verified on a
real Windows machine), **Blocked** (cannot be verified here; reason given).

A row is finished only with Golden or Wine evidence, plus Windows evidence
where the behaviour depends on real Windows components.

## Settings, presets and naming

| ID | Behaviour | Crate | Status |
|---|---|---|---|
| S01 | Read `%LocalAppData%\FileConverter\Settings.user.xml`, all scalar forms and legacy keys (`Bitrate`, `Encoding`) | fc-settings | Open |
| S02 | Write the same XML byte layout (UTF-8, no BOM, CRLF, four spaces, member order) | fc-settings | Open |
| S03 | Migration from version 2 and 3 files | fc-core, fc-settings | Open |
| S04 | Post-install merge of user and shipped presets | fc-core, fc-settings | Open |
| S05 | Prompt and reset on corrupt settings | fc-settings, fc-app | Open |
| S06 | Shipped `Settings.default.xml` (76 presets) loads unchanged | fc-settings | Open |
| S07 | Preset import and export (`<Presets>`), `PresetSamples/` | fc-settings, fc-app | Open |
| S08 | `Registry.xml` (last update check, last import folder) | fc-settings | Open |
| S09 | Default settings per output type, compatibility filtering | fc-core | Golden |
| S10 | Output name template, all tokens, replacement order | fc-core | Golden |
| S11 | `(d:...)` .NET date formats in the application language | fc-core, fc-windows | Golden (formatter); locale source Open |
| S12 | Unique names ` (2)`, path validation, folder creation | fc-core, fc-engine | Golden (rules) |
| S13 | Language detection and selection, 28 languages | fc-core, fc-i18n | Open |

## Conversion

| ID | Behaviour | Crate | Status |
|---|---|---|---|
| C01 | Job routing by input extension and output type | fc-core | Golden |
| C02 | FFmpeg arguments for all 14 FFmpeg outputs, hardware modes, custom command | fc-core | Golden |
| C03 | FFmpeg progress and error detection | fc-core | Golden |
| C04 | FFmpeg execution, cancellation, intermediate cleanup | fc-engine | Open |
| C05 | Image conversion: scale, rotate, clamp, maximum size, quality, per format reading quirks | fc-engine | Open |
| C06 | PDF to images, one file per page, 200 dpi times scale | fc-engine | Open |
| C07 | GIF pipeline (PNG intermediate, palette) | fc-engine | Open |
| C08 | ICO pipeline (power of two, max 256) | fc-engine | Open |
| C09 | Word, Excel, PowerPoint to PDF and images through COM | fc-windows, fc-engine | Open |
| C10 | Audio CD track extraction and encoding | fc-windows, fc-engine | Open |
| C11 | Input actions: keep, archive (localised folder), delete; `_TEMP` rename | fc-engine | Open |
| C12 | Copy input timestamps to outputs | fc-engine, fc-windows | Open |
| C13 | Delete outputs on failure or cancel | fc-engine | Open |

## Queue

| ID | Behaviour | Crate | Status |
|---|---|---|---|
| Q01 | All jobs prepared before any starts; start in order | fc-queue | Open |
| Q02 | Concurrency limit, 0 means half the processors | fc-queue | Open |
| Q03 | CD extraction blocks other job starts | fc-queue | Open |
| Q04 | Copy outputs to clipboard after the queue | fc-queue, fc-windows | Open |

## Application

| ID | Behaviour | Crate | Status |
|---|---|---|---|
| A01 | Command line: all options, `--input-files`, preset lookup | fc-app | Open |
| A02 | Exit codes 0x01 to 0x0F | fc-app | Open |
| A03 | Help window | fc-app | Open |
| A04 | Conversion window: rows, states, progress, estimate, cancel | fc-app | Open |
| A05 | Taskbar progress | fc-app, fc-windows | Open |
| A06 | Auto exit with countdown | fc-app | Open |
| A07 | Settings window: preset tree, folders, drag and drop, validation, editors | fc-app | Open |
| A08 | Settings window: application options and About tab | fc-app | Open |
| A09 | Diagnostics logs and window, one-day retention | fc-app | Open |
| A10 | Update check, change log, download, install on exit | fc-app | Open |
| A11 | Attach to the parent console | fc-windows | Open |

## Windows integration and packaging

| ID | Behaviour | Crate | Status |
|---|---|---|---|
| W01 | Explorer menu: folders, order, enabled state, icons, settings entry | fc-shell | Open |
| W02 | Menu launch command line and long-selection list file | fc-shell | Open |
| W03 | Register and unregister the extension; remove legacy .NET values | fc-windows, fc-app | Open |
| W04 | `HKCU\Software\FileConverter` (`Path`, `DisplayPresetIcons`) | installer, fc-shell | Open |
| W05 | MSI: files, shortcuts, licence, upgrade from 2.2.0, uninstall, rollback | installer | Open |
| W06 | No .NET dependency in the shipped product | all | Open |
| W07 | Licence and attribution notices shipped | installer | Open |
