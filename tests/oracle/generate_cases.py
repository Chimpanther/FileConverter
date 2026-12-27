#!/usr/bin/env python3
"""Generate the oracle case list (cases.json). Deterministic: no clock, no RNG."""

import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
DEFAULT_SETTINGS = (ROOT / "Application/FileConverter/Settings.default.xml").read_text(encoding="utf-8-sig")

OUTPUTS = ["Aac", "Avi", "Avif", "Flac", "Gif", "Ico", "Jpg", "Mkv", "Mp3", "Mp4", "Ogg", "Ogv", "Pdf", "Png", "Wav", "Webm", "Webp"]
EXTENSIONS = [
    "3gp", "3gpp", "aac", "aiff", "ape", "arw", "avi", "avif", "bik", "bmp", "cda", "cr2", "dds", "dng", "doc", "docx",
    "exr", "flac", "flv", "gif", "heic", "ico", "jfif", "jpg", "jpeg", "m4a", "m4b", "m4v", "mkv", "mov", "mp3", "mp4",
    "mpg", "mpeg", "nef", "odp", "ods", "odt", "oga", "ogg", "ogv", "opus", "pdf", "png", "ppt", "pptx", "psd",
    "raf", "rm", "svg", "tga", "tif", "tiff", "ts", "vob", "wav", "webm", "webp", "wma", "wmv", "xls", "xlsx",
    "xcf", "JPG", "Mp4", "", "zip", "txt",
]

cases = []


def add(op, name, **kwargs):
    cases.append({"id": f"{op}/{name}", "op": op, **kwargs})


add("classify", "all", extensions=EXTENSIONS)
add("defaults", "no-inputs", inputs=[])
add("defaults", "mixed-inputs", inputs=["MP4", "mp3", "png", "pdf", "gif", "docx", "zzz", "cda", "svg"])

for culture in ["en-US", "en-GB", "fr-FR", "de-DE", "nb-NO", "ja-JP", "zh-CN", "ru-RU", "tr-TR", "pl-PL", "es-ES", "ko-KR"]:
    add("locale", culture, culture=culture)

# ---------------------------------------------------------------- templates
INPUTS = [
    r"C:\Users\me\Videos\holiday.mp4",
    r"D:\a\b\c\d\Photo.JPG",
    r"C:\root.mp3",
    r"\\server\share\dir\track.wav",
    r"C:\dir.with.dots\archive.tar.gz",
    r"C:\Bilder\Ærø på sjøen\blåbær 🎉.png",
    r"C:\tricky\(p)(o) name (d0).png",
    "C:\\" + "\\".join(["very_long_directory_name_segment"] * 9) + r"\long file.flac",
]
TEMPLATES = [
    None, "", "(p)(f)", "(path)(filename)", "(p)(F) (outputext)", "(p)(f)_(o)(O)(i)(I)(inputext)(O)",
    "(p:d)(f)", r"(p:documents)x\(f)", "(p:m)(f)", "(p:music)(f)", "(p:v)(f)", "(p:videos)(f)", "(p:p)(f)", "(p:pictures)(f)",
    r"C:\out\(d0)\(d1)\(D0)\(f)", r"(p)(d9)(f)", r"(p)(d2)-(D1)", "(p)(f) (n:i) of (n:c)", "(p)(f)(f)", "(P)(f)",
    "output", "(f)", r"(p)sub\(f)", r"(p)(f)?", r"(p)..\(f)", r"C:\(f)",
    "(p)(d:yyyy)-(f)", "(p)(d:yyyy-MM-dd)(f)", "(p)(d:yyyy/MM/dd)(f)", "(p)(d:MMMM)(f)", "(p)(d:dddd dd MMM yy)(f)",
    "(p)(d:d)(f)", "(p)(d:D)(f)", "(p)(d:)(f)", "(p)(d:'x'yyyy)(f)", "(p)(d:yyyy) (d:MM)(f)",
]
n = 0
for input_path in INPUTS:
    for template in TEMPLATES:
        kwargs = {"input": input_path, "output_type": OUTPUTS[n % len(OUTPUTS)], "index": 2, "count": 13}
        if template is not None:
            kwargs["template"] = template
        add("template", str(n), **kwargs)
        n += 1
for culture in ["en-US", "fr-FR", "de-DE", "nb-NO", "ja-JP", "zh-CN", "ru-RU", "en-GB", "pl-PL", "es-ES", "ko-KR", "tr-TR"]:
    for template in ["(p)(d:yyyy/MM/dd)(f)", "(p)(d:d)(f)", "(p)(d:MMMM dddd)(f)", "(p)(d:D)(f)", "(p)(F)",
                     "(p)(d:dd MMMM yyyy)(f)", "(p)(d:MMM d)(f)", "(p)(d:t)(f)", "(p)(d:T)(f)", "(p)(d:f)(f)", "(p)(d:F)(f)",
                     "(p)(d:g)(f)", "(p)(d:G)(f)", "(p)(d:M)(f)", "(p)(d:y)(f)", "(p)(d:s)(f)", "(p)(d:u)(f)", "(p)(d:o)(f)",
                     "(p)(d:R)(f)", "(p)(d:hh tt h H m s)(f)", "(p)(d:fff FFF z zz zzz K)(f)", "(p)(d:%d%M)(f)", "(p)(d:\\y\\M yyyyy yyy y)(f)"]:
        add("template", f"culture-{n}", input=r"C:\t\istanbul ß ǆ.png", output_type="Jpg", template=template, culture=culture)
        n += 1
for bad in ["h", "H", "q", "n", "%", "\\", "'open", "%%"]:
    add("template", f"bad-{n}", input=r"C:\t\a.png", output_type="Jpg", template=f"(p)(d:{bad})(f)")
    n += 1
add("template", "turkish-upper", input=r"C:\t\istanbul.gif", output_type="Gif", template="(p)(F)(O)(I)", culture="tr-TR")

PATHS = [
    r"C:\a\b.txt", r"C:\b", r"C:\.hidden", r"C:\a\.hidden", r"C:\a\b.", r"C:\a\ ", r"c:\A\B", r"C:/a/b", r"C:\a\\b",
    r"\\server\share\f", r"\\server\f", "relative\\f", "C:", "C:\\", r"C:\a|b", r"C:\a?b", r"C:\a*b", r'C:\a"b', r"C:\a<b",
    r"C:\a:b", r"C:\ø\🎉.x", r"E:\Track03.cda", r"E:\Track123.cda", r"E:\Music\Track03.cda", r"e:\track03.cda",
    r"Z:\x\y\z.w", "C:\\a\\line\nbreak", r"\\?\C:\a\b.txt",
]
for i, path in enumerate(PATHS):
    add("path_info", str(i), path=path, cd_drives="E")

UNIQUE = [
    ([], [], "a.mp3"),
    (["a.mp3"], [], "a.mp3"),
    (["a.mp3", "a (2).mp3", "a (3).mp3"], [], "a.mp3"),
    (["a (2).mp3"], [], "a.mp3"),
    ([], ["a.mp3"], "a.mp3"),
    (["a.mp3"], ["a (2).mp3"], "a.mp3"),
    ([], ["A.MP3"], "a.mp3"),
    (["A.MP3"], [], "a.mp3"),
    (["b"], [], "b"),
    ([".hidden"], [], ".hidden"),
    (["x.tar.gz"], [], "x.tar.gz"),
    (["a (2).mp3", "a (2) (2).mp3"], [], "a (2).mp3"),
]
for i, (files, blacklist, path) in enumerate(UNIQUE):
    add("unique", str(i), files=files, blacklist=blacklist, path=path)

# ---------------------------------------------------------------- factory
for output in OUTPUTS:
    for extension in ["cda", "docx", "DOC", "odt", "xlsx", "ods", "xls", "pptx", "odp", "ppt", "png", "mp4", "pdf", "gif"]:
        add("factory", f"{output}-{extension}", output_type=output, inputs=[], input=f"C:\\in\\file.{extension}")

# ---------------------------------------------------------------- ffmpeg arguments
FFMPEG_OUTPUTS = ["Aac", "Avi", "Flac", "Gif", "Ico", "Jpg", "Mkv", "Mp3", "Mp4", "Ogg", "Ogv", "Png", "Wav", "Webm"]
INPUT_FOR = {"Aac": "wav", "Flac": "wav", "Mp3": "wav", "Ogg": "wav", "Wav": "mp3", "Jpg": "png", "Png": "jpg", "Ico": "png"}


def ffmpeg(name, output, settings=None, hwaccel="Off", input_path=None, output_path=None, culture=None):
    kwargs = {
        "output_type": output,
        "inputs": [],
        "settings": settings or {},
        "hwaccel": hwaccel,
        "input": input_path or f"C:\\oracle\\in\\My File.{INPUT_FOR.get(output, 'mp4')}",
        "output": output_path or f"C:\\oracle\\out\\My File.{output.lower()}",
    }
    if culture:
        kwargs["culture"] = culture
    add("ffmpeg", name, **kwargs)


for output in FFMPEG_OUTPUTS:
    ffmpeg(f"{output}-default", output)
    for hwaccel in ["CUDA", "AMF"]:
        ffmpeg(f"{output}-{hwaccel}", output, hwaccel=hwaccel)

for bitrate in [16, 32, 48, 64, 80, 96, 112, 128, 155, 160, 192, 224, 256, 320, 340, 460, 500, 65, 85, 100, 115, 130, 165, 175, 190, 225, 245, 123]:
    for output in ["Aac", "Mp3", "Ogg", "Avi", "Mp4", "Ogv", "Webm"]:
        ffmpeg(f"{output}-bitrate{bitrate}", output, {"AudioBitrate": str(bitrate)})
    ffmpeg(f"Mp3-cbr{bitrate}", "Mp3", {"AudioBitrate": str(bitrate), "AudioEncodingMode": "Mp3CBR"})
for mode in ["Wav8", "Wav16", "Wav24", "Wav32", "Mp3VBR", "OggVBR"]:
    ffmpeg(f"Wav-{mode}", "Wav", {"AudioEncodingMode": mode})
ffmpeg("Mp3-wrongmode", "Mp3", {"AudioEncodingMode": "Wav16"})
for channels in [0, 1, 2, 6, -1]:
    for output in ["Aac", "Flac", "Mp3", "Ogg", "Wav"]:
        ffmpeg(f"{output}-channels{channels}", output, {"AudioChannelCount": str(channels)})

SCALES = ["1", "0.5", "0.25", "0.333", "0.75", "1.004", "1.005", "1.01", "2", "4", "0.996", "0.995", "0.001", "10.126"]
ROTATIONS = ["0", "90", "180", "270", "45", "-90", "0.04", "0.05", "89.95", "90.06", "360"]
for output in ["Avi", "Gif", "Mkv", "Mp4", "Ogv", "Webm"]:
    for scale in SCALES:
        ffmpeg(f"{output}-scale{scale}", output, {"VideoScale": scale})
    for rotation in ROTATIONS:
        ffmpeg(f"{output}-rot{rotation}", output, {"VideoRotation": rotation})
        ffmpeg(f"{output}-rot{rotation}-scale", output, {"VideoRotation": rotation, "VideoScale": "0.5"})
    ffmpeg(f"{output}-noaudio", output, {"EnableAudio": "False"})
for output in ["Mkv", "Mp4"]:
    for hwaccel in ["Off", "CUDA", "AMF"]:
        for speed in ["UltraFast", "SuperFast", "VeryFast", "Faster", "Fast", "Medium", "Slow", "Slower", "VerySlow"]:
            ffmpeg(f"{output}-{hwaccel}-{speed}", output, {"VideoEncodingSpeed": speed}, hwaccel=hwaccel)
        for quality in ["0", "1", "2", "28", "49", "50", "51"]:
            ffmpeg(f"{output}-{hwaccel}-q{quality}", output, {"VideoQuality": quality}, hwaccel=hwaccel)
        for rotation in ["90", "180", "270"]:
            ffmpeg(f"{output}-{hwaccel}-rot{rotation}", output, {"VideoRotation": rotation, "VideoScale": "0.5"}, hwaccel=hwaccel)
for quality in ["0", "1", "20", "30", "31"]:
    ffmpeg(f"Avi-q{quality}", "Avi", {"VideoQuality": quality})
for quality in ["0", "7", "10"]:
    ffmpeg(f"Ogv-q{quality}", "Ogv", {"VideoQuality": quality})
for quality in ["0", "40", "62", "63", "64"]:
    ffmpeg(f"Webm-q{quality}", "Webm", {"VideoQuality": quality})
for quality in ["1", "30", "31", "90", "100"]:
    ffmpeg(f"Jpg-q{quality}", "Jpg", {"ImageQuality": quality})
for scale in SCALES:
    ffmpeg(f"Jpg-scale{scale}", "Jpg", {"ImageScale": scale})
    ffmpeg(f"Png-scale{scale}", "Png", {"ImageScale": scale})
for fps in ["1", "15", "30", "60"]:
    ffmpeg(f"Gif-fps{fps}", "Gif", {"VideoFramesPerSecond": fps})
for output in ["Aac", "Flac", "Ogg", "Mp3", "Wav", "Mp4", "Mkv", "Avi", "Ogv", "Webm"]:
    ffmpeg(f"{output}-custom", output, {"EnableFFMPEGCustomCommand": "True", "FFMPEGCustomCommand": '-c copy -metadata title="x y"'})
    ffmpeg(f"{output}-custom-empty", output, {"EnableFFMPEGCustomCommand": "True"})
ffmpeg("Mp4-incompatible", "Mp4", input_path=r"C:\oracle\in\a.mp3")
ffmpeg("Mp4-gif-input", "Mp4", input_path=r"C:\oracle\in\a.gif")
ffmpeg("Mp3-video-input", "Mp3", input_path=r"C:\oracle\in\a.mkv")
ffmpeg("Mp3-unknown-input", "Mp3", input_path=r"C:\oracle\in\a.zzz")
ffmpeg("Mp3-upper-input", "Mp3", input_path=r"C:\oracle\in\a.WAV")
ffmpeg("Mp4-comma-culture", "Mp4", {"VideoScale": "0.5"}, culture="fr-FR")

# ---------------------------------------------------------------- ffmpeg output parsing
PARSE_LINES = {
    "normal": [
        "ffmpeg version 6.0 Copyright (c) 2000-2023 the FFmpeg developers",
        "  Duration: 00:01:40.00, start: 0.000000, bitrate: 1411 kb/s",
        "frame=  100 fps=0.0 q=28.0 size=     256kB time=00:00:25.00 bitrate=  83.9kbits/s speed=  50x",
        "size=    1024kB time=00:00:50.50 bitrate= 166.1kbits/s speed=  50x",
        "size=N/A time=00:01:15.00 bitrate=N/A speed=  50x",
        "size=    1024KiB time=00:01:20.00 bitrate= 166.1kbits/s speed=  50x",
        "Lsize=    2048kB time=00:01:40.00 bitrate= 166.1kbits/s",
    ],
    "no-duration": ["size=    1024kB time=00:00:50.50 bitrate= 166.1kbits/s"],
    "duration-na": ["  Duration: N/A, bitrate: N/A", "size=    1kB time=00:00:01.00 bitrate= 1.0kbits/s"],
    "error": ["[libx264 @ 0x1] Error setting profile"],
    "error-filename": [r"Input #0, mp3, from 'C:\oracle\in\Error Exiting..mp3':"],
    "transport": ["Error while decoding stream #0:1: Invalid data found when processing input"],
    "exiting": ["Exiting."],
    "dims": ["[libx264 @ 0x1] Unsupported dimensions"],
    "nofile": [r"C:\nope.wav: No such file or directory"],
    "exists": ["File 'x.mp3' already exists. Exiting."],
    "lowercase-error": ["error while doing things", "Conversion failed!", "Invalid argument"],
    "two-errors": ["First Error", "Second Error"],
}
for name, lines in PARSE_LINES.items():
    add("parse", name, output_type="Mp3", inputs=[], input=r"C:\oracle\in\Error Exiting..mp3" if name == "error-filename" else r"C:\oracle\in\a.wav",
        output=r"C:\oracle\out\a.mp3", lines=lines)


# ---------------------------------------------------------------- settings XML
def preset(name, output="Mp3", inputs=("wav",), settings=(), extra="", attrs="", template="(p)(f)"):
    body = "".join(f"<InputTypes>{i}</InputTypes>" for i in inputs)
    body += "".join(f'<Settings Key="{k}" Value="{v}" />' for k, v in settings)
    body += f"<OutputFileNameTemplate>{template}</OutputFileNameTemplate>" if template is not None else ""
    return f'<ConversionPreset Name="{name}" OutputType="{output}"{attrs}>{body}{extra}</ConversionPreset>'


def doc(*children, version="4"):
    attr = f' SerializationVersion="{version}"' if version is not None else ""
    return f'<?xml version="1.0" encoding="utf-8"?>\n<Settings{attr}>' + "".join(children) + "</Settings>"


XML_CASES = {
    "none": None,
    "default-file": DEFAULT_SETTINGS,
    "empty": doc(),
    "minimal": doc(preset("A")),
    "folders": doc(preset("Audio/Sub/To Mp3 &amp; &lt;more&gt;"), preset("Audio//x"), preset("/lead"), preset("trail/")),
    "globals": doc(
        "<ExitApplicationWhenConversionsFinished>false</ExitApplicationWhenConversionsFinished>",
        "<DurationBetweenEndOfConversionsAndApplicationExit>2.5</DurationBetweenEndOfConversionsAndApplicationExit>",
        "<MaximumNumberOfSimultaneousConversions>7</MaximumNumberOfSimultaneousConversions>",
        "<CheckUpgradeAtStartup>false</CheckUpgradeAtStartup>",
        "<CopyFilesInClipboardAfterConversion>true</CopyFilesInClipboardAfterConversion>",
        "<HardwareAccelerationMode>CUDA</HardwareAccelerationMode>",
        "<ApplicationLanguageName>fr-FR</ApplicationLanguageName>",
        preset("A"),
    ),
    "duration-high": doc("<DurationBetweenEndOfConversionsAndApplicationExit>99</DurationBetweenEndOfConversionsAndApplicationExit>"),
    "duration-negative": doc("<DurationBetweenEndOfConversionsAndApplicationExit>-3</DurationBetweenEndOfConversionsAndApplicationExit>"),
    "bool-numeric": doc("<CheckUpgradeAtStartup>0</CheckUpgradeAtStartup><ExitApplicationWhenConversionsFinished>1</ExitApplicationWhenConversionsFinished>"),
    "bool-case": doc("<CheckUpgradeAtStartup>False</CheckUpgradeAtStartup>"),
    "unknown-elements": doc("<Nope>1</Nope><!-- comment -->", preset("A", extra="<Extra><Deep/></Extra>", attrs=' Foo="bar"')),
    "unknown-output": doc(preset("A", output="Doge")),
    "numeric-output": doc(preset("A", output="4")),
    "none-output": doc(preset("A", output="None")),
    "no-output": doc('<ConversionPreset Name="A"><InputTypes>wav</InputTypes></ConversionPreset>'),
    "no-name": doc('<ConversionPreset OutputType="Mp3"><InputTypes>wav</InputTypes></ConversionPreset>'),
    "no-inputs": doc('<ConversionPreset Name="A" OutputType="Mp3" />'),
    "no-template": doc(preset("A", template=None)),
    "empty-template": doc(preset("A", template="")),
    "space-template": doc(preset("A", template="   ")),
    "default-flag": doc(preset("A", attrs=' IsDefaultSettings="true"'), preset("B", attrs=' IsDefaultSettings="false"')),
    "post-action": doc(preset("A", extra="<InputPostConversionAction>MoveInArchiveFolder</InputPostConversionAction>"),
                       preset("B", extra="<InputPostConversionAction>Delete</InputPostConversionAction>")),
    "irrelevant-settings": doc(preset("A", settings=[("VideoQuality", "3"), ("Bogus", "1"), ("AudioBitrate", "245")])),
    "duplicate-settings": doc(preset("A", settings=[("AudioBitrate", "65"), ("AudioBitrate", "245")])),
    "legacy-keys": doc(preset("A", settings=[("Bitrate", "245"), ("Encoding", "Mp3CBR")]), version="1"),
    "legacy-speed": doc(*[preset(f"S{i}", output="Mp4", inputs=("avi",), settings=[("VideoEncodingSpeed", v)])
                          for i, v in enumerate(["Ultra Fast", "Super Fast", "Very Fast", "Very Slow", "Fast", "Nonsense"])], version="2"),
    "comma-scale-v3": doc(preset("I", output="Jpg", inputs=("png",), settings=[("ImageScale", "0,5")]),
                          preset("V", output="Mp4", inputs=("avi",), settings=[("VideoScale", "0,25")]), version="3"),
    "comma-scale-v4": doc(preset("I", output="Jpg", inputs=("png",), settings=[("ImageScale", "0,5")]), version="4"),
    "version-missing": doc(preset("A"), version=None),
    "version-future": doc(preset("A"), version="9"),
    "coerce-inputs": doc(preset("A", output="Mp4", inputs=("MP3", "AVI", "png", "zzz", "Gif", "png", "mp3"))),
    "upper-inputs": doc(preset("A", inputs=("WAV", "Flac"))),
    "unicode": doc(preset("Lyd/Til MP3 æøå 🎵", template="(p)(f) æ")),
    "language-unknown": doc("<ApplicationLanguageName>xx-ZZ</ApplicationLanguageName>"),
    "language-nosatellite": doc("<ApplicationLanguageName>nb-NO</ApplicationLanguageName>"),
    "language-empty": doc("<ApplicationLanguageName />"),
    "bad-xml": "<Settings><oops",
    "wrong-root": "<?xml version=\"1.0\"?><Nope/>",
    "bad-bool": doc("<CheckUpgradeAtStartup>maybe</CheckUpgradeAtStartup>"),
    "bad-hwaccel": doc("<HardwareAccelerationMode>Vulkan</HardwareAccelerationMode>"),
    "all-output-types": doc(*[preset(o, output=o, inputs=()) for o in OUTPUTS]),
    "special-chars": doc(preset("Q &quot;x&quot; &apos;y&apos;", settings=[("FFMPEGCustomCommand", "-vf &quot;a&quot; &amp;&#10;x&#9;y")])),
    "whitespace-values": doc(preset("  A  ", inputs=(" wav ",), template=" (p)(f) ")),
}
for name, xml in XML_CASES.items():
    add("load", name, **({} if xml is None else {"user_xml": xml}))
for culture in ["fr-FR", "fr-CA", "nb-NO", "pt-BR", "zh-HK", "ru-RU", "sr-Cyrl-RS", "en-US", "ja-JP", "ur-PK"]:
    add("load", f"culture-{culture}", user_xml=doc(), culture=culture)

USER_POST = {
    "none": None,
    "custom-and-default": doc(preset("My preset"), preset("To Mp3", attrs=' IsDefaultSettings="true"')),
    "old-version": doc(preset("To Flac", settings=[("Bitrate", "1")]), version="1"),
    "same-name-as-default": doc(preset("To Mp4", output="Mp3")),
    "corrupt": "<Settings><oops",
    "globals": doc("<CheckUpgradeAtStartup>false</CheckUpgradeAtStartup><MaximumNumberOfSimultaneousConversions>3</MaximumNumberOfSimultaneousConversions>"),
}
for name, xml in USER_POST.items():
    add("post_install", name, **({} if xml is None else {"user_xml": xml}))

# ---------------------------------------------------------------- explorer menu
MENU_XML = doc(
    preset("To Mp3", inputs=("wav", "flac", "mp4")),
    preset("Video/To Mp4", output="Mp4", inputs=("avi", "mp4")),
    preset("Video/Scaled/Half", output="Mp4", inputs=("avi",)),
    preset("video/lowercase folder", output="Mp4", inputs=("avi", "mp4")),
    preset("Images/To Png", output="Png", inputs=("jpg", "bmp")),
    preset("To Mp3", inputs=("ogg",)),
    preset("Quote \" name", inputs=("wav",)) if False else preset("Spaces and &amp; ampersand", inputs=("wav",)),
    preset("Back\\slash\\", inputs=("wav",)),
)
SELECTIONS = {
    "wav": [r"C:\m\a.wav"],
    "wav-upper": [r"C:\m\a.WAV"],
    "wav-flac": [r"C:\m\a.wav", r"C:\m\b.flac"],
    "wav-avi": [r"C:\m\a.wav", r"C:\m\b.avi"],
    "avi": [r"C:\m\a.avi"],
    "avi-mp4": [r"C:\m\a.avi", r"C:\m\b.mp4"],
    "mixed-none": [r"C:\m\a.zip", r"C:\m\b.exe"],
    "no-extension": [r"C:\m\folder"],
    "no-extension-mixed": [r"C:\m\folder", r"C:\m\a.wav"],
    "jpg-spaces": [r"C:\my pictures\holiday 1.jpg", r"C:\my pictures\æøå 🎉.jpg"],
    "ogg-dup-name": [r"C:\m\a.ogg", r"C:\m\a.wav"],
}
for name, files in SELECTIONS.items():
    add("menu", name, user_xml=MENU_XML, files=files, invoke=1)
add("menu", "all-invocations", user_xml=MENU_XML, files=[r"C:\m\a.wav"], invoke=10)
add("menu", "icons-true", user_xml=MENU_XML, files=[r"C:\m\a.wav"], display_icons="True")
add("menu", "icons-garbage", user_xml=MENU_XML, files=[r"C:\m\a.wav"], display_icons="yes")
for count in [40, 130, 160, 170, 190, 400]:
    add("menu", f"many-{count}", user_xml=MENU_XML, files=[f"C:\\music\\a fairly long file name number {i:04}.wav" for i in range(count)], invoke=1)
add("menu", "empty-presets", user_xml=doc(), files=[r"C:\m\a.wav"])

# ---------------------------------------------------------------- versions
for i, (a, b) in enumerate([([2, 2, 0], [2, 2, 0]), ([2, 2, 0], [2, 3, 0]), ([3, 0, 0], [2, 9, 9]), ([1, 2, 3], [1, 2, 4]), ([2, 0, 0], [1, 99, 99])]):
    add("version", str(i), a=a, b=b)

# ---------------------------------------------------------------- end to end
# Real conversions with the bundled ffmpeg.exe, Magick.NET and Ghostscript.
# They are slow, so they are only emitted with the "e2e" argument.
E2E = []


def run(name, output, inputs, settings=None, files=None, post_action=None, template=None):
    case = {
        "id": f"run/{name}", "op": "run", "output_type": output, "inputs": [], "settings": settings or {},
        "files": files or {i: i for i in inputs}, "run_inputs": inputs,
    }
    if post_action:
        case["post_action"] = post_action
    if template:
        case["template"] = template
    E2E.append(case)


for output in ["Mp3", "Ogg", "Flac", "Aac", "Wav"]:
    run(f"wav-{output}", output, ["tone.wav"])
run("wav-Mp3-cbr", "Mp3", ["tone.wav"], {"AudioEncodingMode": "Mp3CBR", "AudioBitrate": "128", "AudioChannelCount": "1"})
run("wav-Wav24", "Wav", ["tone.wav"], {"AudioEncodingMode": "Wav24"})
for output in ["Mp4", "Webm", "Mkv", "Avi", "Ogv", "Gif", "Mp3"]:
    run(f"mp4-{output}", output, ["clip.mp4"])
run("mp4-Mp4-rot-scale", "Mp4", ["clip.mp4"], {"VideoRotation": "90", "VideoScale": "0.5"})
for output in ["Png", "Jpg", "Webp", "Avif", "Ico", "Gif", "Pdf"]:
    run(f"jpg-{output}", output, ["photo.jpg"])
    run(f"alpha-{output}", output, ["alpha.png"])
run("jpg-Jpg-small", "Jpg", ["photo.jpg"], {"ImageQuality": "50", "ImageScale": "0.5"})
run("jpg-Png-pow2", "Png", ["photo.jpg"], {"ImageClampSizePowerOf2": "True"})
run("jpg-Png-max", "Png", ["photo.jpg"], {"ImageMaximumSize": "100"})
run("alpha-Png-rot90", "Png", ["alpha.png"], {"ImageRotation": "90"})
for output in ["Png", "Mp4", "Gif", "Jpg", "Webp"]:
    run(f"gif-{output}", output, ["anim.gif"])
for output in ["Png", "Jpg", "Webp", "Pdf", "Ico"]:
    run(f"pdf-{output}", output, ["pages.pdf"])
run("pdf-Png-half", "Png", ["pages.pdf"], {"ImageScale": "0.5"})
run("broken-Jpg", "Jpg", ["broken.png"])
run("broken-Mp3", "Mp3", ["broken.wav"], files={"broken.wav": "broken.png"})
run("broken-Ico", "Ico", ["broken.png"])
run("incompatible", "Mp4", ["tone.wav"])
run("collision-existing", "Png", ["photo.jpg"], files={"photo.jpg": "photo.jpg", "photo.png": None})
run("collision-two-inputs", "Mp3", ["a.wav", "a.flac"], files={"a.wav": "tone.wav", "a.flac": "tone.wav"})
run("collision-two-images", "Png", ["a.jpg", "a.bmp"], files={"a.jpg": "photo.jpg", "a.bmp": "photo.jpg"})
run("same-path-none", "Jpg", ["photo.jpg"])
run("same-path-delete", "Jpg", ["photo.jpg"], post_action="Delete")
run("same-path-archive", "Jpg", ["photo.jpg"], post_action="MoveInArchiveFolder")
run("archive", "Mp3", ["tone.wav"], post_action="MoveInArchiveFolder")
run("delete", "Mp3", ["tone.wav"], post_action="Delete")
run("delete-failed", "Mp3", ["broken.wav"], files={"broken.wav": "broken.png"}, post_action="Delete")
run("subfolder", "Mp3", ["tone.wav"], template="(p)new/sub\\(f)")
run("subfolder-backslash", "Mp3", ["tone.wav"], template="(p)new\\sub\\(f)")
run("unicode", "Mp3", ["Blåbær 🎵 (1).wav"], files={"Blåbær 🎵 (1).wav": "tone.wav"})
run("long-path", "Mp3", ["d" * 100 + "\\" + "e" * 100 + "\\" + "f" * 60 + ".wav"],
    files={"d" * 100 + "\\" + "e" * 100 + "\\" + "f" * 60 + ".wav": "tone.wav"})
run("no-extension-input", "Mp3", ["noext"], files={"noext": "tone.wav"})

if len(sys.argv) > 1 and sys.argv[1] == "e2e":
    fixtures, keep = sys.argv[2], sys.argv[3]
    for case in E2E:
        case["fixtures"] = fixtures
        case["keep_outputs"] = keep
    json.dump(E2E, sys.stdout, ensure_ascii=False, indent=1)
else:
    json.dump(cases, sys.stdout, ensure_ascii=False, indent=1)
