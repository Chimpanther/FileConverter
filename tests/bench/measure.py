"""Running a command under Wine and measuring its whole process tree.

Each measured run is put into its own memory and cpuacct control groups
(cgroup v1, needs root), so every process Wine starts for it is counted,
whoever its parent is. The Wine services and the wineserver run outside.

* wall:  from starting the command to its exit
* cpu:   user plus system time of every process in the group
* anon:  peak of the group's anonymous plus shared memory, sampled every
         millisecond (no page cache, nothing counted twice)
* pss:   peak of the sum of the processes' proportional set sizes, sampled
         about every 10 ms (includes mapped images and files)
"""

import os
import pathlib
import shutil
import signal
import subprocess
import tempfile
import threading
import time

CGROUP = pathlib.Path("/sys/fs/cgroup")


class Unfinished(RuntimeError):
    """A run that was killed at its time limit."""


def win(path):
    return "Z:" + str(path).replace("/", "\\")


class Wine:
    """A disposable prefix with a persistent server and running services."""

    def __init__(self, prefix, loader="/usr/lib/wine/wine64", server="/usr/lib/wine/wineserver64",
                 display=None):
        self.prefix = pathlib.Path(prefix)
        self.loader = loader
        self.server = server
        self.environment = {
            "HOME": os.environ.get("HOME", "/root"),
            "PATH": "/usr/bin:/bin",
            "LANG": "C.UTF-8",
            "WINEPREFIX": str(self.prefix),
            "WINEDEBUG": "-all",
            # A crash ends the process instead of opening the debugger.
            "WINEDLLOVERRIDES": "winemenubuilder.exe,winedbg.exe=d",
        }
        if display:
            self.environment["DISPLAY"] = display
        self.keeper = None

    def run(self, arguments, **options):
        options.setdefault("check", True)
        return subprocess.run([self.loader, *arguments], env=self.environment,
                              stdin=subprocess.DEVNULL, **options)

    def start(self):
        if not (self.prefix / "system.reg").is_file():
            # No Mono or Gecko download prompts. Not for later runs: with
            # mscoree disabled, Wine cannot load .NET assemblies at all.
            environment = {**self.environment,
                           "WINEDLLOVERRIDES": "mscoree,mshtml,winemenubuilder.exe=d"}
            subprocess.run([self.loader, "wineboot", "-i"], env=environment, check=True,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            subprocess.run([self.server, "-w"], env=environment, check=False)
        subprocess.run([self.server, "-p"], env=self.environment, check=True)
        # A process with a window that stays, so that the desktop and the
        # services are not started anew, inside the measured group, by a run.
        self.keeper = subprocess.Popen([self.loader, "notepad"], env=self.environment,
                                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                       stderr=subprocess.DEVNULL)
        time.sleep(5)

    def output(self, arguments):
        """What a command prints. Through a file: a service started on the way
        keeps a pipe open long after the command has ended."""
        with tempfile.TemporaryFile() as output:
            self.run(arguments, stdout=output, stderr=subprocess.DEVNULL, timeout=120)
            output.seek(0)
            return output.read().decode("utf-8", "replace").strip()

    def stop(self):
        if self.keeper:
            self.keeper.kill()
            self.keeper.wait()
            self.keeper = None
        # Only the server of this prefix.
        subprocess.run([self.server, "-k"], env=self.environment, check=False)


class Groups:
    def __init__(self):
        name = f"fcbench-{os.getpid()}"
        self.memory = CGROUP / "memory" / name
        self.cpu = CGROUP / "cpuacct" / name
        self.memory.mkdir(exist_ok=True)
        self.cpu.mkdir(exist_ok=True)

    def pids(self):
        return [int(line) for line in (self.memory / "cgroup.procs").read_text().split()]

    def kill(self):
        """Ends every process of the measured run (all of them ours)."""
        deadline = time.monotonic() + 30
        while self.pids():
            for pid in self.pids():
                try:
                    os.kill(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            if time.monotonic() > deadline:
                raise RuntimeError("processes of a measured run do not end")
            time.sleep(0.01)

    def settle(self):
        """Waits for stragglers, so that runs do not overlap. Returns the names
        of processes that had to be killed."""
        deadline = time.monotonic() + 10
        while self.pids():
            if time.monotonic() > deadline:
                left = [command_name(pid) for pid in self.pids()]
                self.kill()
                return left
            time.sleep(0.005)
        return []

    def close(self):
        self.kill()
        self.memory.rmdir()
        self.cpu.rmdir()


def command_name(pid):
    try:
        return pathlib.Path(f"/proc/{pid}/comm").read_text().strip()
    except OSError:
        return "?"


def field(path, key):
    with open(path, "rb") as stream:
        for line in stream:
            if line.startswith(key):
                return int(line.split()[1]) * 1024
    return 0


class Sampler:
    def __init__(self, groups):
        self.groups = groups
        self.stop = threading.Event()
        self.anon = 0
        self.pss = 0
        self.processes = {}
        self.threads = [threading.Thread(target=self.sample_group),
                        threading.Thread(target=self.sample_processes)]
        for thread in self.threads:
            thread.start()

    def sample_group(self):
        path = self.groups.memory / "memory.stat"
        descriptor = os.open(path, os.O_RDONLY)
        try:
            while not self.stop.is_set():
                total = 0
                for line in os.pread(descriptor, 8192, 0).split(b"\n"):
                    if line.startswith((b"total_rss ", b"total_shmem ")):
                        total += int(line.split()[1])
                self.anon = max(self.anon, total)
                time.sleep(0.001)
        finally:
            os.close(descriptor)

    def sample_processes(self):
        while not self.stop.is_set():
            total = 0
            for pid in self.groups.pids():
                try:
                    total += field(f"/proc/{pid}/smaps_rollup", b"Pss:")
                    peak = field(f"/proc/{pid}/status", b"VmHWM:")
                except (OSError, ValueError):
                    continue
                name = command_name(pid)
                self.processes[name] = max(self.processes.get(name, 0), peak)
            self.pss = max(self.pss, total)
            time.sleep(0.008)

    def finish(self):
        self.stop.set()
        for thread in self.threads:
            thread.join()


class Runner:
    def __init__(self, wine, log_directory):
        self.wine = wine
        self.groups = Groups()
        self.log = pathlib.Path(log_directory) / "last-run.log"

    def popen(self, arguments, output, environment=None):
        """Starts `wine arguments` inside the control groups."""
        enter = 'echo $$ > "$1" && echo $$ > "$2" && shift 2 && exec "$@"'
        return subprocess.Popen(
            ["/bin/sh", "-c", enter, "sh", str(self.groups.memory / "cgroup.procs"),
             str(self.groups.cpu / "cgroup.procs"), self.wine.loader, *arguments],
            env={**self.wine.environment, **(environment or {})},
            stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT)

    def run(self, arguments, sample=False, timeout=900):
        if self.groups.pids():
            raise RuntimeError("the measurement group is not empty")
        (self.groups.cpu / "cpuacct.usage").write_text("0")
        with open(self.log, "wb") as output:
            sampler = Sampler(self.groups) if sample else None
            started = time.monotonic()
            process = self.popen(arguments, output)
            expired = threading.Event()
            timer = threading.Timer(timeout, lambda: (expired.set(), self.groups.kill()))
            timer.start()
            # wait4 gives the peak resident size of the process itself.
            _, status, usage = os.wait4(process.pid, 0)
            wall = time.monotonic() - started
            timer.cancel()
            process.returncode = os.waitstatus_to_exitcode(status)
            left = self.groups.settle()
            if sampler:
                sampler.finish()
        result = {
            "wall_ms": wall * 1000,
            "cpu_ms": int((self.groups.cpu / "cpuacct.usage").read_text()) / 1e6,
            "exit": process.returncode,
            "main_peak_rss": usage.ru_maxrss * 1024,
        }
        if left:
            result["killed_stragglers"] = left
        if sampler:
            result.update(peak_anon=sampler.anon, peak_pss=sampler.pss, processes=sampler.processes)
        if expired.is_set():
            raise Unfinished(f"{arguments} did not finish within {timeout} s")
        if process.returncode != 0:
            raise RuntimeError(f"{arguments} exited with {process.returncode}: "
                               f"{self.log.read_bytes()[-2000:]!r}")
        return result

    def close(self):
        self.groups.close()


def fresh(directory):
    directory = pathlib.Path(directory)
    if directory.exists():
        shutil.rmtree(directory)
    directory.mkdir(parents=True)
    return directory
