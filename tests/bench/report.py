"""results.json (bench.py) as Markdown tables: median, then minimum to maximum.

    python3 report.py DIR/results.json
"""

import json
import statistics
import sys

MIB = 1024 * 1024


def number(value):
    if value >= 100:
        return f"{value:.0f}"
    return f"{value:.1f}" if value >= 10 else f"{value:.2f}"


def spread(values, scale=1.0):
    values = [v / scale for v in values]
    if len(values) == 1:
        return f"{number(values[0])}"
    return f"{number(statistics.median(values))} ({number(min(values))}-{number(max(values))})"


def median(values):
    return statistics.median(values)


def ratio(port, original):
    return f"{port / original:.2f}x"


def table(title, header, rows):
    print(f"\n## {title}\n")
    print("| " + " | ".join(header) + " |")
    print("|" + "---|" + "---:|" * (len(header) - 1))
    for row in rows:
        print("| " + " | ".join(str(cell) for cell in row) + " |")


def walls(runs):
    return [r["wall_ms"] for r in runs]


def inner(runs):
    return [r["iterations"][0]["ms"] for r in runs]


def noop(data):
    names = {"floor": "Empty C program (Wine alone)", "original": "Original harness (.NET 8)",
             "port": "Port harness (Rust)"}
    table("Start and exit, no conversion",
          ["Program", "wall ms", "CPU ms", "peak anon MiB", "peak PSS MiB", "n"],
          [[names[key], spread(walls(v["time"])), spread([r["cpu_ms"] for r in v["time"]]),
            spread([r["peak_anon"] for r in v["memory"]], MIB),
            spread([r["peak_pss"] for r in v["memory"]], MIB),
            f"{len(v['time'])} / {len(v['memory'])}"]
           for key, v in data.items()])


def single(data):
    rows = []
    for name, record in data.items():
        o, p = record["original"], record["port"]
        rows.append([name, spread(walls(o["cold"])), spread(walls(p["cold"])),
                     ratio(median(walls(p["cold"])), median(walls(o["cold"]))),
                     f"{len(o['cold'])}"])
    table("One job in a new process: wall time of the whole process, ms",
          ["Job", "original", "port", "port / original", "n"], rows)

    rows = []
    for name, record in data.items():
        o, p = record["original"], record["port"]
        warm_o, warm_p = o["warm"], p["warm"]
        rows.append([name, spread(inner(o["cold"])), spread(inner(p["cold"])),
                     spread(warm_o), spread(warm_p), ratio(median(warm_p), median(warm_o)),
                     len(warm_o)])
    table("Conversion time inside the process, ms (runtime start excluded)",
          ["Job", "original, first", "port, first", "original, warm", "port, warm",
           "port / original, warm", "warm n"], rows)

    rows = []
    for name, record in data.items():
        o, p = record["original"], record["port"]
        size = lambda side: sum(side["cold"][0]["iterations"][0]["files"].values())
        rows.append([name,
                     spread([r["cpu_ms"] for r in o["cold"]]),
                     spread([r["cpu_ms"] for r in p["cold"]]),
                     spread([r["peak_anon"] for r in o["memory"]], MIB),
                     spread([r["peak_anon"] for r in p["memory"]], MIB),
                     spread([r["peak_pss"] for r in o["memory"]], MIB),
                     spread([r["peak_pss"] for r in p["memory"]], MIB),
                     size(o), size(p)])
    table("CPU time and peak memory of the process tree, one job in a new process",
          ["Job", "CPU ms, original", "CPU ms, port", "anon MiB, original", "anon MiB, port",
           "PSS MiB, original", "PSS MiB, port", "output bytes, original", "output bytes, port"],
          rows)


def batch(data):
    rows = []
    for name, record in data.items():
        o, p = record["original"], record["port"]
        rows.append([name, spread(inner(o["time"]), 1000), spread(inner(p["time"]), 1000),
                     ratio(median(inner(p["time"])), median(inner(o["time"]))),
                     spread([r["cpu_ms"] for r in o["time"]], 1000),
                     spread([r["cpu_ms"] for r in p["time"]], 1000),
                     len(o["time"])])
    table("Batches: queue time and CPU time, seconds",
          ["Batch", "original", "port", "port / original", "CPU, original", "CPU, port", "n"], rows)
    rows = []
    for name, record in data.items():
        o, p = record["original"], record["port"]
        rows.append([name,
                     spread([r["peak_anon"] for r in o["memory"]], MIB),
                     spread([r["peak_anon"] for r in p["memory"]], MIB),
                     spread([r["peak_pss"] for r in o["memory"]], MIB),
                     spread([r["peak_pss"] for r in p["memory"]], MIB),
                     len(o["memory"])])
    table("Batches: peak memory of the process tree, MiB",
          ["Batch", "anon, original", "anon, port", "PSS, original", "PSS, port", "n"], rows)


def monitor(data):
    rows = []
    for name, record in data.items():
        a, b = record["with -monitor"], record["without -monitor"]
        rows.append([name, spread([r["ms"] for r in a]), spread([r["ms"] for r in b]),
                     ratio(median([r["ms"] for r in a]), median([r["ms"] for r in b])),
                     a[0]["bytes"], round(median([r["reads"] for r in a])), len(a)])
    table("magick with its standard error on a pipe, ms",
          ["Conversion", "with -monitor", "without", "factor", "bytes written", "reads", "n"], rows)


def longjob(data):
    rows = [[name, *(", ".join("unfinished" if v is None else number(v / 1000)
                               for v in record[side]) for side in ("original", "port"))]
            for name, record in data.items()]
    table("A long encode, seconds", ["Job", "original", "port"], rows)


def app(data):
    rows = []
    for name, record in data.items():
        if not isinstance(record, dict):
            continue
        label = {"version": "FileConverter.exe --version", "floor": "Empty C program"}.get(name, name)
        rows.append([label, spread(walls(record["time"])),
                     spread([r["main_peak_rss"] for r in record["memory"]], MIB),
                     spread([r["peak_anon"] for r in record["memory"]], MIB),
                     spread([r["peak_pss"] for r in record["memory"]], MIB),
                     f"{len(record['time'])} / {len(record['memory'])}"])
    table("Port only: the application",
          ["Run", "wall ms", "peak RSS of the largest process MiB", "tree peak anon MiB",
           "tree peak PSS MiB", "n"], rows)
    if "window" in data:
        table("Port only: conversion window, from starting the process, ms",
              ["Run", "mapped", "painted", "n"],
              [[{"window": "WAV to MP3 job", "idle": "PNG to JPG job"}[key],
                spread([r["mapped_ms"] for r in data[key]]),
                spread([r["painted_ms"] for r in data[key]]), len(data[key])]
               for key in ("window", "idle")])
        idle = data["idle"]
        table("Port only: conversion window left open after its job, MiB",
              ["", "value", "n"],
              [[label, spread([r[key] for r in idle], MIB), len(idle)]
               for label, key in [("anonymous memory", "steady_anon"), ("PSS", "steady_pss")]])
        print(f"\nRenderer libraries in the process: {', '.join(idle[0]['modules']) or 'none'}")


def shell(data):
    rows = []
    for name, runs in data.items():
        first = [r["iterations"][0] for r in runs]
        warm = [median([i["initialize"] + i["query"] for i in r["iterations"][1:]]) for r in runs]
        rows.append([name, spread([r["load"] for r in runs]),
                     spread([i["initialize"] for i in first]), spread([i["query"] for i in first]),
                     spread([r["load"] + i["create"] + i["initialize"] + i["query"]
                             for r, i in zip(runs, first)]),
                     spread(warm), runs[0]["menu"]["command_ids"], len(runs)])
    table("Port only: shell extension, ms",
          ["Selection", "load DLL", "first Initialize", "first QueryContextMenu", "first menu, total",
           "later Initialize + Query", "command ids", "n"], rows)
    table("Port only: shell extension memory in the host, KiB added",
          ["Selection", "working set", "private bytes", "n"],
          [[name,
            spread([r["working_set"]["after_first_query"] - r["working_set"]["before_load"]
                    for r in runs], 1024),
            spread([r["private_bytes"]["after_first_query"] - r["private_bytes"]["before_load"]
                    for r in runs], 1024),
            len(runs)] for name, runs in data.items()])


def main():
    with open(sys.argv[1], encoding="utf-8") as stream:
        results = json.load(stream)
    print("Environment:")
    for key, value in results.get("environment", {}).get("host", {}).items():
        print(f"- {key}: {value}")
    for key, show in [("noop", noop), ("single", single), ("batch", batch), ("monitor", monitor),
                      ("longjob", longjob), ("app", app), ("shell", shell)]:
        if key in results:
            show(results[key])


if __name__ == "__main__":
    main()
