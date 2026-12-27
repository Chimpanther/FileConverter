# Rust rewrite: benchmarks

Measured on 2026-12-27, **under Wine 9 on Linux. Nothing here was measured on
Windows**, and no figure should be quoted as a Windows figure. Process
creation, pipes, DLL loading and graphics all behave differently there.

Single jobs, batches, application runs and sizes were measured at commit
`9468ba5`. Start and exit, the long encode and the shell extension were measured
at `dd10fc4`.

"Original" is the unmodified C# conversion code of 2.2.0, compiled into a small
.NET 8 host. It is not the shipped program, which runs on .NET Framework 4.8
with a WPF window. "Port" is the Rust code, release build,
`x86_64-pc-windows-gnu`.

## Summary

Regressions:

- **Image and PDF conversions are slower in the port:** 1.2 to 2.9 times the
  wall time of the original for the jobs that go through ImageMagick (12 MP PNG
  to JPG: 0.99 s against 2.9 s; three PDF pages: 6.9 s against 13.1 s).
- **The port starts `magick.exe` once or more for every image.** The original
  converts in process, 18 ms for a small image once warm against 361 ms in the
  port. A batch of 40 small images takes 1.7 to 4.6 times as long and about nine
  times the CPU.
- Progress reporting still costs: `magick.exe` alone, with its output
  redirected to a file, took about 2.7 s with `-monitor` and 0.95 s without
  (12 MP PNG to JPG, five runs each, not part of `tests/bench/`).
- Leaving the .NET runtime aside, a large image needs more memory in the port
  (about 245 against 164 MiB for 12 MP), and four image jobs at once peaked at
  355 MiB against 218 MiB.
- Installed size grew from 146.8 MiB to 287.5 MiB, the MSI from 57.7 MiB to
  118.9 MiB.

Unchanged or better:

- Audio, video and video-to-GIF jobs, which are FFmpeg's work in both, take the
  same time. Warm, in process, the port takes 0.94 to 1.01 times as long, except
  WAV to FLAC at 1.16 with a wide spread (1.00 in an earlier run).
- Runtime start-up is about 40 ms for the port against about 150 ms for the
  .NET 8 host, and most jobs need 44 to 104 MiB less memory.
- A 15 s video encode finishes in the port (12.4 s). The original code never
  finished it here: it redirects FFmpeg's standard output and does not read it
  (divergence V6 in `DECISIONS.md`).

## Method

Host: 4 virtual processors (Intel Xeon, 2.1 GHz), 16 GB, Linux 6.18, Wine
9.0, Rust 1.100.1, .NET SDK 8.0.134. The benchmark waits for an idle host before
each job.

Both sides run the same spec file: the same inputs, a preset with default
settings, hardware acceleration off. The timed span is from creating the jobs
until the last one has finished. Single jobs call prepare and convert directly;
batches go through the original `ConversionService` and the port's `fc-queue`.
Original and port runs alternate.

| Backend | Original | Port |
|---|---|---|
| FFmpeg 8.0.1 | the same `ffmpeg.exe` (identical to the one in the published MSI) | same |
| Ghostscript | the same DLL and executable (identical DLL in the published MSI) | same |
| ImageMagick | Magick.NET-Q16 14.10.2, in process (native DLL identical to the published MSI's) | `magick.exe` 7.1.2-38 **Q16-HDRI** from MSYS2, a process per step |

So FFmpeg jobs compare the two programs around one codec. Image jobs compare
two products, including two different ImageMagick builds.

Measures, each for the whole process tree (Linux control group):

- **wall**: start of the command to its exit.
- **CPU**: user plus system time of all processes. The wineserver, which does
  work for every one of them, is not included.
- **anon**: peak of anonymous plus shared memory, sampled every millisecond.
  No file cache and nothing counted twice.
- **PSS**: peak sum of proportional set sizes, sampled about every 10 ms.
  Includes mapped program images.

Figures are medians, with minimum and maximum in brackets. Repetitions are
given per table. Jobs that take longer than 8 s or 20 s get fewer. Where a
table says n = 2 or 3, read the spread as indicative.

**Runtime start-up is shown separately** so that it neither hides nor inflates
conversion time. A new process pays for the runtime; the "warm" column (second
and later conversions in one process) pays for none of it, including .NET's JIT
compilation and native library loading. The .NET 8 start-up cost is not that of
.NET Framework 4.8 plus WPF: the shipped original's start-up time is unknown.

### Reproducing

```sh
tools/build-release.sh
tests/bench/run.sh <work dir>
```

Needs root (control groups v1), 64-bit Wine, Xvfb, mingw-w64, the .NET SDK 8,
Python 3 and about 3 GB. A full run takes more than an hour. Inputs are generated with the bundled `ffmpeg.exe`. For the size breakdown
of 2.2.0, first put the published MSI (the URL in `version.xml`; SHA-256
`78bb9755b35a94e59a72f299b6b63b5da472deb5c2b03ce016e5fe9f116a3554`) into the
work directory as `FileConverter-2.2.0.msi`. It is only unpacked, never run.

## Start and exit without a conversion

n = 21 for times, 7 for memory.

| Program | wall ms | CPU ms | anon MiB | PSS MiB |
|---|---:|---:|---:|---:|
| Empty C program (what Wine costs) | 22.6 (21.2-41.5) | 12.8 | 0.47 | 0.88 |
| Original host (.NET 8, self-contained) | 170 (163-191) | 127 | 83.0 | 96.8 |
| Port host (Rust) | 63.3 (47.5-78.7) | 31.4 | 3.98 | 4.38 |

## Single jobs

Inputs: 180 s stereo WAV; 720p H.264/AAC video of 5 s and 360p videos of 3 s
and 1 s; images of 160x120, 1024x1024, 1920x1080 (2 MP) and 4000x3000 (12 MP)
made of a fractal with noise; a three page A4 PDF of text and shapes. The video
inputs are short because of the original's pipe defect.

### Wall time of a new process, ms

This is what one conversion costs from nothing, without any window.

| Job | original | port | port / original | n |
|---|---:|---:|---:|---:|
| WAV 180 s to MP3 | 2635 (2541-2772) | 2381 (2325-2850) | 0.90x | 9 |
| WAV 180 s to FLAC | 2672 (2532-2822) | 2385 (2348-2666) | 0.89x | 9 |
| MP4 720p 5 s to MP4 | 5799 (5517-6030) | 5486 (5312-5650) | 0.95x | 9 |
| MP4 360p 1 s to WebM | 6990 (6769-7308) | 6746 (6574-7095) | 0.97x | 7 |
| MP4 360p 3 s to GIF | 2302 (2252-2363) | 2040 (1996-2087) | 0.89x | 9 |
| PNG 160x120 to JPG | 362 (348-376) | 430 (407-444) | 1.19x | 15 |
| PNG 12 MP to JPG | 993 (986-1011) | 2917 (2876-3014) | 2.94x | 9 |
| JPG 2 MP to PNG | 3798 (3624-3894) | 4395 (4319-4479) | 1.16x | 9 |
| JPG 12 MP to WebP | 1436 (1413-1484) | 3137 (3057-3203) | 2.18x | 9 |
| PNG 2 MP to AVIF | 1184 (1167-1219) | 1429 (1402-1464) | 1.21x | 7 |
| PNG 2 MP to PDF | 866 (845-890) | 1361 (1338-1430) | 1.57x | 9 |
| PNG 2 MP to GIF | 2205 (2117-2239) | 1933 (1887-1968) | 0.88x | 9 |
| PNG 1024x1024 to ICO | 696 (683-722) | 1335 (1305-1365) | 1.92x | 9 |
| PDF 3 pages to PNG | 6946 (6817-7219) | 13102 (12900-13777) | 1.89x | 5 |

### Conversion time inside the process, ms

| Job | original, first | port, first | original, warm | port, warm | warm n |
|---|---:|---:|---:|---:|---:|
| WAV 180 s to MP3 | 2396 | 2290 | 2357 (2295-2510) | 2351 (2282-2437) | 9 |
| WAV 180 s to FLAC | 2432 | 2283 | 2307 (2230-2428) | 2667 (2285-2705) | 9 |
| MP4 720p 5 s to MP4 | 5545 | 5396 | 5152 (4973-5342) | 5197 (5071-5334) | 7 |
| MP4 360p 1 s to WebM | 6760 | 6673 | 6785 (6602-6863) | 6653 (6582-6702) | 5 |
| MP4 360p 3 s to GIF | 2066 | 1966 | 2085 (1969-2172) | 1965 (1938-2033) | 7 |
| PNG 160x120 to JPG | 129 | 360 | 17.7 (17.0-19.6) | 361 (341-363) | 15 |
| PNG 12 MP to JPG | 751 | 2833 | 633 (614-641) | 2828 (2810-2858) | 7 |
| JPG 2 MP to PNG | 3572 | 4317 | 3502 (3414-3628) | 4466 (4351-4803) | 7 |
| JPG 12 MP to WebP | 1203 | 3067 | 1092 (1072-1144) | 3090 (2960-3130) | 7 |
| PNG 2 MP to AVIF | 944 | 1355 | 862 (837-907) | 1346 (1310-1358) | 5 |
| PNG 2 MP to PDF | 631 | 1284 | 513 (510-521) | 1303 (1242-1347) | 7 |
| PNG 2 MP to GIF | 1975 | 1859 | 1839 (1836-1880) | 1859 (1809-1883) | 7 |
| PNG 1024x1024 to ICO | 464 | 1268 | 330 (323-337) | 1264 (1253-1272) | 7 |
| PDF 3 pages to PNG | 6717 | 13019 | 6481 (6475-6569) | 13102 (13049-13333) | 3 |

"first" is the first conversion of a new process, "warm" a later one.

### CPU time, peak memory and output size

Medians. Memory is from fewer runs for slow jobs; the spread was under 5 %.

| Job | CPU ms orig. | CPU ms port | anon MiB orig. | anon MiB port | PSS MiB orig. | PSS MiB port |
|---|---:|---:|---:|---:|---:|---:|
| WAV 180 s to MP3 | 2749 | 2502 | 199 | 118 | 226 | 126 |
| WAV 180 s to FLAC | 2781 | 2476 | 205 | 124 | 232 | 132 |
| MP4 720p 5 s to MP4 | 19917 | 19466 | 493 | 412 | 520 | 420 |
| MP4 360p 1 s to WebM | 12356 | 12071 | 280 | 198 | 306 | 206 |
| MP4 360p 3 s to GIF | 3140 | 2818 | 261 | 175 | 288 | 181 |
| PNG 160x120 to JPG | 277 | 288 | 109 | 40.2 | 133 | 46.8 |
| PNG 12 MP to JPG | 914 | 2097 | 247 | 249 | 271 | 255 |
| JPG 2 MP to PNG | 3741 | 4029 | 134 | 90.1 | 158 | 96.6 |
| JPG 12 MP to WebP | 1355 | 2396 | 251 | 251 | 275 | 257 |
| PNG 2 MP to AVIF | 2251 | 1531 | 168 | 169 | 192 | 175 |
| PNG 2 MP to PDF | 785 | 1016 | 132 | 76.4 | 156 | 82.7 |
| PNG 2 MP to GIF | 2201 | 1873 | 270 | 183 | 296 | 190 |
| PNG 1024x1024 to ICO | 591 | 987 | 230 | 126 | 259 | 132 |
| PDF 3 pages to PNG | 6802 | 10942 | 260 | 190 | 288 | 201 |

Outputs had the same size in bytes on both sides for every job except AVIF
(original 111046, port 104880: different encoder libraries). Equal size is not
a comparison of content; that is the media differential's job.

The memory advantage of the port is mostly the missing .NET runtime. After
subtracting the start-and-exit figures (83 and 4 MiB of anon), the 12 MP JPG
job needs about 164 MiB in the original and 245 MiB in the port. That fits the
HDRI build, whose pixels take twice the space; the cause was not isolated.

## Batches

Queue time and CPU time in seconds.

| Batch | at a time | original | port | port / original | CPU orig. | CPU port | n |
|---|---:|---:|---:|---:|---:|---:|---:|
| 8 JPG 1920x1080 to PNG | 1 | 28.4 (28.0-28.7) | 35.2 (34.9-35.5) | 1.24x | 28.4 | 32.7 | 3 |
| 8 JPG 1920x1080 to PNG | 2 | 14.6 (14.4-15.2) | 18.1 (17.3-18.4) | 1.23x | 28.9 | 33.1 | 5 |
| 8 JPG 1920x1080 to PNG | 4 | 7.75 (7.67-8.46) | 10.7 (10.6-11.4) | 1.38x | 29.6 | 33.3 | 5 |
| 40 PNG 160x120 to JPG | 1 | 3.06 (3.01-3.07) | 14.2 (14.0-14.3) | 4.63x | 1.07 | 10.2 | 5 |
| 40 PNG 160x120 to JPG | 2 | 3.01 (3.01-3.02) | 6.99 (6.92-7.16) | 2.32x | 1.07 | 9.25 | 5 |
| 40 PNG 160x120 to JPG | 4 | 3.02 (3.02-3.03) | 5.08 (4.92-5.23) | 1.68x | 1.09 | 9.51 | 5 |
| 8 WAV 30 s to MP3 | 1 | 5.06 (4.91-5.11) | 4.61 (4.50-4.83) | 0.91x | 5.38 | 4.83 | 5 |
| 8 WAV 30 s to MP3 | 2 | 2.82 (2.74-2.86) | 2.63 (2.55-3.01) | 0.93x | 5.29 | 4.86 | 5 |
| 8 WAV 30 s to MP3 | 4 | 2.06 (1.96-2.09) | 1.87 (1.74-2.12) | 0.91x | 5.14 | 4.68 | 5 |

Two at a time is the value in the shipped settings. The original's 3 s for 40
small images is mostly its own queue, which pauses after each start.

Peak memory, MiB:

| Batch | at a time | anon orig. | anon port | PSS orig. | PSS port |
|---|---:|---:|---:|---:|---:|
| 8 JPG 1920x1080 to PNG | 1 / 2 / 4 | 141 / 167 / 218 | 93 / 180 / 355 | 166 / 192 / 243 | 99.8 / 188 / 365 |
| 40 PNG 160x120 to JPG | 1 / 2 / 4 | 120 / 120 / 120 | 44 / 80.7 / 153 | 147 / 147 / 147 | 50.1 / 89.0 / 163 |
| 8 WAV 30 s to MP3 | 1 / 2 / 4 | 207 / 322 / 551 | 121 / 236 / 465 | 236 / 353 / 585 | 129 / 246 / 478 |

n = 3, except 8 JPG at 1 at a time, which is a single run.

## The cost of `magick -monitor`

The engine passes `-monitor` to `magick.exe` to get progress. Until commit
`c2482e4` it read those lines from a pipe, and that made image conversions up to
29 times slower than the original. The progress text is written in very small
pieces: a Rust program reading the pipe got about two bytes per read, about 210
bytes of text per image row. Each piece is expensive on a Windows pipe under
Wine.

`magick.exe` alone, run that way (n = 5):

| Conversion | with `-monitor` ms | without ms | bytes written | reads needed |
|---|---:|---:|---:|---:|
| PNG 160x120 to JPG | 1098 (1097-1109) | 211 (203-217) | 24026 | 12230 |
| PNG 2 MP to JPG | 8471 (8455-8802) | 353 (337-378) | 224586 | 114212 |
| PNG 12 MP to JPG | 23933 (23805-24132) | 934 (928-964) | 630786 | 319959 |

The engine now has the output written to a temporary file and reads it while
`magick.exe` runs, so the progress bar is kept. Wall time, ms:

| Job | port, pipe (`dd10fc4`) | port, file (`9468ba5`) | original |
|---|---:|---:|---:|
| PNG 160x120 to JPG | 1279 | 430 | 362 |
| PNG 12 MP to JPG | 26761 | 2917 | 993 |
| JPG 12 MP to WebP | 27735 | 3137 | 1436 |
| PNG 2 MP to PDF | 10089 | 1361 | 866 |
| PDF 3 pages to PNG | 65414 | 13102 | 6946 |
| 8 JPG to PNG, 2 at a time | 72100 | 18100 | 14600 |
| 40 small PNG to JPG, 2 at a time | 38100 | 6990 | 3010 |

What these writes cost on Windows is not known, so both columns of the port
have to be measured there.

## A long encode

720p, 15 s, to MP4, limit 120 s, three runs each.

| original | port |
|---|---|
| not finished, three times | 12.5 s, 12.4 s, 12.3 s |

The original sets `RedirectStandardOutput` and passes `-progress pipe:1`, but
reads only standard error. Here FFmpeg blocks once the unread pipe is full,
which happens after roughly ten seconds of encoding (in trial runs 10 s
finished and 12 s did not). This was observed with the
original's code on .NET 8 under Wine. Whether the shipped program hangs the
same way on Windows was not tested.

## Port only

The original program cannot run here, so these have no comparison.

### The application

| Run | wall ms | peak RSS of the largest process MiB | tree anon MiB | tree PSS MiB | n |
|---|---:|---:|---:|---:|---:|
| `FileConverter.exe --version` | 135 (126-149) | 48.1 | 24.9 | 33.1 | 31 |
| Empty C program, for scale | 25.3 (24.0-53.4) | 17.9 | 1.04 | 0.90 | 31 |
| Start to exit, one 160x120 PNG to JPG | 625 (623-648) | 182 | 130 | 203 | 9 |
| Start to exit, one 30 s WAV to MP3 | 867 (837-883) | 181 | 207 | 281 | 9 |

The "start to exit" runs use "exit when finished" with no delay.

Conversion window, from starting the process:

| Run | window mapped ms | first painted ms | n |
|---|---:|---:|---:|
| with a WAV to MP3 job | 396 (387-411) | 405 (391-425) | 15 |
| with a PNG to JPG job | 416 (409-437) | 427 (414-442) | 5 |

A run at `dd10fc4` painted after 339 and 365 ms.

A window left open after its job holds 92 MiB of anonymous memory (PSS
161 MiB). The window draws with OpenGL, which here is Mesa's software renderer
with LLVM inside the process. On Windows the graphics driver takes its place,
so neither memory nor start time carries over.

Xvfb has no window manager, and Wine then waits two seconds for one each time a
window closes. The benchmark turns Wine's window management off to leave that
out.

### Shell extension

The DLL is loaded into a test host that does what Explorer does, with the 76
default presets in the user settings. n = 15 processes.

| Selection | load DLL ms | first `Initialize` ms | first `QueryContextMenu` ms | first menu, total ms | later menus ms | command ids |
|---|---:|---:|---:|---:|---:|---:|
| one JPG file | 4.01 (3.57-4.51) | 1.65 | 2.76 | 8.36 (7.42-9.04) | 3.80 (3.73-3.84) | 27 |
| one file of each category | 4.08 (3.78-4.40) | 1.67 | 2.91 | 8.72 (8.26-9.49) | 3.96 (3.91-4.04) | 86 |

"later menus" is `Initialize` plus `QueryContextMenu` for a new handler object
in the same process. The host's working set grows by 3.1 MiB (private bytes
2.6 MiB) from before the load to after the first menu, as Wine reports them.

## Sizes

| File | Bytes | MiB |
|---|---:|---:|
| `FileConverter.exe` | 19205632 | 18.3 |
| `FileConverterExtension.dll` | 1857024 | 1.8 |
| `FileConverter-3.0.0-x64-setup.msi` | 124687872 | 118.9 |
| published 2.2.0 MSI, for comparison | 60522496 | 57.7 |

`FileConverter.exe` is 11.6 MiB of code and 5.7 MiB of read-only data. The
2.2.0 executable is 1.9 MiB, but it relies on .NET Framework and WPF from
Windows.

### Installed tree

| Part | 2.2.0 files | 2.2.0 MiB | 3.0.0 files | 3.0.0 MiB |
|---|---:|---:|---:|---:|
| ImageMagick | 3 | 24.46 | 515 | 146.82 |
| FFmpeg | 1 | 94.67 | 1 | 94.67 |
| Ghostscript | 2 | 23.56 | 2 | 23.56 |
| Program and extension | 2 | 2.17 | 2 | 20.09 |
| .NET libraries and configuration | 17 | 1.36 | | |
| Translations | 28 | 0.48 | | |
| Licence texts | | | 16 | 2.20 |
| Settings, readme, change log, licence | 4 | 0.15 | 4 | 0.15 |
| Total | 57 | 146.84 | 540 | 287.48 |

The 2.2.0 columns come from unpacking the published MSI.

### Why the MSI is 61.2 MiB larger

The published MSI's cabinet is compressed with LZX. wixl writes MSZIP, and
compresses each 32 KiB block on its own. Compressing the unpacked 2.2.0 files
the way wixl does gives 62.4 MiB against the 53.0 MiB it ships as. The same
method applied to the 3.0.0 files gives 116.92 MiB, and wixl's real cabinet is
116.91 MiB.

| Cause | MiB |
|---|---:|
| ImageMagick tool and libraries in place of Magick.NET | +45.4 |
| Rust program and extension in place of the .NET assemblies of the same names | +9.4 |
| Licence texts added, .NET libraries and translations gone | -0.3 |
| MSZIP instead of LZX (measured on the 2.2.0 content) | +9.5 |
| MSI data outside the cabinet (icons, signature, tables) | -2.8 |
| Total | +61.2 |

A better compressor would help 3.0.0 by more than 9.5 MiB, since there is more
to compress. No LZX compressor was at hand; scaling an LZMA result by the
2.2.0 ratio suggests a cabinet of roughly 90 MiB, which is an estimate only.

### What `magick.exe` and its modules import

From the import tables (`objdump -p`), following them through the bundled DLLs.
`magick\` holds 515 files, 146.8 MiB, of which 262 are executables.

| Set | Files | MiB |
|---|---:|---:|
| `magick.exe` and everything it imports, directly or indirectly | 29 | 20.5 |
| The 138 coder modules and 1 filter module, with what only they import | 192 | 96.3 |
| DLLs imported by none of these | 41 | 28.4 |

The largest parts:

- The `heic` coder (HEIC and AVIF) alone needs 55.2 MiB, mainly x265, aom and
  SVT-AV1. `svg` alone needs 11.0 MiB and `jxl` 6.3 MiB.
- Imported by nothing: `libhwy_contrib.dll` (6.0 MiB), `libfftw3f-3.dll` (4.3),
  `SDL3.dll` (3.9), `libharfbuzz-subset-0.dll` (2.7), `libflif_dec.dll` (1.9),
  `libturbojpeg.dll` (1.3), `libraw-25.dll` (1.2) and 34 smaller ones.
  `tests/bench/sizes.py` lists them all.

Compressed with MSZIP those 41 files are 11.6 MiB of the MSI. An import table
does not show libraries loaded by name at run time, and no file was removed to
test it. Treat the list as candidates, not as safe to delete.

## Not measured

- Anything on Windows, including what `-monitor` and process start cost there,
  and Defender's effect on a tree of 262 executables.
- The shipped .NET Framework program: start-up, window, memory, shell
  extension.
- Office documents, audio CDs, hardware encoders.
- Cold disk cache: files were cached for every timed run.
- Slint's software renderer. Forcing it with `SLINT_BACKEND=winit-software` made
  the application panic at start in this Wine prefix, in the font lookup of
  `i-slint-renderer-software` 1.19.1. Check on a Windows machine without a GPU.
- Memory figures under Wine include DLLs that Wine copies into private memory
  where Windows would share them.
