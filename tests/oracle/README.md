# Differential-test oracle

`Oracle.csproj` compiles the **original, unmodified** C# sources of FileConverter
with small stubs (`Stubs.cs`) for UI, Office, CD and shell types, runs the cases
from `generate_cases.py` and records what the original code did in
`tests/golden/*.json`. The Rust test-suite replays those files, so running the
Rust tests needs neither .NET nor Wine.

```sh
tests/oracle/regenerate.sh
```

Requirements: .NET SDK 8, 64-bit Wine, Python 3. Linux only has to cross-build;
the oracle itself runs as a Windows x64 program so that path, registry and
`System.IO` semantics are Windows semantics.

## Cancellation, several jobs at once, colliding names

```sh
tests/oracle/record_scenarios.sh [runs] [work dir] [filter]
```

drives the original `ConversionService` and jobs through the scenarios of
`scenarios.py` (`Scenarios.cs`), three times by default, each scenario in a
process of its own, and writes `tests/golden/scenarios.json`. A recording of
three runs takes about half an hour under Wine. A scenario that is not marked
racy must come out the same every time; a racy one keeps every outcome ever
recorded for it. A third argument records only the scenarios whose name
contains it and leaves the others as they are; recording under `taskset -c 0`
or `-c 0,1` shows outcomes that an idle machine rarely does. The points at
which jobs are cancelled are states of the conversion, not times, and FFmpeg is
held to real time (`-af arealtime`) where the order of events matters. Inputs
are kept short because the original never reads the progress FFmpeg writes to
its standard output.

The port replays them with
`cargo test -p fc-engine --target x86_64-pc-windows-gnu --test scenarios -- --ignored`
(`crates/fc-engine/tests/scenarios.rs`; needs `FC_BACKENDS`).

## What the oracle cannot tell us

- It runs on .NET 8, the product runs on .NET Framework 4.8. Known differences
  that matter here are listed in `docs/rewrite/PARITY.md`.
- Wine is not Windows. Explorer behaviour, COM registration, MSI and Office
  automation are not covered by these cases.
- UI behaviour (XAML) is not executed. A cancel is the command the button is
  bound to, and an exception from it ends the recording process.
