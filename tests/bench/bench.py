"""The benchmark scenarios. Run through run.sh, which builds what they need.

    python3 bench.py --work DIR --package DIR [--only noop,single,batch,monitor,longjob,app,shell]

DIR/results.json is updated after every scenario; report.py turns it into
tables. Original and port runs alternate, so that a disturbance on the host
falls on both.
"""

import argparse
import json
import os
import pathlib
import platform
import re
import shutil
import signal
import subprocess
import sys
import time

sys.dont_write_bytecode = True

from make_inputs import make_inputs  # noqa: E402
from measure import Runner, Unfinished, Wine, fresh, win  # noqa: E402

HERE = pathlib.Path(__file__).resolve().parent

# name, output type, input, processes (cold), iterations in one process (warm)
SINGLE = [
    ("WAV 180 s to MP3", "Mp3", "audio-180s.wav", 9, 9),
    ("WAV 180 s to FLAC", "Flac", "audio-180s.wav", 9, 9),
    ("MP4 720p 5 s to MP4", "Mp4", "video-720p-5s.mp4", 9, 7),
    ("MP4 360p 1 s to WebM", "Webm", "video-360p-1s.mp4", 7, 5),
    ("MP4 360p 3 s to GIF", "Gif", "video-360p-3s.mp4", 9, 7),
    ("PNG 160x120 to JPG", "Jpg", "small.png", 15, 15),
    ("PNG 12 MP to JPG", "Jpg", "photo-12mp.png", 9, 7),
    ("JPG 2 MP to PNG", "Png", "batch-img-01.jpg", 9, 7),
    ("JPG 12 MP to WebP", "Webp", "photo-12mp.jpg", 9, 7),
    ("PNG 2 MP to AVIF", "Avif", "photo-2mp.png", 7, 5),
    ("PNG 2 MP to PDF", "Pdf", "photo-2mp.png", 9, 7),
    ("PNG 2 MP to GIF", "Gif", "photo-2mp.png", 9, 7),
    ("PNG 1024x1024 to ICO", "Ico", "icon-1024.png", 9, 7),
    ("PDF 3 pages to PNG", "Png", "doc-3p.pdf", 7, 5),
]

# name, output type, input file names
BATCH = [
    ("8 JPG 1920x1080 to PNG", "Png", [f"batch-img-{i:02}.jpg" for i in range(1, 9)]),
    ("40 PNG 160x120 to JPG", "Jpg", [f"batch-small-{i:02}.png" for i in range(1, 41)]),
    ("8 WAV 30 s to MP3", "Mp3", [f"batch-aud-{i}.wav" for i in range(1, 9)]),
]
CONCURRENCY = [1, 2, 4]
BATCH_PROCESSES = 5
MEMORY_PROCESSES = 5

def wait_for_idle():
    """Waits until the host is quiet (under 8 % busy over two seconds), so that
    other work on it does not end up in the figures."""
    def ticks():
        values = [int(v) for v in pathlib.Path("/proc/stat").read_text().split("\n")[0].split()[1:9]]
        return sum(values), values[3] + values[4]

    for _ in range(60):
        total, idle = ticks()
        time.sleep(2)
        total_after, idle_after = ticks()
        if (idle_after - idle) / max(1, total_after - total) > 0.92:
            return
        print("waiting for an idle host", flush=True)
        time.sleep(10)
    raise RuntimeError("the host does not become idle")


def repetitions(first_ms, cold, warm, memory):
    """(cold processes, warm iterations, memory runs) for a job whose slower
    side took `first_ms`: slow jobs get fewer."""
    if first_ms > 20000:
        return 3, 2, 1
    if first_ms > 8000:
        return 5, 3, 3
    return cold, warm, memory
SIDES = ("original", "port")


class Bench:
    def __init__(self, arguments, wine):
        self.work = pathlib.Path(arguments.work).resolve()
        self.package = pathlib.Path(arguments.package).resolve()
        self.stage = self.package / "stage"
        self.wine = wine
        self.runner = Runner(wine, self.work)
        self.inputs = self.work / "inputs"
        self.spec_path = self.work / "spec.json"
        self.out_path = self.work / "out.json"
        self.results_path = self.work / "results.json"
        self.results = (json.loads(self.results_path.read_text())
                        if self.results_path.is_file() else {})
        self.engine = self.work / "target-port/x86_64-pc-windows-gnu/release/engine.exe"
        self.shell = self.engine.with_name("shell.exe")
        self.original = self.work / "original-bin/Bench.exe"

    def save(self, section, key, value):
        self.results.setdefault(section, {})[key] = value
        self.results_path.write_text(json.dumps(self.results, indent=1))

    # ---------------------------------------------------------------- hosts

    def command(self, side, mode):
        if side == "original":
            return [win(self.original), mode]
        return [win(self.engine), mode]

    def convert(self, side, output_type, inputs, iterations, concurrency=0, mode="single",
                sample=False, timeout=600):
        workdir = fresh(self.work / "jobs")
        self.spec_path.write_text(json.dumps({
            "mode": mode,
            "output_type": output_type,
            "inputs": [win(self.inputs / name) for name in inputs],
            "workdir": win(workdir),
            "iterations": iterations,
            "concurrency": concurrency,
        }))
        self.out_path.unlink(missing_ok=True)
        arguments = [*self.command(side, "run"), win(self.spec_path), win(self.out_path)]
        if side == "port":
            arguments.append(win(self.stage))
        result = self.runner.run(arguments, sample=sample, timeout=timeout)
        result["iterations"] = json.loads(self.out_path.read_text())["iterations"]
        for iteration in result["iterations"]:
            if not iteration["ok"]:
                raise RuntimeError(f"{side} {output_type} {inputs[0]}: {iteration['errors']}")
        return result

    # ---------------------------------------------------------------- sections

    def noop(self):
        floor = self.compile_floor()
        for name, arguments in [("floor", [win(floor)]),
                                ("original", self.command("original", "noop")),
                                ("port", self.command("port", "noop"))]:
            print("noop", name, flush=True)
            wait_for_idle()
            self.runner.run(arguments)
            self.save("noop", name, {
                "time": [self.runner.run(arguments) for _ in range(21)],
                "memory": [self.runner.run(arguments, sample=True) for _ in range(7)],
            })

    def compile_floor(self):
        """An empty Windows program: what Wine itself costs."""
        source = self.work / "floor.c"
        source.write_text("int main(void) { return 0; }\n")
        target = self.work / "floor.exe"
        subprocess.run(["x86_64-w64-mingw32-gcc", "-O2", "-s", "-o", str(target), str(source)],
                       check=True)
        return target

    def single(self, pattern):
        for name, output_type, source, cold, warm in SINGLE:
            if not re.search(pattern, name):
                continue
            print(name, flush=True)
            wait_for_idle()
            record = {side: {"cold": [], "memory": []} for side in SIDES}
            # One run of each to warm the file cache; not recorded.
            first = [self.convert(side, output_type, [source], 1)["wall_ms"] for side in SIDES]
            cold, warm, memory = repetitions(max(first), cold, warm, MEMORY_PROCESSES)
            for index in range(cold):
                for side in SIDES if index % 2 == 0 else SIDES[::-1]:
                    record[side]["cold"].append(self.convert(side, output_type, [source], 1))
            for side in SIDES:
                # The first iteration carries the runtime's one-time costs.
                run = self.convert(side, output_type, [source], warm + 1)
                record[side]["warm"] = [i["ms"] for i in run["iterations"][1:]]
            for index in range(memory):
                for side in SIDES:
                    record[side]["memory"].append(
                        self.convert(side, output_type, [source], 1, sample=True))
            self.save("single", name, record)

    def batch(self, pattern):
        for name, output_type, sources in BATCH:
            if not re.search(pattern, name):
                continue
            for concurrency in CONCURRENCY:
                print(name, "concurrency", concurrency, flush=True)
                wait_for_idle()
                record = {side: {"time": [], "memory": []} for side in SIDES}
                first = [self.convert(side, output_type, sources, 1, concurrency, "batch")
                         ["wall_ms"] for side in SIDES]
                processes, _, memory = repetitions(max(first), BATCH_PROCESSES, 0, 3)
                for index in range(processes):
                    for side in SIDES if index % 2 == 0 else SIDES[::-1]:
                        record[side]["time"].append(self.convert(
                            side, output_type, sources, 1, concurrency, "batch"))
                for index in range(memory):
                    for side in SIDES:
                        record[side]["memory"].append(self.convert(
                            side, output_type, sources, 1, concurrency, "batch", sample=True))
                self.save("batch", f"{name}, {concurrency} at a time", record)

    def longjob(self):
        """One encode that runs longer than the original can stand here."""
        record = {}
        for side in SIDES:
            record[side] = []
            for _ in range(3):
                try:
                    run = self.convert(side, "Mp4", ["video-720p-15s.mp4"], 1, timeout=120)
                    record[side].append(run["iterations"][0]["ms"])
                except Unfinished:
                    record[side].append(None)
        self.save("longjob", "MP4 720p 15 s to MP4, limit 120 s", record)

    def monitor(self):
        """magick -monitor through a pipe, as the port's engine runs it."""
        executable = self.engine.with_name("magick_pipe.exe")
        for label, source in [("PNG 160x120 to JPG", "small.png"),
                              ("PNG 2 MP to JPG", "photo-2mp.png"),
                              ("PNG 12 MP to JPG", "photo-12mp.png")]:
            print("monitor", label, flush=True)
            wait_for_idle()
            directory = fresh(self.work / "jobs")
            self.out_path.unlink(missing_ok=True)
            self.runner.run([win(executable), win(self.out_path), "5",
                             win(self.stage / "magick/bin/magick.exe"), win(self.inputs / source),
                             win(directory / "out.jpg")])
            self.save("monitor", label, json.loads(self.out_path.read_text()))

    # ---------------------------------------------------------------- port only

    def settings_directory(self):
        return self.wine.prefix / "drive_c/users/root/AppData/Local/FileConverter"

    def install(self):
        """What the installer leaves for the application and the extension:
        the registry value and the user settings written by post-install."""
        self.wine.run(["reg", "add", r"HKCU\Software\FileConverter", "/v", "Path", "/t", "REG_SZ",
                       "/d", win(self.stage / "FileConverter.exe"), "/f"],
                      stdout=subprocess.DEVNULL)
        shutil.rmtree(self.settings_directory(), ignore_errors=True)
        self.wine.output([win(self.stage / "FileConverter.exe"), "--post-install-init"])
        # Xvfb has no window manager. Managed windows would then make Wine wait
        # two seconds for one whenever a window is closed.
        self.wine.run(["reg", "add", r"HKCU\Software\Wine\X11 Driver", "/v", "Managed", "/t",
                       "REG_SZ", "/d", "N", "/f"], stdout=subprocess.DEVNULL)

    def configure(self, exit_when_finished):
        path = self.settings_directory() / "Settings.user.xml"
        text = path.read_text(encoding="utf-8-sig")
        # No network access from a benchmark, and a defined exit behaviour.
        for element, value in [("CheckUpgradeAtStartup", "false"),
                               ("ExitApplicationWhenConversionsFinished",
                                "true" if exit_when_finished else "false"),
                               ("DurationBetweenEndOfConversionsAndApplicationExit", "0")]:
            replacement = f"<{element}>{value}</{element}>"
            text, count = re.subn(f"<{element}>[^<]*</{element}>", replacement, text)
            if count == 0:
                text = text.replace("</Settings>", f"    {replacement}\r\n</Settings>")
        path.write_text(text, encoding="utf-8", newline="")

    def app(self):
        wait_for_idle()
        self.install()
        executable = win(self.stage / "FileConverter.exe")
        floor = self.compile_floor()

        for name, arguments in [("version", [executable, "--version"]), ("floor", [win(floor)])]:
            self.runner.run(arguments)
            self.save("app", name, {
                "time": [self.runner.run(arguments) for _ in range(31)],
                "memory": [self.runner.run(arguments, sample=True) for _ in range(9)],
            })

        def arguments_for(source):
            directory = fresh(self.work / "jobs")
            shutil.copyfile(self.inputs / source, directory / source)
            preset = "To Mp3" if source.endswith(".wav") else "To Jpg"
            return [executable, "--conversion-preset", preset, win(directory / source)]

        # The whole life of the process for one small job, window included.
        self.configure(exit_when_finished=True)
        for label, source, result in [("PNG 160x120 to JPG", "small.png", "small.jpg"),
                                      ("WAV 30 s to MP3", "batch-aud-1.wav", "batch-aud-1.mp3")]:
            self.runner.run(arguments_for(source))
            times = []
            for _ in range(9):
                times.append(self.runner.run(arguments_for(source)))
                if not (self.work / "jobs" / result).is_file():
                    raise RuntimeError("the application did not convert")
            self.save("app", f"start to exit, {label}", {
                "time": times,
                "memory": [self.runner.run(arguments_for(source), sample=True)
                           for _ in range(MEMORY_PROCESSES)],
            })

        self.configure(exit_when_finished=False)
        self.window_start(arguments_for)

    def window_start(self, arguments_for):
        from measure import Sampler
        from window import Screen

        screen = Screen(self.wine.environment["DISPLAY"])
        for name, source in [("window", "audio-180s.wav"), ("idle", "small.png")]:
            records = []
            for index in range(16):
                arguments = arguments_for(source)
                known = set(screen.windows())
                sampler = Sampler(self.runner.groups) if name == "idle" else None
                with open(self.runner.log, "wb") as output:
                    started = time.monotonic()
                    process = self.runner.popen(arguments, output)
                    mapped, painted, size = screen.wait_for_window(known, started)
                record = {"mapped_ms": mapped, "painted_ms": painted, "size": size}
                if name == "idle":
                    time.sleep(3)
                    sampler.finish()
                    record.update(self.steady_memory())
                    record["peak_anon"] = sampler.anon
                    record["peak_pss"] = sampler.pss
                    record["modules"] = self.graphics_modules(process.pid)
                self.runner.groups.kill()
                process.wait()
                if painted is None:
                    raise RuntimeError(f"no window: {self.runner.log.read_bytes()[-2000:]!r}")
                if index:  # the first run fills caches
                    records.append(record)
                if name == "idle" and len(records) == MEMORY_PROCESSES:
                    break
                time.sleep(0.3)
            self.save("app", name, records)

    def steady_memory(self):
        from measure import command_name, field

        pss = 0
        processes = {}
        for pid in self.runner.groups.pids():
            try:
                pss += field(f"/proc/{pid}/smaps_rollup", b"Pss:")
                processes[command_name(pid)] = field(f"/proc/{pid}/status", b"VmRSS:")
            except OSError:
                pass
        anon = 0
        for line in (self.runner.groups.memory / "memory.stat").read_text().splitlines():
            if line.startswith(("total_rss ", "total_shmem ")):
                anon += int(line.split()[1])
        return {"steady_pss": pss, "steady_anon": anon, "steady_processes": processes}

    def graphics_modules(self, pid):
        """Which renderer is in the process: OpenGL or software only."""
        try:
            maps = pathlib.Path(f"/proc/{pid}/maps").read_text()
        except OSError:
            return []
        return sorted({m for m in re.findall(r"[^/\s]+$", maps, re.M)
                       if re.search(r"opengl|libGL|d3d|swrast|gallium|llvm", m, re.I)})

    def shell_extension(self):
        wait_for_idle()
        self.install()
        self.configure(exit_when_finished=False)
        directory = fresh(self.work / "selection")
        names = {
            "one JPG file": ["photo.jpg"],
            "one file of each category": ["a.wav", "b.mp4", "c.jpg", "d.pdf", "e.docx", "f.xlsx",
                                          "g.pptx", "h.gif", "i.cda", "j.vob"],
        }
        for files in names.values():
            for name in files:
                (directory / name).write_bytes(b"x")
        dll = win(self.stage / "FileConverterExtension.dll")
        for label, files in names.items():
            arguments = [win(self.shell), dll, win(self.out_path), "21",
                         *(win(directory / name) for name in files)]
            runs = []
            self.runner.run(arguments)
            for _ in range(15):
                self.out_path.unlink(missing_ok=True)
                process = self.runner.run(arguments)
                runs.append({**json.loads(self.out_path.read_text()), "wall_ms": process["wall_ms"]})
            self.save("shell", label, runs)

    def environment(self):
        def output(*command):
            return subprocess.run(command, capture_output=True, text=True,
                                  cwd=HERE, check=False).stdout.strip()

        def windows_tool(*arguments):
            return self.wine.output(list(arguments))

        cpu = next((line.split(":", 1)[1].strip()
                    for line in pathlib.Path("/proc/cpuinfo").read_text().splitlines()
                    if line.startswith("model name")), "?")
        self.save("environment", "host", {
            "date": time.strftime("%Y-%m-%d"),
            "kernel": platform.release(),
            "cpu": cpu,
            "processors": os.cpu_count(),
            "wine": windows_tool("--version"),
            "rustc": output("rustc", "-V"),
            "dotnet": output("dotnet", "--version"),
            "commit": output("git", "rev-parse", "--short", "HEAD"),
            "ffmpeg": windows_tool(win(self.stage / "ffmpeg.exe"), "-version").splitlines()[0],
            "magick": windows_tool(win(self.stage / "magick/bin/magick.exe"),
                                   "-version").splitlines()[0],
            "load_at_start": os.getloadavg()[0],
        })


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--work", required=True)
    parser.add_argument("--package", required=True, help="tools/build-release.sh output")
    parser.add_argument("--only", default="noop,single,batch,monitor,longjob,app,shell")
    parser.add_argument("--filter", default="", help="regular expression on job names")
    arguments = parser.parse_args()
    work = pathlib.Path(arguments.work).resolve()
    # So that stopping the script also stops what it started.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))

    read_end, write_end = os.pipe()
    xvfb = subprocess.Popen(["Xvfb", "-displayfd", str(write_end), "-screen", "0", "1280x1024x24",
                             "-nolisten", "tcp"], pass_fds=[write_end],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    os.close(write_end)
    display = ":" + os.read(read_end, 16).decode().strip()
    wine = Wine(work / "prefix", display=display)
    bench = None
    try:
        wine.start()
        bench = Bench(arguments, wine)
        print("inputs", flush=True)
        make_inputs(wine, bench.stage / "ffmpeg.exe", bench.inputs)
        bench.environment()
        sections = arguments.only.split(",")
        if "noop" in sections:
            bench.noop()
        if "single" in sections:
            bench.single(arguments.filter)
        if "batch" in sections:
            bench.batch(arguments.filter)
        if "monitor" in sections:
            bench.monitor()
        if "longjob" in sections:
            bench.longjob()
        if "app" in sections:
            bench.app()
        if "shell" in sections:
            bench.shell_extension()
    finally:
        if bench:
            bench.runner.close()
        wine.stop()
        xvfb.terminate()
        xvfb.wait()


if __name__ == "__main__":
    main()
