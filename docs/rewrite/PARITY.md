# Rust rewrite: feature parity matrix

Checked on 2026-12-27 at commit `dd10fc4` by running the evidence again from a
clean clone. **Nothing has been run on real Windows.** "Wine" below means Wine 9
on Linux and is not evidence about Windows.

## Status values

| Status | Meaning |
|---|---|
| Golden | Compared with behaviour recorded from the original C# code (`tests/golden/`, `crates/fc-settings/tests/golden/`), replayed by `cargo test`; the cancellation, parallel job and collision scenarios need the backends and `-- --ignored` |
| Differential | Output files compared with those the original code produced, both under Wine (`tests/differential/run.sh`) |
| Wine | Run as a Windows binary under Wine (automated test or driven run), with no recording of the original to compare against |
| Unit | Only tests written from reading the original source |
| Needs Windows | Cannot be verified here; the reason is given |
| Not done | Behaviour of the original, or of the release, that is missing |

A row is finished only with Golden, Differential or Wine evidence, plus Windows
evidence where the behaviour depends on real Windows components. The last column
says what still lacks evidence, so a row with an entry there is not finished.

## Evidence run on 2026-12-27

| Run | Result |
|---|---|
| `cargo test --workspace` (Linux) | all pass |
| `cargo test --workspace --target x86_64-pc-windows-gnu` (Wine) | all pass, 26 tests ignored by design |
| `-p fc-engine --test windows -- --ignored` with `FC_BACKENDS` (Wine) | 25 of 25 pass |
| `-p fc-shell --test explorer -- --ignored` (Wine, disposable prefix) | 39 of 39 checks pass |
| `-p fc-windows --lib -- --ignored` (machine registry, disposable prefix) | 1 of 1 passes |
| `tests/differential/run.sh` | 68 identical, 46 equivalent, 2 different (both intended: V1 and a case where the original itself crashes) |
| `installer/test/wine_test.py` | 68 checks, 0 failed |
| `tests/oracle/regenerate.sh` | golden sets reproduce from the original code except clock values, hashes, temporary names and command line lengths |
| `tools/build-release.sh` in a fresh `git clone` | builds the MSI; 545 files staged |
| `cargo fmt --check`, `cargo clippy --all-targets -D warnings` (Windows target) | clean |
| GUI and command line runs of the staged application, scripted with xdotool (Wine, Xvfb) | referred to below as "driven run" |

Cancellation, parallel jobs and colliding names were recorded later, with the
original `ConversionService` and job classes (`tests/oracle/record_scenarios.sh`,
`tests/golden/scenarios.json`) and replayed on the port by
`crates/fc-engine/tests/scenarios.rs`. Each scenario compares the job states,
the status and error texts, the output path of each job, the order in which jobs
start and end, the list put on the clipboard, whether a deletion was refused,
and every file left among inputs, outputs, archive and temporary folder (which
input it is or what it looks like, and whose write time it carries). Progress
values, remaining time and window contents are not compared. In the recording:

- a cancel is the job's `CancelCommand`, which the button runs, called by the
  recorder at a point of the conversion, not a click in the window;
- where that call throws, the recorder ends its process, as the unhandled
  exception would end the application; the real window was not run;
- the CD drive is a stub that names a drive letter;
- files held open and writes refused are Wine's rendering of Windows share
  modes, not checked on Windows;
- 13 of the 66 scenarios depend on chance. The file holds every outcome seen in
  the recordings (24 runs of each of seven of them; 36 to 136 runs of each of
  the six `ffmpeg-together` ones, partly on one or two CPUs), and the port has
  to produce one of them. It does not have to produce them as often: K2's
  deletion of a finished file did not happen in the port at the recorded sizes
  (`DECISIONS.md`). The list may still be short of a rare outcome.

Limits of the recordings: the oracle runs the original sources on .NET 8 under
Wine, while the product runs on .NET Framework 4.8 under Windows. Culture data
and number formatting could differ between the two and have not been compared.
UI code (XAML, view models), Explorer, COM registration, MSI, Office automation
and CD access were not recorded from the original.

## Settings, presets and naming

| ID | Behaviour | Crate | Status | Evidence | Not shown |
|---|---|---|---|---|---|
| S01 | Read `%LocalAppData%\FileConverter\Settings.user.xml`, all scalar forms and legacy keys (`Bitrate`, `Encoding`) | fc-settings | Golden, Wine | `golden::probe` (164 settings cases), `golden::load` (`load/legacy-keys`); driven run | |
| S02 | Write the same XML byte layout (UTF-8, no BOM, CRLF, four spaces, member order) | fc-settings | Golden | `golden::load` and `golden::probe` compare written bytes | Recorded with .NET 8 serialisation |
| S03 | Migration from version 2 and 3 files | fc-core, fc-settings | Golden | `load/legacy-speed`, `load/comma-scale-v3`, `load/version-*`; `store::an_old_file_is_migrated_and_saved_at_once` | |
| S04 | Post-install merge of user and shipped presets | fc-core, fc-settings | Golden, Wine | `golden::post_install` (6, one intended: V10); `--post-install-init` in driven run and `wine_test.py` | |
| S05 | Prompt and reset on corrupt settings | fc-settings, fc-app | Golden, Wine | `golden::load` records the prompt; driven run: answering No keeps the file and exits 4 | Answering Yes is unit only (`startup::tests::answering_yes_...`) |
| S06 | Shipped `Settings.default.xml` (76 presets) loads unchanged | fc-settings | Golden | `golden.rs default_settings`, `load/default-file`, `store::the_shipped_defaults_keep_their_presets_through_a_round_trip` | |
| S07 | Preset import and export (`<Presets>`), `PresetSamples/` | fc-settings, fc-app | Golden, Wine | `golden::probe` (12 preset cases); `store::the_preset_samples_round_trip`; driven run: exported and imported through the file dialogs | Real Windows file dialog |
| S08 | `Registry.xml` (last update check, last import folder) | fc-settings | Golden, Wine | `golden::probe` (11 registry cases); driven update run wrote `LastUpdateCheckDate` | |
| S09 | Default settings per output type, compatibility filtering | fc-core | Golden | `default_settings`, `categories_and_compatibility` | |
| S10 | Output name template, all tokens, replacement order | fc-core | Golden | `output_templates` (573 cases) | |
| S11 | `(d:...)` .NET date formats in the application language | fc-core, fc-windows | Golden (formatter), Wine (locale data) | `output_templates`; `fc-windows locale_data_matches_the_recorded_cultures` (12 cultures); driven run in fr-FR | Needs Windows: locale data of a real system, other cultures |
| S12 | Unique names ` (2)`, path validation, folder creation | fc-core, fc-engine | Golden, Differential | `unique_names`, `path_inspection`; `collision-existing`, `subfolder-backslash` | |
| S13 | Language detection and selection, 28 languages | fc-core, fc-i18n | Unit, Wine | `strings::language_detection_matches_exact_then_parent`, `resources_are_byte_identical_to_the_original_files`; driven run in en and fr-FR | Needs Windows: detection from a real UI culture; right-to-left and CJK rendering were not looked at |

## Conversion

| ID | Behaviour | Crate | Status | Evidence | Not shown |
|---|---|---|---|---|---|
| C01 | Job routing by input extension and output type | fc-core | Golden | `job_routing`, `categories_and_compatibility` | |
| C02 | FFmpeg arguments for all 14 FFmpeg outputs, hardware modes, custom command | fc-core | Golden | `ffmpeg_command_lines` (710 cases) | See C15 |
| C03 | FFmpeg progress and error detection | fc-core | Golden, Wine | `ffmpeg_output_parsing`, `line_splitting_handles_bare_carriage_returns`; progress and estimate seen in driven run | |
| C04 | FFmpeg execution, cancellation, intermediate cleanup | fc-engine | Golden (cancellation), Differential, Wine | audio and video differential cases; `scenarios.rs` `cancel/ffmpeg-*`, `cancel/queued`, `cancel/running-*`, `cancel/one-of-two-running`, `cancel/same-stem-*`, `cancel/gif-image-indexing`: a running job fails as canceled, its output is removed, the input action does not run, a renamed input stays renamed (K4), a queued job cannot be canceled, the queue goes on; `cancelling_ffmpeg_kills_it_and_deletes_the_output`; driven run cancel | Cancelled on the original: MP3 conversions held to real time and the FFmpeg step of a GIF from JPEG. Not cancelled there: video outputs, other audio outputs, unpaced runs. A GIF from video crashes the original (V3), so the port's cancel of it has nothing to compare with. Icon and Office jobs and CD extraction were not canceled on the original |
| C05 | Image conversion: scale, rotate, clamp, maximum size, quality, per format reading quirks | fc-engine | Differential, Golden (jobs writing one file), Wine | `jpg-*`, `alpha-*`, `x-*-image-*`, `x-scale-*`, `x-rotate-*`, `x-all-operations`; `magick::tests`; `scenarios.rs` `parallel/images-*`, `collision/images-*` (K2, D13), `cancel/gif-image-reading`; `a_shared_image_output_is_written_as_an_unshared_one`, `an_image_output_another_writer_holds_fails_the_job_and_is_kept`, `a_refused_job_deletes_the_output_finished_before_its_cleanup`, `a_panic_while_writing_a_shared_image_output_fails_the_job`; `progress_advances_during_image_conversions`, `cancelling_an_image_conversion_kills_magick_and_deletes_the_output` | A plain image conversion was not canceled on the original, only the PNG step of a GIF. Jobs writing one file were recorded for PNG and WebP outputs; the failure text for JPEG, PDF and AVIF was seen in a probe of the original and is not replayed. See C14 for formats without a comparison |
| C06 | PDF to images, one file per page, 200 dpi times scale | fc-engine | Differential, Golden (cancel), Wine | `pdf-*`, `x-pdf-*`, `x-long-pdf`, `x-unicode-pdf` (`pdf-Pdf` fails as the original does, K7); `scenarios.rs` `cancel/pdf-*`: canceled while the second of four pages is written, no page is left, the input is kept and not deleted or archived, the row keeps the second page's name, the next job runs; `cancelling_between_pdf_pages_deletes_the_written_pages` | Canceling while the document is being read or during a later page was not recorded; multi page PDFs sharing names with another job were not run |
| C07 | GIF pipeline (PNG intermediate, palette) | fc-engine | Differential, Wine | `mp4-Gif`, `jpg-Gif`, `alpha-Gif`, `gif-*`, `x-gif-*`; engine GIF tests | |
| C08 | ICO pipeline (power of two, max 256) | fc-engine | Differential | `jpg-Ico`, `alpha-Ico`, `pdf-Ico`, `x-ico-*`, `x-gif-ico`, `x-svg-drawing-Ico` | |
| C09 | Word, Excel, PowerPoint to PDF and images through COM | fc-windows, fc-engine | Unit; Needs Windows | `office::tests` (call order against a fake object), `office_*` engine tests with a fake system; driven run without Office shows the "must be installed" failure | Needs Windows with Office: no call has reached Office, and there is no recording of the original |
| C10 | Audio CD track extraction and encoding | fc-windows, fc-engine | Unit; Needs Windows | `cd::tests`, `cd_device::tests`, `audio_cd_*` engine tests with a fake drive; driven run shows the failure for a `.cda` outside a CD drive | Needs a real optical drive |
| C11 | Input actions: keep, archive (localised folder), delete; `_TEMP` rename | fc-engine | Differential, Wine | `archive`, `delete`, `delete-failed`, `same-path-*`, `x-temp-kept`; driven run created `Archives de conversions` in fr-FR | |
| C12 | Copy input timestamps to outputs | fc-engine, fc-windows | Differential (last write), Wine | every differential case checks the copied write time; `fc-windows copies_all_three_times_and_keeps_the_content` | Needs Windows: creation times are not kept by this system |
| C13 | Delete outputs on failure or cancel | fc-engine | Golden, Differential, Wine | `broken-*`, `delete-failed`; every `cancel/*` and `collision/*` scenario, including a failed job deleting another job's finished file (K1, K2) and being refused while that file is still open; driven run cancel removed both outputs | What the original leaves after it crashes on a GIF cancel depends on the FFmpeg process it leaves running and is not compared. Share modes on real Windows |
| C14 | 62 advertised input extensions plus `xcf` are readable | fc-engine, packaging | Differential (part), Wine (part) | compared: wav, mp4, gif, jpg, png, pdf, bmp, tga, webp, avif, tif, psd, ico, svg. Converted under Wine without comparison: dds, exr, heic, jfif | Not exercised: arw, cr2, dng, nef, raf, xcf (no sample files; coders are present) and the other audio and video containers (same `ffmpeg.exe` as the original) |
| C15 | NVIDIA CUDA and AMD AMF encoding | fc-core, fc-engine | Golden (arguments); Needs Windows | `ffmpeg_command_lines` | Needs the GPUs; no hardware encode has run |
| C16 | Ejection during extraction and a drive that cannot be opened behave as in the original (K12, K13) | fc-windows | Unit, Wine (the original's notification window); Needs Windows | `cd::tests::a_read_error_leaves_a_short_file_and_succeeds`, `cd_device::tests::a_drive_that_cannot_be_opened_is_not_ready`. In `Ripper.dll`, `CDDrive.Open` returns true when `CreateFile` fails, and the window that raises "The CD has been ejected." belongs to the queue thread, which never retrieves messages: run under Wine, the original window got no message while its thread slept and did while it pumped. `LockCD` also blocks the eject button during extraction | Needs a real optical drive: forced or USB removal |
| C17 | UNC, long and non-ASCII paths convert | fc-core, fc-engine | Differential (long, non-ASCII), Golden (UNC validation) | `long-path`, `x-long-jpg`, `x-long-pdf`, `unicode`, `x-unicode-*`; `path_inspection` | No conversion from a UNC share has run |

## Queue

| ID | Behaviour | Crate | Status | Evidence | Not shown |
|---|---|---|---|---|---|
| Q01 | All jobs prepared before any starts; start in order | fc-queue | Golden, Unit, Wine | `scenarios.rs` `queue/*`, `parallel/*`, `collision/*`, `cancel/*`: order of starts and ends, results and files match the original `ConversionService`, with output names decided before anything runs (`collision/renamed-input-*`); `scheduler::all_jobs_are_prepared_first_and_start_in_order_within_the_limit` | Order is certain only where input lengths or sizes separate the jobs; scenarios that depend on chance accept any recorded outcome. Jobs of different kinds in one batch (audio with images or documents) were not recorded |
| Q02 | Concurrency limit, 0 means half the processors | fc-queue | Golden, Unit | `queue/limit-two`, `-three`, `-default` (0), `-negative` (-1), `-more-than-jobs` (9) against the original; `zero_or_less_means_half_the_processors` | Recorded on 4 processors only (half is 2); on another count the two default scenarios are skipped. More than 64 processors, processor groups |
| Q03 | CD extraction blocks other job starts | fc-queue | Golden (scheduling), Unit | `queue/cd-job-blocks-starts`, `queue/cd-job-starts-beside-others`, with one drive taken to be a CD drive on both sides; `a_job_reading_a_disc_blocks_every_start_until_it_releases_the_drive`, `audio_cd_tracks_are_ripped_one_at_a_time_and_encoded` | The recorded jobs are MP3 conversions of files on that drive, not extractions (the original's extraction job is a stub in the recorder). Both programs release the drive just before the job is reported done, so the next job may be seen to start first; that order is not compared. Real drive |
| Q04 | Copy outputs to clipboard after the queue | fc-queue, fc-windows | Golden (file list), Unit, Wine | every scenario compares the list, which includes the outputs of failed and canceled jobs; `events_follow_the_queue_and_the_clipboard_is_optional`, `clipboard::tests::round_trips_unicode_and_long_paths`; driven run logged the copy | The list is read from the original's log, its clipboard call is a stub. Needs Windows: pasting in Explorer |

## Application

| ID | Behaviour | Crate | Status | Evidence | Not shown |
|---|---|---|---|---|---|
| A01 | Command line: all options, `--input-files`, preset lookup | fc-app | Unit, Wine | `cli::tests`; driven run (`--version`, `--input-files`, `--verbose`, `--settings`, unknown option) | No recording of the original's parser |
| A02 | Exit codes 0x01 to 0x0F | fc-app | Wine | driven run: 01, 02, 03, 04, 0B, 0C, 0E, 0F | 0D is unit only; 05 (registry failure) was not produced |
| A03 | Help window with the animated usage picture | fc-app | Wine | driven run; `animation::tests` | |
| A04 | Conversion window: rows, states, progress, estimate, cancel | fc-app | Unit, Wine | `conversion::tests`; driven run | Window pixels are not compared with WPF |
| A05 | Taskbar progress | fc-app, fc-windows | Unit; Needs Windows | `the_first_failed_or_running_job_colours_the_taskbar` | Wine shows no taskbar button: the `ITaskbarList3` calls have no evidence |
| A06 | Auto exit with countdown | fc-app | Unit, Wine | `the_countdown_steps_once_a_second`; driven run (countdown in fr-FR, exit 0) | Cancelling the countdown by opening a window is unit only |
| A07 | Settings window: preset tree, folders, drag and drop, validation, editors, input types, Office warnings | fc-app | Unit, Wine | `preset_tree::tests`, `editor::tests`, `input_types::tests`; driven run (new preset, drag and drop, Delete, Save, import, export, red Office extensions); driven run of the input type tree: expanded at first, collapsed by the triangle and by Left, `-`, expanded by Right, `+`, `*` on a focused category, expanded again after another preset or output format. Intended differences of this window: V15 to V18 | New folder, duplicate and validation messages were not driven in the window. Expanding again after a preset is dragged was not driven. Up and Down do not move between the rows of the input type tree as in WPF (Tab does), and Right on an expanded category does not move to its first extension |
| A08 | Settings window: application options and About tab | fc-app | Unit, Wine | `session::tests`, `format::tests`, `change_log_header_joins_the_licence_lines`; driven run | "See change log" and the web links were not clicked |
| A09 | Diagnostics logs and window, one-day retention | fc-app | Unit, Wine | `diagnostics::tests`; driven run (one tab and file per thread) | |
| A10 | Update check, change log, download, install on exit | fc-app | Unit, Wine | `upgrade::tests`, `gui::http::tests`; `examples/preview.rs` run downloaded a pretend installer and started it on exit | The real `version.xml` server over TLS and a real MSI upgrade from inside the application |
| A11 | Attach to the parent console | fc-windows | Wine (redirected output only); Needs Windows | `--version` output captured | Output in a real console window |
| A12 | Closing the conversion window lets running jobs finish | fc-app | Unit; Needs Windows | `drain_delivers_what_arrives_while_running_and_what_is_left` | Not driven: the Xvfb session has no window manager |
| A13 | Windows session end does not start the downloaded installer and saves state | fc-app, fc-windows | Wine; Needs Windows | On `WM_QUERYENDSESSION`, as WPF does for `OnSessionEnding`, the exit handling runs before the message returns: no installer, `Registry.xml` saved, logs closed. `session_end` tests in `fc-windows` and `fc-app` (ignored by default, they need a display); driven run ended with `wineboot --end-session`; `upgrade::tests` for the skipped installer | Real log off and shut down, including while conversions run or a message box is open |
| A14 | Update check works behind the system proxy, including detection and configuration scripts | fc-app, fc-windows | Wine; Needs Windows | `proxy::tests` and `a_configuration_script_is_obeyed_after_redirections_too` (WinHTTP with a local script); driven run with a script set in the user's Internet settings sent the version check through the proxy it named. A fixed proxy is read by `reqwest` as before. An unreachable proxy from a script falls back to the fixed settings (`an_unreachable_proxy_of_a_script_is_passed_over`) | A real network with WPAD (DHCP or DNS) or a PAC script; detection has not found anything here. Failover between several proxies of one answer: Wine returns only the first |
| A15 | Keyboard operation and accessibility | fc-app | Wine (part); Needs Windows | Delete key in driven run; focus scopes and accessible roles in `ui/*.slint` | Tab order, screen readers, input methods |
| A16 | High DPI and window centring | fc-app | Needs Windows | `app.manifest` declares per monitor awareness | Not observed at any scale factor |
| A17 | A settings window reopened in one process keeps the old edits and saves none (K10) | fc-app | Unit | `session::tests::edits_made_after_the_window_was_closed_once_are_not_saved` | Not confirmed on the original |

## Windows integration and packaging

| ID | Behaviour | Crate | Status | Evidence | Not shown |
|---|---|---|---|---|---|
| W01 | Explorer menu: folders, order, enabled state, icons, settings entry | fc-shell | Golden, Wine | `menu::matches_the_original_extension` and 21 `golden::menu/*` checks against the loaded DLL | Needs Windows: the menu inside Explorer |
| W02 | Menu launch command line and long-selection list file | fc-shell | Golden, Wine | `golden::menu/many-*`, `menu::matches_the_original_extension` (all four list files byte for byte), `taken_list_names_are_skipped`, `unusual_paths_arrive_unchanged` | Needs Windows |
| W03 | Register and unregister the extension; remove legacy .NET values | fc-windows, fc-app | Wine | `shell_extension::tests` including the machine round trip; `wine_test.py` | Needs Windows |
| W04 | `HKCU\Software\FileConverter` (`Path`, `DisplayPresetIcons`) | installer, fc-shell | Wine | `wine_test.py`, `explorer::icons`, `golden::menu/icons-*` | |
| W05 | MSI: files, shortcuts, licence, upgrade from 2.2.0, uninstall, rollback | installer | Wine | `wine_test.py` against a stand-in 2.2.0 | Needs Windows: see "Needs real Windows" in `RELEASE.md`; the published 2.2.0 MSI was not used |
| W06 | No .NET dependency in the shipped product | all | Verified by inspection | 267 PE files in the staged payload: no CLR header, no `mscoree` import; the MSI's only searches and conditions are the Windows build number and downgrade detection | `gsdll64.dll` and `gswin64c.exe` need the Visual C++ runtime, which neither product installs |
| W07 | Licence and attribution notices shipped | installer | Wine, inspection | `licenses\` and `magick\share\licenses\` in the staged payload, checked byte for byte after install | No legal review; corresponding source is not archived |
| W08 | Explorer menu placement on Windows 11 | fc-shell | Needs Windows | same handler type as the original | |
| W09 | Signed binaries and MSI, as 2.2.0 was | release | **Not done** | no certificate here; steps in `RELEASE.md` | |
| W10 | Build instructions work from a clean checkout | tools | Verified on Linux | fresh clone, `tools/build-release.sh`, 5 minutes, no warnings from wixl | `build-release.ps1` on Windows and the MSVC build have not run |
| W11 | Installed `README.md` and `CHANGELOG.md` describe this product | docs | Verified by inspection | 3.0 changelog entry; `README.md` names what 3.0 uses and keeps the 2.x credits | The rest of `README.md` still describes the Visual Studio setup of the 2.x sources |
| W12 | Every shipped library can be loaded | packaging | Verified by inspection (import tables) | `tests/packaging/test_backends.py` on a fresh `fetch-backends.py` output: 265 libraries, every import is shipped, part of Windows, or the Visual C++ runtime (W06). `dot.dll`, `uhdr.dll` (with their `.la` files) and `libPyImath_Python3_14-3_2.dll` are no longer shipped | Needs Windows. Libraries loaded by name at run time are not covered |

## Preserved defects

`DECISIONS.md` lists K1 to K13. K1 and K2 are replayed by the `collision/*`
scenarios, one job at a time and several. Jobs for inputs of the same name in
different folders also share the names of their temporary files (GIF palette,
intermediate PNG), as the source of the original does; this was neither recorded
nor run. K1 was reproduced in a driven run: converting
`a.wav` and `a.flac` to MP3 together leaves neither job's MP3, because the
failing second job deletes the first job's finished file.

## Test defects found

- Fixed: `menu::matches_the_original_extension` required the racy recording
  `menu/many-160`. The oracle now reads the list file in the launched process,
  before the extension deletes it, and `menu.json` was recorded again.
- `tests/oracle/README.md` refers to this file for the differences between
  .NET 8 and .NET Framework 4.8; only the general limit above is known.

## Changes after the run above

The rows C05, C16, A13, A14, W02, W11 and W12 were updated with later runs, all
on Linux with Wine 9, after the image progress, session end, proxy and packaging
changes:

| Run | Result |
|---|---|
| `cargo test --workspace` (Linux) | 161 pass |
| `cargo test --workspace --target x86_64-pc-windows-gnu` (Wine) | 215 pass, 30 ignored by design |
| `-p fc-engine --test windows -- --ignored` (Wine) | 26 of 26 pass |
| `-p fc-windows -p fc-app -- --ignored` (Wine, Xvfb) | 4 of 4 pass |
| `tests/differential/run.sh` | 68 identical, 46 equivalent, 2 intended differences |
| `tools/build-release.sh`, `installer/test/wine_test.py` | 540 files staged; 0 failed checks |
| `cargo fmt --check`, `cargo clippy -D warnings` (Linux and Windows targets) | clean |
| `cargo deny check` (Windows targets), `cargo audit` | ok; one advisory for `zbus`, a Linux-only dependency (`RELEASE.md`, Dependency audit) |

### Cancellation, parallel jobs and colliding names

Later again, on the working tree after `5d6bda0`, all on Linux with Wine 9:

| Run | Result |
|---|---|
| Two recordings of the original, three runs each (the second all at once with `tests/oracle/record_scenarios.sh 3`; in the first, the seven overlapping write scenarios were recorded separately) | the 53 scenarios that do not depend on chance were identical in all six runs; the second recording showed no new outcome for the 13 that do |
| Later recordings: the two CD scheduling scenarios (three runs), the six `ffmpeg-together` ones (three runs on one CPU), `-unpaced-delete` again (12 runs unrestricted, 13 on two CPUs) | `-unpaced-delete` showed a third outcome on two CPUs |
| One more full recording | 104 of its 105 runs gave an outcome already in the file; one `ffmpeg-together-archive` run had the other job win, now added |
| `-p fc-engine --test scenarios -- --ignored` (Wine) | 105 runs compared, 0 differ: once unrestricted and once on one CPU; the 74 `collision/*` runs twice more on one CPU; the 4 `ffmpeg-together-archive` runs again after the outcome was added |
| `cargo test --workspace` (Linux) | 165 pass |
| `cargo test --workspace --target x86_64-pc-windows-gnu` (Wine, Xvfb) | 220 pass, 38 ignored by design; in one earlier run `a_configuration_script_is_obeyed_after_redirections_too` failed with a refused connection to its own local server, and passed on the rerun |
| `-p fc-engine --test windows -- --ignored` (Wine) | 30 of 30 pass, after the fix that releases the output watcher when a conversion panics |
| `tests/differential/run.sh` | 68 identical, 46 equivalent, 2 intended differences |
| `cargo fmt --check`, `cargo clippy -D warnings` (Linux and Windows targets) | clean |

The replay found one difference in the port, now fixed (D13): two image jobs
writing one file at the same time both succeeded, where the original fails the
second. Before the scenarios for that were added, the other 59 all matched.
