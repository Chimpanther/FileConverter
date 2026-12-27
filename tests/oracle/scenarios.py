#!/usr/bin/env python3
"""Scenarios for cancellation, concurrency and filename collisions.

    scenarios.py spec                        > spec.json
    scenarios.py merge <spec.json> <run.json>...

`spec` prints the input of `Oracle.exe scenarios`; `merge` joins it with what
several recording runs observed into tests/golden/scenarios.json, which
crates/fc-engine/tests/scenarios.rs replays on the port.

The runs may hold only some of the scenarios; the others keep what the file
has. A scenario that is not marked racy has to show the same outcome in every run,
or the merge fails; an outcome that differs from the file's is reported. A racy
one keeps every distinct outcome ever recorded for the same scenario, those
already in the file included, and the port has to produce one of them. Delete
the file to start over.
"""

import json
import pathlib
import sys

SCENARIOS = []

# Makes FFmpeg convert no faster than real time, so that the order of events
# follows from the lengths of the inputs.
REALTIME = {"EnableFFMPEGCustomCommand": "True", "FFMPEGCustomCommand": "-af arealtime"}

ACTIONS = {"keep": "None", "delete": "Delete", "archive": "MoveInArchiveFolder"}


def tone(seconds, frequency=440):
    """An input made by the bundled FFmpeg, the same on both sides."""
    return ["-f", "lavfi", "-i", f"sine=frequency={frequency}:duration={seconds}"]


def picture(size):
    return ["-f", "lavfi", "-i", f"testsrc2=size={size}:rate=1", "-frames:v", "1"]


def video(seconds, size="480x270"):
    return ["-f", "lavfi", "-i", f"testsrc2=size={size}:rate=25:duration={seconds}",
            "-c:v", "mpeg4", "-q:v", "5"]


PDF = "fixture:four-pages.pdf"


def scenario(name, output, files, *, inputs=None, action="keep", concurrency=1,
             settings=None, cancel=None, racy=False, crashes=False, repeat=1):
    SCENARIOS.append({
        "id": name,
        "output_type": output,
        "settings": settings or {},
        "post_action": ACTIONS[action],
        "concurrency": concurrency,
        "files": files,
        # The order in which the jobs are registered.
        "order": inputs or list(files),
        "cancel": cancel or [],
        "racy": racy,
        "crashes": crashes,
        # A racy scenario is run this often in each recording run.
        "repeat": repeat,
    })


def cancel(job, when):
    return {"job": job, "when": when}


# Cancellation.
for action in ("delete", "archive"):
    scenario(f"cancel/ffmpeg-{action}", "Mp3", {"long.wav": tone(8)}, action=action,
             settings=REALTIME, cancel=[cancel(0, "converting")])
# The input is in the way of the output, so it is renamed before converting.
scenario("cancel/ffmpeg-renamed-input", "Mp3", {"long.mp3": tone(8)}, action="delete",
         settings=REALTIME, cancel=[cancel(0, "converting")])
scenario("cancel/pdf-png-delete", "Png", {"four.pdf": PDF}, action="delete",
         cancel=[cancel(0, "second-page")])
scenario("cancel/pdf-jpg-archive", "Jpg", {"four.pdf": PDF}, action="archive",
         cancel=[cancel(0, "second-page")])
scenario("cancel/pdf-png-keep-second-job", "Png",
         {"four.pdf": PDF, "small.bmp": picture("64x48")}, cancel=[cancel(0, "second-page")])
# The cancel command of the original raises in this one: there is no PNG job.
scenario("cancel/gif-video", "Gif", {"clip.mp4": video(12)}, action="delete",
         cancel=[cancel(0, "indexing")], crashes=True)
scenario("cancel/gif-image-reading", "Gif", {"big.jpg": picture("6000x6000")}, action="delete",
         cancel=[cancel(0, "reading-image")])
scenario("cancel/gif-image-indexing", "Gif", {"big.jpg": picture("6000x6000")}, action="delete",
         cancel=[cancel(0, "indexing")])
# A queued job has no cancel button; the command is called all the same.
scenario("cancel/queued", "Mp3", {"first.wav": tone(3), "second.wav": tone(1, 880)},
         action="delete", settings=REALTIME, cancel=[cancel(1, "queued")])
for action in ("delete", "archive"):
    scenario(f"cancel/running-with-queued-{action}", "Mp3",
             {"long.wav": tone(8), "short.wav": tone(1, 880)}, action=action,
             settings=REALTIME, cancel=[cancel(0, "converting")])
scenario("cancel/one-of-two-running", "Mp3",
         {"long.wav": tone(8), "other.wav": tone(3, 880)}, action="delete", concurrency=2,
         settings=REALTIME, cancel=[cancel(0, "converting")])
# Both jobs have the same output; the second is cancelled before it starts.
for concurrency in (1, 2):
    # With two slots both run at once and the first is cancelled.
    scenario(f"cancel/same-stem-first-c{concurrency}", "Mp3",
             {"a.wav": tone(8), "a.flac": tone(1, 880)}, action="delete",
             concurrency=concurrency, settings=REALTIME,
             cancel=[cancel(0, "converting")], racy=concurrency > 1,
             repeat=4 if concurrency > 1 else 1)

# Several jobs at once, different names.
for action in ACTIONS:
    scenario(f"parallel/distinct-{action}", "Mp3",
             {"a.wav": tone(2), "b.flac": tone(1, 880)}, action=action, concurrency=2,
             settings=REALTIME)
    scenario(f"parallel/images-{action}", "Png",
             {"big.jpg": picture("4000x4000"), "small.bmp": picture("1500x1500")},
             action=action, concurrency=2)
# The lengths keep the ends of the jobs well apart.
FOUR = {"a.wav": tone(6), "b.wav": tone("0.5"), "c.wav": tone("1.5"), "d.wav": tone("2.5")}
for name, concurrency in (("two", 2), ("three", 3), ("default", 0), ("negative", -1),
                          ("more-than-jobs", 9)):
    scenario(f"queue/limit-{name}", "Mp3", FOUR, concurrency=concurrency, settings=REALTIME)
# `disc/` is on what both sides are told is a CD drive.
scenario("queue/cd-job-blocks-starts", "Mp3",
         {"disc/d.wav": tone("1.5"), "b.wav": tone("0.5", 660), "c.wav": tone("1.5", 880)},
         concurrency=3, settings=REALTIME)
scenario("queue/cd-job-starts-beside-others", "Mp3",
         {"a.wav": tone(4), "disc/d.wav": tone("1.5", 660), "c.wav": tone("0.5", 880)},
         concurrency=3, settings=REALTIME)

# Two inputs with the same stem, FFmpeg (K1).
SAME_STEM = {"a.wav": tone(3), "a.flac": tone(1, 880)}
for action in ACTIONS:
    scenario(f"collision/ffmpeg-one-at-a-time-{action}", "Mp3", SAME_STEM, action=action)
    # b.wav holds the second slot until a.wav has long created a.mp3.
    scenario(f"collision/ffmpeg-while-writing-{action}", "Mp3",
             {"a.wav": tone(4), "b.wav": tone("0.5", 660), "a.flac": tone(1, 880)},
             action=action, concurrency=2, settings=REALTIME)
    # The other way round: the first job is over when the second one starts.
    scenario(f"collision/ffmpeg-after-writing-{action}", "Mp3",
             {"a.wav": tone("0.5"), "b.wav": tone(3, 660), "a.flac": tone(1, 880)},
             inputs=["b.wav", "a.wav", "a.flac"], action=action, concurrency=2,
             settings=REALTIME)
    # Both started at once: whoever creates the file first wins.
    scenario(f"collision/ffmpeg-together-{action}", "Mp3", SAME_STEM, action=action,
             concurrency=2, settings=REALTIME, racy=True, repeat=4)
    scenario(f"collision/ffmpeg-together-unpaced-{action}", "Mp3", SAME_STEM, action=action,
             concurrency=2, racy=True, repeat=4)
# The renamed input frees the name that another job then takes.
for action in ("delete", "archive"):
    scenario(f"collision/renamed-input-{action}", "Mp3",
             {"a.mp3": tone(2), "a.wav": tone(1, 880)}, action=action)
    scenario(f"collision/renamed-input-last-{action}", "Mp3",
             {"a.wav": tone(1, 880), "a.mp3": tone(2)}, action=action)

# Two inputs with the same stem, ImageMagick (K2). The sizes tell the outputs
# apart.
BIG, SMALL = picture("4000x4000"), picture("1500x1500")
for action in ACTIONS:
    for concurrency in (1, 2):
        # Two processes then write one file at the same time: chance.
        chance = {"racy": True, "repeat": 4} if concurrency > 1 else {}
        scenario(f"collision/images-c{concurrency}-{action}", "Png",
                 {"a.jpg": BIG, "a.bmp": SMALL}, action=action, concurrency=concurrency,
                 **chance)
        scenario(f"collision/images-small-first-c{concurrency}-{action}", "Png",
                 {"a.bmp": SMALL, "a.jpg": BIG}, action=action, concurrency=concurrency,
                 **chance)


# Both are still writing when the second one gets to the output. The sizes
# decide who gets there first.
MID = picture("3000x3000")
for action in ACTIONS:
    for name, first, second in (("later", MID, BIG), ("earlier", BIG, MID)):
        scenario(f"collision/images-overlap-{name}-fails-{action}", "Png",
                 {"a.jpg": first, "a.bmp": second}, action=action, concurrency=2)
# Another output format, for the other wording of the failure.
scenario("collision/images-overlap-webp-output", "Webp", {"a.bmp": MID, "a.png": BIG},
         concurrency=2)


def settled(case, outcome):
    """The job reading a disc releases it just before it is reported done, so
    the job next in line can be seen starting first. Put such a `done` before
    that one start; scenarios.rs does the same."""
    events = outcome.get("events", [])
    for index, name in enumerate(case["order"]):
        done, following = f"done {index}", f"start {index + 1}"
        if name.startswith("disc/") and done in events:
            at = events.index(done)
            if at > 0 and events[at - 1] == following:
                events[at - 1], events[at] = events[at], events[at - 1]
    return outcome


def merge(spec_path, run_paths):
    golden = pathlib.Path(__file__).resolve().parents[1] / "golden" / "scenarios.json"
    spec = json.loads(pathlib.Path(spec_path).read_text(encoding="utf-8"))
    runs = [json.loads(pathlib.Path(path).read_text(encoding="utf-8-sig")) for path in run_paths]
    before = {}
    if golden.exists():
        before = {entry["id"]: entry for entry in
                  json.loads(golden.read_text(encoding="utf-8"))}
    unstable = []
    entries = []
    for case in spec:
        previous = before.get(case["id"])
        # Only outcomes of the very same scenario count.
        if previous and any(previous.get(key) != value for key, value in case.items()):
            previous = None
        outcomes = [outcome for run in runs for outcome in run.get(case["id"], [])]
        if not outcomes:
            if not previous:
                sys.exit(f"{case['id']}: not recorded")
            entries.append(previous)
            continue
        observed, samples = [], 0
        if previous and case["racy"]:
            observed, samples = list(previous["observed"]), previous["samples"]
        for outcome in outcomes:
            outcome = settled(case, outcome)
            samples += 1
            if outcome not in observed:
                observed.append(outcome)
        if len(observed) > 1 and not case["racy"]:
            unstable.append(case["id"])
        observed.sort(key=lambda outcome: json.dumps(outcome, sort_keys=True))
        if previous and not case["racy"] and previous["observed"] != observed:
            print(f"{case['id']}: differs from the earlier recording")
        entries.append({**case, "samples": samples, "observed": observed})
        print(f"{case['id']}: {len(observed)} outcome(s) in {samples} run(s)")
    if unstable:
        print("not marked racy, yet unstable: " + ", ".join(unstable), file=sys.stderr)
        sys.exit(1)
    text = json.dumps(entries, ensure_ascii=False, indent=1)
    golden.write_text(text + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    if sys.argv[1:] == ["spec"]:
        print(json.dumps(SCENARIOS, indent=1))
    elif len(sys.argv) > 3 and sys.argv[1] == "merge":
        merge(sys.argv[2], sys.argv[3:])
    else:
        sys.exit(__doc__)
