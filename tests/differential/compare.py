#!/usr/bin/env python3
"""Compare the port's run results with the original's (see run.sh).

usage: compare.py <port work dir> <original outputs> <filter or ""> <cases.json>...

Per case: job class, states, output paths, errors, the resulting file list and
timestamp copying against the golden file; then every produced file against the
original's by decoded properties and content. Verdicts:

  identical   job results equal and every produced file byte-identical
  equivalent  job results equal and media equal within the tolerances below
  different   anything else, with the reason

Exit status 1 when a case is different for a reason not listed in EXPECTED.
"""

import hashlib
import io
import json
import pathlib
import re
import struct
import subprocess
import sys
import tempfile

import numpy
from PIL import Image

# Lowest peak signal-to-noise ratio accepted between decoded content, in dB.
MINIMUM_PSNR = 40.0
# Largest accepted difference of durations, in seconds.
DURATION_TOLERANCE = 0.05

# Cases whose difference from the original is intended, with the reason.
EXPECTED = {
    "run/subfolder": "the oracle itself crashed (NullReferenceException reading "
    "the output of the failed job); the port fails the job",
    "run/no-extension-input": "V1: the original crashes; the port fails the job",
}


def normalise_error(text, root):
    text = text.replace(root, "%ROOT%").replace("C:\\users\\root\\Temp\\oracle\\run", "%ROOT%")
    text = re.sub(r" @ [0-9a-f]{16}\]", " @ X]", text)
    # Which internal function and line raised it depends on the ImageMagick
    # version; a failed write names no source position in the port.
    text = re.sub(r"(WriteBlob Failed `[^']*').*", r"\1", text, flags=re.S)
    return re.sub(r"(@ (?:error|fatal)/[^/]+)/\w+/\d+", r"\1", text)


def delegate_error(text):
    """The Ghostscript diagnosis inside an ImageMagick delegate message."""
    match = re.search(r"Postscript delegate failed.*?(Unrecoverable error: [^\n]*)", text, re.S)
    return match and match.group(1)


def compare_jobs(expected, actual, root):
    """Differences (fatal) and notes (equivalent but worded differently)."""
    differences, notes = [], []
    if len(expected) != len(actual):
        return [f"{len(actual)} jobs instead of {len(expected)}"], notes
    for index, (want, got) in enumerate(zip(expected, actual)):
        for key in ("job", "prepared", "state", "output"):
            if want[key] != got[key]:
                differences.append(f"job {index} {key}: {got[key]!r} instead of {want[key]!r}")
        if abs(want["progress"] - got["progress"]) > 1e-6:
            differences.append(f"job {index} progress: {got['progress']} instead of {want['progress']}")
        want_error = normalise_error(want["error"], root)
        got_error = normalise_error(got["error"], root)
        if want_error == got_error:
            continue
        if delegate_error(want_error) and delegate_error(want_error) == delegate_error(got_error):
            notes.append(f"job {index}: same Ghostscript error, different delegate command line")
        else:
            differences.append(f"job {index} error: {got_error!r} instead of {want_error!r}")
    return differences, notes


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def psnr(one, two, peak=255.0):
    error = numpy.mean((one.astype(numpy.float64) - two.astype(numpy.float64)) ** 2)
    return float("inf") if error == 0 else float(10 * numpy.log10(peak * peak / error))


def image_frames(path):
    """Container properties and the decoded frames as RGBA arrays."""
    data = path.read_bytes()
    properties, frames = {}, []
    with Image.open(io.BytesIO(data)) as image:
        properties["format"] = image.format
        if image.format == "ICO":
            sizes = sorted(image.ico.sizes())
            properties["sizes"] = sizes
            for size in sizes:
                frames.append(numpy.asarray(image.ico.getimage(size).convert("RGBA")))
        else:
            for index in range(getattr(image, "n_frames", 1)):
                image.seek(index)
                frames.append(numpy.asarray(image.convert("RGBA")))
                if image.format == "GIF":
                    properties.setdefault("delays", []).append(image.info.get("duration"))
        properties["resolution"] = [image.info.get(key) for key in ("dpi", "jfif_unit", "jfif_density", "aspect")]
        properties["frames"] = len(frames)
        properties["dimensions"] = [frame.shape[1::-1] for frame in frames]
        if image.format == "PNG":
            depth, colour = struct.unpack(">BB", data[24:26])
            properties["bit depth"], properties["colour type"] = depth, colour
        if image.format == "JPEG":
            properties["sampling"] = [layer[1:3] for layer in image.layer]
            properties["quantisation"] = hashlib.sha256(repr(image.quantization).encode()).hexdigest()[:8]
        if image.format == "WEBP":
            properties["lossless"] = b"VP8L" in data[:64]
        if image.format != "ICO":
            properties["mode"] = image.mode
    return properties, frames


def compare_frames(one, two):
    """Lowest PSNR over the frames, comparing colour only where visible."""
    lowest = float("inf")
    for first, second in zip(one, two):
        if first.shape != second.shape:
            return 0.0
        visible = (first[..., 3] > 0) | (second[..., 3] > 0)
        lowest = min(lowest, psnr(first[..., 3], second[..., 3]))
        if visible.any():
            lowest = min(lowest, psnr(first[..., :3][visible], second[..., :3][visible]))
    return lowest


def compare_images(original, port):
    want, want_frames = image_frames(original)
    got, got_frames = image_frames(port)
    problems = [
        f"{key}: {got.get(key)} instead of {want.get(key)}"
        for key in sorted(set(want) | set(got))
        if want.get(key) != got.get(key)
    ]
    similarity = compare_frames(want_frames, got_frames)
    if similarity < MINIMUM_PSNR:
        problems.append(f"pixels differ (PSNR {similarity:.1f} dB)")
    detail = "same pixels" if similarity == float("inf") else f"PSNR {similarity:.1f} dB"
    # Colour tagging depends on the encoder library, so it is reported only.
    if original.suffix.lower() == ".avif" and (tags := colour_tags(original)) != colour_tags(port):
        detail += f", colour tags {colour_tags(port)} instead of {tags}"
    return problems, detail


def colour_tags(path):
    stream = json.loads(run(["ffprobe", "-v", "error", "-show_streams", "-of", "json", str(path)]))["streams"][0]
    keys = ("pix_fmt", "color_range", "color_space", "color_transfer", "color_primaries")
    return "/".join(stream.get(key, "unset") for key in keys)


def run(command):
    return subprocess.run(command, check=True, capture_output=True).stdout


def probe(path):
    result = json.loads(
        run(["ffprobe", "-v", "error", "-count_frames", "-show_streams", "-show_format", "-of", "json", str(path)])
    )
    keys = ("codec_type", "codec_name", "profile", "width", "height", "pix_fmt", "r_frame_rate",
            "nb_read_frames", "channels", "sample_rate")
    streams = [{key: stream[key] for key in keys if key in stream} for stream in result["streams"]]
    return streams, float(result["format"].get("duration", 0))


def decode(path, stream):
    if stream == "audio":
        return numpy.frombuffer(run(["ffmpeg", "-v", "error", "-i", str(path), "-map", "0:a:0",
                                     "-f", "s16le", "-"]), dtype=numpy.int16)
    return numpy.frombuffer(run(["ffmpeg", "-v", "error", "-i", str(path), "-map", "0:v:0",
                                 "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]), dtype=numpy.uint8)


def compare_media(original, port):
    want, want_duration = probe(original)
    got, got_duration = probe(port)
    problems, details = [], []
    if want != got:
        problems.append(f"streams: {got} instead of {want}")
    if abs(want_duration - got_duration) > DURATION_TOLERANCE:
        problems.append(f"duration {got_duration} instead of {want_duration}")
    for kind in ("video", "audio"):
        if not any(stream["codec_type"] == kind for stream in want):
            continue
        one, two = decode(original, kind), decode(port, kind)
        if one.size != two.size:
            problems.append(f"decoded {kind} length {two.size} instead of {one.size}")
            continue
        similarity = psnr(one, two, 65535.0 if kind == "audio" else 255.0)
        if similarity < MINIMUM_PSNR:
            problems.append(f"{kind} differs (PSNR {similarity:.1f} dB)")
        details.append(f"{kind} " + ("same samples" if similarity == float("inf") else f"{similarity:.1f} dB"))
    return problems, ", ".join(details)


def pdf_pages(path):
    with tempfile.TemporaryDirectory() as directory:
        run(["gs", "-q", "-dSAFER", "-dBATCH", "-dNOPAUSE", "-sDEVICE=png16m", "-r72",
             f"-sOutputFile={directory}/%03d.png", str(path)])
        return [numpy.asarray(Image.open(page).convert("RGBA")) for page in sorted(pathlib.Path(directory).glob("*.png"))]


def compare_pdf(original, port):
    boxes = lambda path: [tuple(map(float, box.split())) for box in
                          re.findall(rb"/MediaBox\s*\[([^\]]+)\]", path.read_bytes())]
    want, got = pdf_pages(original), pdf_pages(port)
    problems = []
    if boxes(original) != boxes(port):
        problems.append(f"page boxes {boxes(port)} instead of {boxes(original)}")
    if len(want) != len(got):
        problems.append(f"{len(got)} pages instead of {len(want)}")
    similarity = compare_frames(want, got)
    if similarity < MINIMUM_PSNR:
        problems.append(f"rendered pages differ (PSNR {similarity:.1f} dB)")
    detail = "same rendering" if similarity == float("inf") else f"PSNR {similarity:.1f} dB"
    return problems, detail


def compare_file(original, port):
    if digest(original) == digest(port):
        return "identical", ""
    suffix = port.suffix.lower()
    try:
        if suffix in {".png", ".jpg", ".webp", ".avif", ".ico", ".gif"}:
            problems, detail = compare_images(original, port)
        elif suffix == ".pdf":
            problems, detail = compare_pdf(original, port)
        else:
            problems, detail = compare_media(original, port)
    except (OSError, subprocess.CalledProcessError, KeyError, ValueError) as error:
        return "different", f"cannot compare: {error}"
    if problems:
        return "different", "; ".join(problems)
    return "equivalent", detail


def compare_case(case, result, port_root, original_root):
    expected = case["expected"]
    if "harness_error" in result:
        return "different", [f"harness error: {result['harness_error']}"]
    if "exception" in expected:
        summary = "; ".join(f"{job['state']}: {job['error']}" for job in result["jobs"])
        return "different", [f"original threw {expected['exception']}; port {summary}"]

    root = result["root"]
    differences, notes = compare_jobs(expected["jobs"], result["jobs"], root)
    want_files, got_files = expected["files"], result["files"]
    if missing := sorted(set(want_files) - set(got_files)):
        differences.append(f"missing files: {missing}")
    if extra := sorted(set(got_files) - set(want_files)):
        differences.append(f"extra files: {extra}")

    inputs = set(case["files"])
    verdicts = []
    for name in sorted(set(want_files) & set(got_files)):
        want, got = want_files[name], got_files[name]
        if want["mtime_copied"] != got["mtime_copied"]:
            differences.append(f"{name}: last-write time copied is {got['mtime_copied']}")
        # Files the run created or replaced; inputs left alone are unchanged.
        untouched = name in inputs and want["sha256"].lower() == digest(port_root / name.replace("\\", "/"))
        if untouched:
            continue
        if (result["creation_time_kept"] and not got["created_copied"] and name not in inputs
                and any(j["state"] == "Done" for j in result["jobs"])):
            differences.append(f"{name}: creation time not copied")
        relative = name.replace("\\", "/")
        verdict, detail = compare_file(original_root / relative, port_root / relative)
        verdicts.append(verdict)
        short = relative if len(relative) <= 40 else "..." + relative[-24:]
        if detail:
            notes.append(f"{short}: {detail}")
        if verdict == "different":
            differences.append(f"{short}: {detail}")

    if result["temp_leftovers"]:
        notes.append(f"temporary files left: {result['temp_leftovers']}")
    if differences:
        return "different", differences
    if notes and any("Ghostscript" in note for note in notes) or "equivalent" in verdicts:
        return "equivalent", notes
    return "identical", notes


def main():
    work, originals = map(pathlib.Path, sys.argv[1:3])
    case_filter = sys.argv[3]
    cases = [case for path in sys.argv[4:] for case in json.loads(pathlib.Path(path).read_text(encoding="utf-8"))]
    results = json.loads((work / "results.json").read_text(encoding="utf-8"))
    counts, unexpected = {}, []
    print("| case | verdict | detail |")
    print("|---|---|---|")
    for case in cases:
        identifier = case["id"]
        if case_filter not in identifier:
            continue
        name = identifier.removeprefix("run/")
        result = results.get(identifier, {"harness_error": "not run"})
        verdict, details = compare_case(case, result, work / "cases" / name, originals / identifier)
        if verdict == "different":
            if identifier in EXPECTED:
                details = [EXPECTED[identifier], *details]
            else:
                unexpected.append(identifier)
        counts[verdict] = counts.get(verdict, 0) + 1
        print(f"| {name} | {verdict} | {'; '.join(details).replace('|', '/').replace(chr(10), ' ')} |")
    print(f"\n{counts}; unexpected differences: {unexpected or 'none'}")
    if not all(result.get("creation_time_kept", True) for result in results.values()):
        print("creation times are not kept by this system: copying them was not checked")
    sys.exit(1 if unexpected else 0)


if __name__ == "__main__":
    main()
