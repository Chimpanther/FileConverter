# Rust rewrite: decisions

Dates are 2026-12.

## Product and structure

| # | Decision | Reason |
|---|---|---|
| D1 | End state A, standalone replacement | Task requirement |
| D2 | Workspace at the repository root; C# stays under `Application/` | Keeps the oracle runnable and the original intact until removal is approved |
| D3 | GUI in Slint | Native code, no runtime, GPL-compatible licence, software renderer fallback for VMs and remote desktop. egui (immediate mode, weaker native text and accessibility) and raw Win32 (cost) were considered |
| D4 | Keep the bundled FFmpeg binary | Custom-command presets may use any codec in that build; no benefit in replacing it |
| D5 | Replace in-process Magick.NET with the `magick` command line tool | Magick.NET is .NET only. A child process isolates crashes and allows cancellation. Magick.NET 14.10.2 also carries 144 published advisories |
| D6 | Keep Ghostscript 10.02.1 | Parity. Upgrading it is recommended as a separate change |
| D7 | Version 3.0.0, same MSI `UpgradeCode` | Windows Installer only upgrades when the version is higher than 2.2.0 |
| D8 | Keep the shell extension CLSID, and the executable and DLL names | In-place upgrade, existing shortcuts and scripts keep working |
| D9 | Settings stay in the same XML files and format | Users can roll back to 2.2.0 |
| D10 | Windows 10 or later only; the installer refuses older versions. 2.2.0 runs wherever .NET Framework 4.8 does, Windows 7 SP1 and 8.1 included, so this drops support (see O4) | Rust's `x86_64-pc-windows` targets require Windows 10 |
| D11 | The progress output of `magick -monitor` goes to a temporary file that is read while the process runs, with the pipe as fallback | Under Wine its very small writes to a Windows pipe cost most of a conversion. Dropping `-monitor` would have lost the progress bar within an image |
| D12 | Proxy configuration scripts and automatic detection are evaluated with WinHTTP; an unreachable answer falls back to the fixed settings | .NET's default proxy did the same. A fixed proxy is still read by the HTTP library |
| D13 | An image output that more than one job of the run writes is first written by `magick.exe` under the same name in a folder of its own in the temporary folder. When that file appears, which is when the coder opens it, the job opens the real output, emptied and closed to other writers and to deletion, and copies the finished bytes into it. A job that cannot get it is stopped and fails with the original's message | Magick.NET opens an output for one writer, `magick.exe` does not. Recorded from the original: of two jobs writing the same PNG or WebP at the same time, the later one failed. Without this both succeeded in the port, and with "delete input" both sources were deleted for one result. The command is that of an unshared conversion, so the bytes are the same but for the times of writing. Not done for a name containing `%` or a temporary path of 260 characters or more: there both jobs succeed, where the original would fail the second |

## How defects in the original are treated

The port preserves deterministic observable behaviour, including odd
behaviour. It does not reproduce crashes and hangs: those become a failed job
while the rest of the queue continues. Defects that lose user data are
preserved in the port and listed for the owner to decide, because a fix is a
behaviour change.

### Preserved, and recommended for a separate fix

| # | Behaviour | Consequence |
|---|---|---|
| K1 | Two inputs with the same stem in one batch get the same output name. With FFmpeg the second job fails and deletes the first job's finished file. With several jobs at once, the file survives if the first job still has it open when the second one fails (Windows refuses the deletion), and is deleted if it is already closed. The same happens without equal stems when an input is renamed to `_TEMP` and another job takes the name it leaves: `a.mp3` then `a.wav` to MP3 with "delete input" leaves neither `a.mp3` nor its result | Data loss; with "delete input" both source and result can be lost |
| K2 | The same collision with ImageMagick: one after the other, the second job overwrites the first silently. At the same time, the job that gets to the output second fails; its cleanup deletes the output if the other job has finished writing it by then, although that job reports success and has applied its input action. In both programs that takes the other job finishing between the failure and the cleanup, a moment later | Data loss; with "delete input" a source and its result can both be lost |
| K3 | FFmpeg exit code is ignored; failure is detected from words in stderr | A silent FFmpeg failure can still delete or archive the input |
| K4 | An input renamed to `_TEMP` is not renamed back if the job fails | File appears to be missing |
| K5 | A metadata tag containing "Error" fails a good conversion and deletes the output | Lost work |
| K6 | The 8-bit WAV option passes an encoder FFmpeg does not have | Option always fails |
| K7 | PDF to PDF passes density 0 and fails | Feature does not work |
| K8 | CD ripping omits the last sector of each track | 13 ms missing per track |
| K9 | Upper-case extensions skip the compatibility check | Different errors depending on case |
| K10 | Once the settings window has been closed, a window opened again in the same process shows the old edits and its Save writes none of the new ones | Edits silently lost. Follows from `SettingsViewModel.CloseSettings` and `SettingsService.RevertSettings`; not confirmed on a running original |
| K11 | ImageMagick expands `%` in output names and folders: `y%d.jpg` is written as `y0.jpg` | Overwrites a file of that name. The job reports its output missing and still applies the input action. The expansion was measured with Magick.NET 14.10.2 under Wine |
| K12 | Removing the disc during extraction is not detected. The message "The CD has been ejected." exists but its window never receives the notification, and a failed read ends the file early without an error | A truncated track is reported as done |
| K13 | A CD drive that cannot be opened is reported as "CD drive is not ready" when the job runs; "Can't read CD drive X" is practically never shown, as `Ripper.dll` reports success when `CreateFile` fails | Less precise message |

For K1 and K2 with several jobs at once, which outcome happens depends on how
long each job takes, and the port runs separate processes, so it can differ in
how often each happens (`tests/golden/scenarios.json`, scenarios marked racy).
The recorded K2 scenarios run a 4000 x 4000 input beside a 1500 x 1500 one with
the same stem. Of 72 runs of the original, the large job failed in 47, and in 28
of those deleted the small job's finished file. In 48 runs of the port on the
same machine both jobs succeeded every time, as the original did in the other
25: the small job is over before the large one gets to the output. The data loss
is still there in the port where the times meet: with a second input of 1800 to
1970 pixels instead, it failed the large job in 83 of 96 runs and deleted the
other job's finished file in 4 of them.

### Intended divergences

| # | Original | Port | Reason |
|---|---|---|---|
| V1 | An input without extension crashes the whole batch | That job fails | Crash |
| V2 | An invalid date format or unreadable PDF crashes during preparation | That job fails | Crash |
| V3 | Cancelling a GIF job whose input needs no intermediate PNG (video, PNG, GIF) throws a null reference. Recorded for a video: the exception leaves the cancel command, on the thread of the user interface, after the job was marked failed | The job fails as canceled, its output is removed and the input is kept. Once FFmpeg has succeeded and itself deleted or archived the input, the cancel is no longer accepted, so that the GIF is not removed as well | Crash |
| V4 | GIF with "move to archive" stays in progress forever | Archived once, job done | Hang |
| V5 | An exception in post-processing leaves the job stuck | Job fails, outputs kept | Hang |
| V6 | FFmpeg stdout is redirected and never read, which can block long jobs | Both pipes are drained | Hang |
| V7 | FFmpeg stderr is decoded with the system code page | Decoded as UTF-8 | Non-ASCII names broke error filtering |
| V8 | Explorer paths are truncated at 259 characters | Passed in full | Truncated path never worked |
| V9 | A preset without input types removes the whole Explorer menu | That preset is not shown | Crash |
| V10 | A preset file with no presets cannot be loaded | Loads | Crash-like failure of the app's own output |
| V11 | Settings are copied over the old file even after a failed serialisation | Atomic replace | Corruption |
| V12 | Update download finishes but the installer is never started | Installer starts on exit | The feature the UI promises |
| V13 | Released 2.2 installs may show English only and lack Office assemblies | Localisation and Office work as the source intends | Packaging defects |

The entries below were established by reading the C# sources; none of the
original's behaviour in them was run.

#### Application and settings window

| # | Original | Port | Reason |
|---|---|---|---|
| V14 | A launch that opens no window leaves the process running until it is killed or the session ends (`ShutdownMode="OnLastWindowClose"` in `Application.xaml`, and nothing calls `Shutdown`): files without `--conversion-preset`, an unknown option with no `--settings` or `--verbose` before it, or `--register-shell-extension` or `--unregister-shell-extension` without a path and nothing else | The process exits, with the first error code, once a pending update check has had its chance to show its window | Hang: an invisible process that never ends |
| V15 | Settings that cannot be loaded, with the settings window asked for (`--settings`): the window's view model throws a null reference. The message with code 0x04 comes first, unless an unknown option had stopped the parsing | Message with code 0x04, exit code 4 | Crash |
| V16 | Importing a preset file that cannot be read or parsed is an unhandled exception | The error is shown and the presets are unchanged | Crash |
| V17 | An output file name template with an invalid date format, typed in the settings window or stored in a preset it shows, throws in the preview converter and the validation | The template box shows a validation error | Crash |
| V18 | An Office `App Paths` key without a default value throws: the settings window cannot be built, and a job for that application fails with the initialisation error | Office counts as not installed: the extensions are red and the job says the application is not available | Crash |

#### Explorer menu

| # | Original | Port | Reason |
|---|---|---|---|
| V19 | A matching preset with an empty folder name (`a//b`, `/b`) throws while the menu is built, and no menu is shown | The menu is shown without that preset | Crash |
| V20 | No limit on the folder levels of a preset | A preset with more than 256 levels is not shown | A hostile name must not overflow the stack of Explorer |

#### Conversion

| # | Original | Port | Reason |
|---|---|---|---|
| V21 | A CD track whose compression cannot be prepared (for example `ffmpeg.exe` is missing) is extracted, and starting the compression then throws on its own thread, which ends the process | The track fails with the compression's error | Crash |
| V22 | Cancelling a GIF job during the colour indexing pass still starts the second FFmpeg pass and kills it | The second pass is not started. Only the log differs | The pass could produce nothing that is kept |

## Open questions for the owner

- O1: The update check reads `version.xml` from `Tichau/FileConverter`. For a
  fork, an upstream 3.x .NET release would be offered as an update to the Rust
  build. Keep the URL, change it, or disable the check by default?
- O2: Apply fixes K1 to K13 after parity is accepted?
- O3: The downloaded installer is not signature-checked (original behaviour).
  Add verification?
- O4: Is it acceptable that 3.0.0 no longer installs on Windows 7 and 8.1 (D10)?
  An upgrade there is refused and 2.2.0 stays installed.
