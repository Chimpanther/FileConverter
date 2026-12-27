"""Benchmark inputs, generated with the bundled ffmpeg.exe (under Wine), so the
same backend gives the same files on every host. Nothing is downloaded.

    make_inputs(wine, ffmpeg_exe, directory)
"""

import pathlib
import subprocess
import zlib

# name: (ffmpeg input arguments, output arguments)
BITEXACT = ["-fflags", "+bitexact", "-flags:v", "+bitexact", "-flags:a", "+bitexact", "-map_metadata", "-1"]


def win(path):
    return "Z:" + str(path).replace("/", "\\")


def lavfi(graph):
    return ["-f", "lavfi", "-i", graph]


def audio(seconds, seed):
    graph = (
        f"anoisesrc=r=44100:c=pink:seed={seed}:a=0.25:d={seconds}[n];"
        f"sine=f=330:r=44100:d={seconds}[s];[n][s]amix=inputs=2,aformat=channel_layouts=stereo[out0]"
    )
    return lavfi(graph), ["-c:a", "pcm_s16le"]


def still(width, height, seed, extra=()):
    """A fractal with noise: compresses roughly like a photograph."""
    graph = f"mandelbrot=s={width}x{height}:r=1:start_scale=1.5,noise=alls=14:all_seed={seed}:allf=u,format=rgb24"
    return lavfi(graph), ["-frames:v", "1", *extra]


def video(width, height, seconds):
    graph = f"testsrc2=s={width}x{height}:r=30:d={seconds},noise=alls=8:all_seed=7:allf=t"
    sound = f"sine=f=440:r=44100:d={seconds}"
    return (
        lavfi(graph) + lavfi(sound),
        ["-shortest", "-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p",
         "-threads", "1", "-c:a", "aac", "-b:a", "128k"],
    )


def specifications():
    result = {
        "audio-180s.wav": audio(180, 1),
        # Short on purpose: the original never reads FFmpeg's standard output, so
        # in this environment an encode that runs longer than about ten seconds
        # blocks for ever (bench.py, section "longjob").
        "video-720p-5s.mp4": video(1280, 720, 5),
        "video-360p-3s.mp4": video(640, 360, 3),
        "video-360p-1s.mp4": video(640, 360, 1),
        "video-720p-15s.mp4": video(1280, 720, 15),
        "photo-12mp.jpg": still(4000, 3000, 11, ["-q:v", "3"]),
        "photo-12mp.png": still(4000, 3000, 12),
        "photo-2mp.png": still(1920, 1080, 13),
        "icon-1024.png": still(1024, 1024, 14),
        "small.png": still(160, 120, 15),
    }
    for index in range(1, 9):
        result[f"batch-img-{index:02}.jpg"] = still(1920, 1080, 100 + index, ["-q:v", "3"])
    for index in range(1, 9):
        result[f"batch-aud-{index}.wav"] = audio(30, 200 + index)
    for index in range(1, 41):
        result[f"batch-small-{index:02}.png"] = still(160, 120, 300 + index)
    return result


def write_pdf(path, pages):
    """A4 pages with text and vector shapes."""
    objects = [b"<< /Type /Catalog /Pages 2 0 R >>", None,
               b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    kids = []
    for page in range(pages):
        commands = [f"BT /F1 24 Tf 60 780 Td (Benchmark page {page + 1}) Tj ET"]
        for line in range(48):
            commands.append(
                f"BT /F1 10 Tf 60 {750 - line * 11} Td (Line {line + 1}: the quick brown fox "
                f"jumps over the lazy dog 0123456789 on page {page + 1}.) Tj ET")
        for shape in range(120):
            x, y = 60 + (shape * 37) % 470, 40 + (shape * 53) % 170
            r, g, b = (shape % 7) / 7, (shape % 11) / 11, (shape % 5) / 5
            commands.append(f"{r:.3f} {g:.3f} {b:.3f} rg {x} {y} 24 18 re f")
            commands.append(f"{b:.3f} {r:.3f} {g:.3f} RG {x} {y} m {x + 30} {y + 40} "
                            f"{x + 50} {y - 10} {x + 70} {y + 20} c S")
        stream = zlib.compress("\n".join(commands).encode("ascii"), 6)
        page_number = len(objects) + 1
        kids.append(f"{page_number} 0 R")
        objects.append(
            f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {page_number + 1} 0 R "
            f"/Resources << /Font << /F1 3 0 R >> >> >>".encode("ascii"))
        objects.append(b"<< /Length %d /Filter /FlateDecode >>\nstream\n" % len(stream)
                       + stream + b"\nendstream")
    objects[1] = f"<< /Type /Pages /Count {pages} /Kids [{' '.join(kids)}] >>".encode("ascii")

    data = bytearray(b"%PDF-1.4\n")
    offsets = []
    for number, body in enumerate(objects, 1):
        offsets.append(len(data))
        data += b"%d 0 obj\n" % number + body + b"\nendobj\n"
    start = len(data)
    data += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    for offset in offsets:
        data += b"%010d 00000 n \n" % offset
    data += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, start)
    path.write_bytes(data)


def make_inputs(wine, ffmpeg, directory):
    """Creates what is missing in `directory` and returns it."""
    directory = pathlib.Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    for name, (inputs, outputs) in specifications().items():
        target = directory / name
        if target.is_file():
            continue
        partial = directory / ("partial-" + name)
        wine.run([win(ffmpeg), "-hide_banner", "-loglevel", "error", "-y", *inputs,
                  *outputs, *BITEXACT, win(partial)])
        partial.rename(target)
    if not (directory / "doc-3p.pdf").is_file():
        write_pdf(directory / "doc-3p.pdf", pages=3)
    return directory
