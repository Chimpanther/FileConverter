# Rust rewrite: benchmarks

Measured on 2026-12-27 at commit `dd10fc4`, **under Wine 9 on Linux. Nothing
here was measured on Windows**, and no figure should be quoted as a Windows
figure. Process creation, pipes, DLL loading and graphics all behave
differently there.

"Original" is the unmodified C# conversion code of 2.2.0, compiled into a small
.NET 8 host. It is not the shipped program, which runs on .NET Framework 4.8
with a WPF window. "Port" is the Rust code, release build,
`x86_64-pc-windows-gnu`.

**The image figures below predate a fix.** The engine now collects the
`magick -monitor` output through a file instead of a pipe (commit `c2482e4`).
A spot check under Wine gave 2.7 s for 12 MP PNG to JPG (26.8 s below) and
0.39 s for the small image (1.28 s below). The image tables are being measured
again.

## Summary

Regressions:

- **Image and PDF conversions are much slower in the port:** 3.6 to 29 times
  the wall time of the original for the image jobs below that go through
  ImageMagick (12 MP PNG to JPG: 0.92 s against 26.8 s; three PDF pages: 6.5 s
  against 65 s). Image batches are 3.8 to 16 times slower and use more CPU.
- **Most of that is the `-monitor` option** the engine passes to `magick.exe`
  to get progress. Its progress text arrives on the pipe about two bytes at a
  time, which is very expensive under Wine. The same `magick` command
  takes 23.9 s with `-monitor` and 0.93 s without (12 MP PNG to JPG). How much
  it costs on Windows is unknown and must be measured before release.
- Starting `magick.exe` once or more per image costs about 0.2 s under Wine
  even without `-monitor`. The original converts in process (16 ms for a small
  image once warm).
- Leaving the .NET runtime aside, a large image needs more memory in the port
  (about 245 against 164 MiB for 12 MP), and four image jobs at once peaked at
  355 MiB against 218 MiB.
- Installed size grew from 146.8 MiB to 312.2 MiB, the MSI from 57.7 MiB to
  123.3 MiB.

Unchanged or better:

- Audio, video and video-to-GIF jobs, which are FFmpeg's work in both, take the
  same time (in-process 0.97 to 1.01 times the original).
- Runtime start-up is about 40 ms for the port against about 150 ms for the
  .NET 8 host, and audio, GIF, ICO, PDF-output and small-image jobs need 40 to
  105 MiB less memory.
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
Python 3 and about 3 GB. It takes about two hours, mostly the port's image
jobs. Inputs are generated with the bundled `ffmpeg.exe`. For the size breakdown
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
| WAV 180 s to MP3 | 2506 (2453-2598) | 2317 (2259-2401) | 0.92x | 9 |
| WAV 180 s to FLAC | 2423 (2343-2453) | 2245 (2206-2256) | 0.93x | 9 |
| MP4 720p 5 s to MP4 | 5203 (5147-5314) | 5002 (4838-5076) | 0.96x | 9 |
| MP4 360p 1 s to WebM | 6595 (6488-6730) | 6332 (6233-6421) | 0.96x | 7 |
| MP4 360p 3 s to GIF | 2112 (2068-2170) | 1852 (1810-1896) | 0.88x | 9 |
| PNG 160x120 to JPG | 321 (315-334) | 1279 (1250-1314) | **3.98x** | 15 |
| PNG 12 MP to JPG | 923 (904-930) | 26761 (26446-27617) | **29.0x** | 3 |
| JPG 2 MP to PNG | 3678 (3595-3722) | 13306 (13118-13328) | **3.62x** | 5 |
| JPG 12 MP to WebP | 1354 (1334-1357) | 27735 (27571-28044) | **20.5x** | 3 |
| PNG 2 MP to AVIF | 1093 (1088-1124) | 10058 (9896-10116) | **9.20x** | 5 |
| PNG 2 MP to PDF | 814 (785-844) | 10089 (10021-10155) | **12.4x** | 5 |
| PNG 2 MP to GIF | 2054 (2018-2116) | 1831 (1801-1892) | 0.89x | 9 |
| PNG 1024x1024 to ICO | 647 (629-661) | 7209 (7110-7275) | **11.1x** | 9 |
| PDF 3 pages to PNG | 6480 (6469-6549) | 65414 (63818-65428) | **10.1x** | 3 |

### Conversion time inside the process, ms

| Job | original, first | port, first | original, warm | port, warm | warm n |
|---|---:|---:|---:|---:|---:|
| WAV 180 s to MP3 | 2281 | 2229 | 2190 (2153-2229) | 2171 (2139-2189) | 9 |
| WAV 180 s to FLAC | 2195 | 2152 | 2151 (2103-2179) | 2154 (2132-2170) | 9 |
| MP4 720p 5 s to MP4 | 4981 | 4894 | 4885 (4836-4988) | 4946 (4931-5033) | 7 |
| MP4 360p 1 s to WebM | 6378 | 6261 | 6326 (6275-6465) | 6359 (6297-6398) | 5 |
| MP4 360p 3 s to GIF | 1892 | 1783 | 1794 (1775-1839) | 1748 (1717-1777) | 7 |
| PNG 160x120 to JPG | 115 | 1209 | 16.2 (15.5-18.5) | 1211 (1193-1225) | 15 |
| PNG 12 MP to JPG | 697 | 26678 | 598 (594-602) | 27073 (26780-27366) | 2 |
| JPG 2 MP to PNG | 3469 | 13228 | 3357 (3317-3395) | 13342 (13029-13391) | 3 |
| JPG 12 MP to WebP | 1130 | 27655 | 1020 (1019-1022) | 28080 (27958-28203) | 2 |
| PNG 2 MP to AVIF | 882 | 9992 | 781 (772-787) | 9831 (9760-9927) | 3 |
| PNG 2 MP to PDF | 594 | 10015 | 499 (497-508) | 10039 (9847-10077) | 3 |
| PNG 2 MP to GIF | 1844 | 1757 | 1794 (1790-1802) | 1753 (1715-1765) | 7 |
| PNG 1024x1024 to ICO | 432 | 7136 | 300 (289-316) | 6678 (6599-6739) | 7 |
| PDF 3 pages to PNG | 6266 | 65345 | 6026 (5990-6061) | 63757 (63562-63951) | 2 |

"first" is the first conversion of a new process, "warm" a later one.

### CPU time, peak memory and output size

Memory is from 5 runs (3 or 1 for slow jobs); the spread was under 5 %.

| Job | CPU ms orig. | CPU ms port | anon MiB orig. | anon MiB port | PSS MiB orig. | PSS MiB port |
|---|---:|---:|---:|---:|---:|---:|
| WAV 180 s to MP3 | 2601 | 2415 | 199 | 118 | 225 | 125 |
| WAV 180 s to FLAC | 2503 | 2329 | 205 | 124 | 232 | 132 |
| MP4 720p 5 s to MP4 | 17931 | 17762 | 493 | 412 | 520 | 420 |
| MP4 360p 1 s to WebM | 11647 | 11349 | 279 | 197 | 305 | 204 |
| MP4 360p 3 s to GIF | 2922 | 2611 | 260 | 175 | 287 | 181 |
| PNG 160x120 to JPG | 250 | 658 | 109 | 40 | 133 | 47 |
| PNG 12 MP to JPG | 848 | 12934 | 247 | 249 | 271 | 255 |
| JPG 2 MP to PNG | 3624 | 7996 | 134 | 90 | 157 | 96 |
| JPG 12 MP to WebP | 1280 | 13206 | 250 | 251 | 274 | 257 |
| PNG 2 MP to AVIF | 2106 | 5297 | 168 | 169 | 192 | 175 |
| PNG 2 MP to PDF | 743 | 4904 | 132 | 76 | 155 | 83 |
| PNG 2 MP to GIF | 2056 | 1759 | 270 | 184 | 296 | 189 |
| PNG 1024x1024 to ICO | 548 | 3571 | 230 | 125 | 256 | 129 |
| PDF 3 pages to PNG | 6348 | 34201 | 260 | 190 | 287 | 200 |

Outputs had the same size in bytes on both sides for every job except AVIF
(original 111046, port 104880: different encoder libraries). Equal size is not
a comparison of content; that is the media differential's job.

The memory advantage of the port is mostly the missing .NET runtime. After
subtracting the start-and-exit figures (83 and 4 MiB of anon), the 12 MP JPG
job needs about 164 MiB in the original and 245 MiB in the port. That fits the
HDRI build, whose pixels take twice the space; the cause was not isolated.

## Batches

Queue time in seconds. n = 5 for audio, 3 for images.

| Batch | at a time | original | port | port / original | CPU orig. | CPU port |
|---|---:|---:|---:|---:|---:|---:|
| 8 JPG 1920x1080 to PNG | 1 | 26.0 (25.6-26.0) | 98.6 (98.0-100) | **3.8x** | 25.9 | 59.7 |
| | 2 | 13.1 (13.1-13.2) | 72.1 (71.7-72.4) | **5.5x** | 26.0 | 64.7 |
| | 4 | 6.72 (6.67-6.76) | 53.6 (53.4-54.3) | **8.0x** | 25.6 | 71.0 |
| 40 PNG 160x120 to JPG | 1 | 2.99 (2.98-2.99) | 48.4 (48.1-48.5) | **16x** | 0.91 | 24.7 |
| | 2 | 2.99 (2.99-3.00) | 38.1 (37.9-38.5) | **13x** | 0.92 | 26.1 |
| | 4 | 2.99 (2.99-3.00) | 28.9 (28.6-29.2) | **9.6x** | 0.93 | 30.2 |
| 8 WAV 30 s to MP3 | 1 | 4.24 (4.23-4.24) | 3.95 (3.87-3.99) | 0.93x | 4.50 | 4.10 |
| | 2 | 2.38 (2.37-2.48) | 2.23 (2.19-2.24) | 0.94x | 4.51 | 4.15 |
| | 4 | 1.76 (1.68-1.83) | 1.66 (1.59-1.70) | 0.94x | 4.42 | 4.07 |

Two at a time is the value in the shipped settings. The original's image batch
scales almost linearly; the port's does not, probably because every progress
write passes through the single wineserver process (not isolated). The
original's 3 s for 40 small images is mostly its own queue, which pauses after
each start.

Peak memory, MiB (audio 3 runs, images 1 run):

| Batch | at a time | anon orig. | anon port | PSS orig. | PSS port |
|---|---:|---:|---:|---:|---:|
| 8 JPG to PNG | 1 / 2 / 4 | 141 / 167 / 218 | 93 / 180 / 355 | 166 / 192 / 243 | 100 / 188 / 365 |
| 40 PNG to JPG | 1 / 2 / 4 | 120 / 120 / 120 | 44 / 81 / 155 | 147 / 147 / 147 | 50 / 89 / 165 |
| 8 WAV to MP3 | 1 / 2 / 4 | 207 / 322 / 551 | 121 / 236 / 465 | 235 / 352 / 584 | 129 / 246 / 478 |

## The cost of `magick -monitor`

The engine always passes `-monitor` (`crates/fc-engine/src/magick.rs`,
`Magick::convert`) and reads the progress lines from `magick.exe`'s standard
error. Here `magick.exe` alone is run the same way, with a Rust program reading
the pipe, with and without the option. n = 5.

| Conversion | with `-monitor` ms | without ms | bytes written | reads needed |
|---|---:|---:|---:|---:|
| PNG 160x120 to JPG | 1098 (1097-1109) | 211 (203-217) | 24026 | 12230 |
| PNG 2 MP to JPG | 8471 (8455-8802) | 353 (337-378) | 224586 | 114212 |
| PNG 12 MP to JPG | 23933 (23805-24132) | 934 (928-964) | 630786 | 319959 |

Each read returns about two bytes, so the text is written in very small pieces.
The amount of text grows with the image height (about 210 bytes per row here),
and the extra time is about 36 microseconds per byte. Windows pipes are cheaper
than Wine's, but the writes are the same, so measure this on Windows first. The engine was not changed for this report.
Possible remedies, none tried: drop `-monitor` and report progress per step,
or obtain progress in a way that does not write a line per image row.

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
| `FileConverter.exe --version` | 117 (109-135) | 46.7 | 24.9 | 32.1 | 31 |
| Empty C program, for scale | 20.5 (18.8-44.7) | 20.2 | 0.75 | 0.89 | 31 |
| Start to exit, one 160x120 PNG to JPG | 1631 (1615-1653) | 181 | 130 | 203 | 9 |
| Start to exit, one 30 s WAV to MP3 | 748 (731-761) | 179 | 208 | 281 | 9 |

The "start to exit" runs use "exit when finished" with no delay.

Conversion window, from starting the process:

| Run | window mapped ms | first painted ms | n |
|---|---:|---:|---:|
| with a WAV to MP3 job | 333 (320-365) | 339 (329-376) | 15 |
| with a PNG to JPG job | 355 (346-361) | 365 (357-372) | 5 |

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
| `FileConverter.exe` | 19175936 | 18.3 |
| `FileConverterExtension.dll` | 1854976 | 1.8 |
| `FileConverter-3.0.0-x64-setup.msi` | 129313792 | 123.3 |
| published 2.2.0 MSI, for comparison | 60522496 | 57.7 |

`FileConverter.exe` is 11.6 MiB of code and 5.7 MiB of read-only data. The
2.2.0 executable is 1.9 MiB, but it relies on .NET Framework and WPF from
Windows.

### Installed tree

| Part | 2.2.0 files | 2.2.0 MiB | 3.0.0 files | 3.0.0 MiB |
|---|---:|---:|---:|---:|
| ImageMagick | 3 | 24.46 | 520 | 171.59 |
| FFmpeg | 1 | 94.67 | 1 | 94.67 |
| Ghostscript | 2 | 23.56 | 2 | 23.56 |
| Program and extension | 2 | 2.17 | 2 | 20.06 |
| .NET libraries and configuration | 17 | 1.36 | | |
| Translations | 28 | 0.48 | | |
| Licence texts | | | 16 | 2.20 |
| Settings, readme, change log, licence | 4 | 0.15 | 4 | 0.15 |
| Total | 57 | 146.84 | 545 | 312.21 |

### Why the MSI is 65.6 MiB larger

The published MSI's cabinet is compressed with LZX. wixl writes MSZIP, and
compresses each 32 KiB block on its own. Compressing the unpacked 2.2.0 files
the way wixl does gives 62.4 MiB against the 53.0 MiB it ships as. The same
method applied to the 3.0.0 files gives 121.30 MiB, and wixl's real cabinet is
121.28 MiB.

| Cause | MiB |
|---|---:|
| ImageMagick tool and libraries in place of Magick.NET | +49.7 |
| Rust program and extension in place of the .NET assemblies of the same names | +9.4 |
| Licence texts added, .NET libraries and translations gone | -0.3 |
| MSZIP instead of LZX (measured on the 2.2.0 content) | +9.5 |
| MSI data outside the cabinet (icons, signature, tables) | -2.7 |
| Total | +65.6 |

A better compressor would help 3.0.0 by more than 9.5 MiB, since there is more
to compress. No LZX compressor was at hand; scaling an LZMA result by the
2.2.0 ratio suggests a cabinet of roughly 93 MiB, which is an estimate only.

### What `magick.exe` and its modules import

From the import tables (`objdump -p`), following them through the bundled DLLs.
`magick\` holds 520 files, 171.6 MiB, of which 265 are executables.

| Set | Files | MiB |
|---|---:|---:|
| `magick.exe` and everything it imports, directly or indirectly | 29 | 20.5 |
| The 140 coder modules and 1 filter module, with what only they import | 194 | 96.4 |
| DLLs imported by none of these | 42 | 53.1 |

The largest parts:

- The `heic` coder (HEIC and AVIF) alone needs 55.2 MiB, mainly x265, aom and
  SVT-AV1. `svg` alone needs 11.0 MiB and `jxl` 6.3 MiB.
- Imported by nothing: `libPyImath_Python3_14-3_2.dll` (24.7 MiB, a Python
  binding), `libhwy_contrib.dll` (6.0), `libfftw3f-3.dll` (4.3), `SDL3.dll`
  (3.9), `libharfbuzz-subset-0.dll` (2.7), `libflif_dec.dll` (1.9),
  `libturbojpeg.dll` (1.3), `libraw-25.dll` (1.2) and 34 smaller ones.
  `tests/bench/sizes.py` lists them all.

Compressed with MSZIP those 42 files are 15.9 MiB of the MSI. An import table
does not show libraries loaded by name at run time, and no file was removed to
test it. Treat the list as candidates, not as safe to delete. Packaging was not
changed for these measurements. `libPyImath_Python3_14-3_2.dll`, which cannot be
loaded, was removed from the package afterwards, as were the `dot` and `uhdr`
coders; the sizes here include them.

## Not measured

- Anything on Windows, including what `-monitor` and process start cost there,
  and Defender's effect on a tree of 265 executables.
- The shipped .NET Framework program: start-up, window, memory, shell
  extension.
- Office documents, audio CDs, hardware encoders.
- Cold disk cache: files were cached for every timed run.
- Slint's software renderer. Forcing it with `SLINT_BACKEND=winit-software` made
  the application panic at start in this Wine prefix, in the font lookup of
  `i-slint-renderer-software` 1.19.1. Check on a Windows machine without a GPU.
- Memory figures under Wine include DLLs that Wine copies into private memory
  where Windows would share them.
