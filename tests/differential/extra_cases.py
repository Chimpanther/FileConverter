#!/usr/bin/env python3
"""Run cases beyond tests/golden/run.json, and their recording.

    extra_cases.py cases <fixtures (Windows)> <keep (Windows)>   > cases.json
    extra_cases.py merge <cases.json> <results.json> <extra.json>

`cases` prints input for the oracle; `merge` stores what the original did as
extra.json, which compare.py and the runner read like the golden file.
"""

import json
import sys

LONG = "d" * 100 + "\\" + "e" * 100 + "\\" + "f" * 60
CASES = []


def case(name, output, inputs, fixtures=None, settings=None, **extra):
    files = dict(zip(inputs, fixtures or inputs))
    CASES.append({
        "id": f"run/{name}", "op": "run", "output_type": output, "inputs": [],
        "settings": settings or {}, "files": files, "run_inputs": inputs, **extra,
    })


# Names: what ImageMagick itself does with them.
case("x-long-jpg", "Jpg", [LONG + ".png"], ["alpha.png"])
case("x-long-pdf", "Png", [LONG + ".pdf"], ["pages.pdf"])
case("x-unicode-image", "Jpg", ["Blåbær 🎵 [1].png"], ["alpha.png"])
case("x-unicode-pdf", "Png", ["Ünï [2] 🎵.pdf"], ["pages.pdf"])
case("x-percent-name", "Png", ["photo.jpg"], template="(p)out%d")
case("x-upper-case", "Jpg", ["PHOTO.PNG"], ["photo.png"])
case("x-upper-incompatible", "Png", ["TONE.WAV"], ["tone.wav"])
# Image operations.
case("x-rotate-45", "Jpg", ["photo.jpg"], settings={"ImageRotation": "45"})
case("x-rotate-270", "Png", ["photo.jpg"], settings={"ImageRotation": "270"})
case("x-scale-small-tick", "Png", ["photo.jpg"], settings={"ImageScale": "0.075"})
case("x-scale-up", "Png", ["alpha.png"], settings={"ImageScale": "1.5"})
case("x-webp-lossless", "Webp", ["photo.jpg"], settings={"ImageQuality": "100"})
case("x-quality-zero", "Jpg", ["photo.jpg"], settings={"ImageQuality": "0"})
case("x-all-operations", "Png", ["photo.jpg"], settings={
    "ImageScale": "2", "ImageRotation": "90", "ImageClampSizePowerOf2": "True",
    "ImageMaximumSize": "100"})
case("x-pdf-rotate-max", "Jpg", ["pages.pdf"], settings={"ImageRotation": "90", "ImageMaximumSize": "200"})
# Two-stage pipelines and input actions.
case("x-gif-ico", "Ico", ["anim.gif"])
case("x-pdf-gif", "Gif", ["pages.pdf"])
case("x-gif-jpg-archive", "Gif", ["photo.jpg"], post_action="MoveInArchiveFolder")
case("x-gif-jpg-delete", "Gif", ["photo.jpg"], post_action="Delete")
case("x-gif-png-delete", "Gif", ["alpha.png"], post_action="Delete")
case("x-gif-gif-delete", "Gif", ["anim.gif"], post_action="Delete")
case("x-gif-video-scaled", "Gif", ["clip.mp4"], settings={
    "VideoScale": "0.5", "VideoRotation": "180", "VideoFramesPerSecond": "5"})
case("x-ico-delete", "Ico", ["photo.jpg"], post_action="Delete")
case("x-temp-kept", "Jpg", ["a.jpg"], ["broken.png"], post_action="Delete")
# Input formats without a golden fixture; fixtures/ holds small samples.
OWN = "..\\..\\differential\\fixtures\\"
for name, output in [
    ("image.bmp", "Png"), ("image.tga", "Png"), ("image.webp", "Png"), ("image.avif", "Png"),
    ("pages.tif", "Png"), ("layers.psd", "Png"), ("icon.ico", "Png"), ("drawing.svg", "Png"),
    ("cmyk.jpg", "Png"), ("cmyk.jpg", "Jpg"), ("deep.png", "Png"), ("alpha.tif", "Jpg"),
    ("rotated.jpg", "Jpg"), ("rotated.jpg", "Webp"), ("image.bmp", "Pdf"), ("image.avif", "Avif"),
    ("image.bmp", "Gif"), ("image.avif", "Gif"), ("icon.ico", "Ico"), ("drawing.svg", "Ico"),
    # Resolutions recorded per centimetre.
    ("metric.jpg", "Pdf"), ("metric.jpg", "Jpg"), ("image.tga", "Pdf"), ("drawing.svg", "Pdf"),
]:
    stem, _, extension = name.partition(".")
    case(f"x-{extension}-{stem}-{output}", output, [name], [OWN + name])
# FFmpeg settings.
case("x-mp4-muted", "Mp4", ["clip.mp4"], settings={"EnableAudio": "False", "VideoEncodingSpeed": "UltraFast"})
case("x-webm-turned", "Webm", ["clip.mp4"], settings={"VideoRotation": "270", "VideoScale": "0.75"})
case("x-ogg-mono", "Ogg", ["tone.wav"], settings={"AudioChannelCount": "1", "AudioBitrate": "64"})
case("x-custom-command", "Mp3", ["tone.wav"], settings={
    "EnableFFMPEGCustomCommand": "True", "FFMPEGCustomCommand": "-af volume=0.5 -ac 1"})
case("x-wav8", "Wav", ["tone.wav"], settings={"AudioEncodingMode": "Wav8"})
case("x-bad-bitrate", "Mp3", ["tone.wav"], settings={"AudioBitrate": "7"})


def main():
    if sys.argv[1] == "cases":
        fixtures, keep = sys.argv[2], sys.argv[3]
        json.dump([{**c, "fixtures": fixtures, "keep_outputs": keep} for c in CASES],
                  sys.stdout, ensure_ascii=False, indent=1)
        return
    cases = json.load(open(sys.argv[2], encoding="utf-8"))
    results = json.load(open(sys.argv[3], encoding="utf-8"))
    for each in cases:
        del each["fixtures"], each["keep_outputs"]
        each["expected"] = results[each["id"]]
    with open(sys.argv[4], "w", encoding="utf-8", newline="\n") as stream:
        json.dump(cases, stream, ensure_ascii=False, indent=1)
        stream.write("\n")


if __name__ == "__main__":
    main()
