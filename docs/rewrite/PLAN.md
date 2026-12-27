# Rust rewrite: plan

Goal: a standalone native Windows x64 replacement for the C#/.NET
FileConverter (end state A). No .NET runtime in the product. The C# sources
stay in the repository until the owner approves their removal.

## Parity contract

- **Unit of parity.** (1) One conversion job: preset plus input path to
  output files, their decoded content, job state and side effects. (2) One
  settings file: bytes in to normalised model and bytes out. (3) One Explorer
  selection: menu tree and command line. (4) One process invocation: arguments
  to windows shown, side effects and exit code.
- **Acceptable differences.** Log wording, timing, progress granularity,
  window pixels, encoder nondeterminism (container metadata, encoder build
  identifiers), intermediate temp file names.
- **Unacceptable differences.** Output names and locations, FFmpeg arguments,
  decoded media properties, settings XML structure and values, menu content
  and order, command line grammar, exit codes, deletion or moving of user
  files, registry locations other programs rely on.
- **Measurement.** `tests/golden/` recorded from the original sources by
  `tests/oracle/`, replayed by `cargo test`; media differential runs
  (`tests/differential/`) comparing outputs of the original and the port.

## Phases

| Phase | Content | Exit criterion |
|---|---|---|
| 1 Discovery | Inventory, behaviour map, parity matrix | Matrix complete |
| 2 Characterisation | Oracle, golden files, fixtures | Golden files recorded from original code |
| 3 Implementation | Core, settings, engines, queue, Windows layer, shell, app, installer | All crates build for Windows x64 and pass golden tests |
| 4 Verification | Differential media runs, Wine runtime tests, Windows tests, benchmarks, audits | Every matrix row has evidence or a stated blocker |
| 5 Completion | Matrix review, .NET dependency check, release instructions | Owner sign-off |

## Constraints

- No push, pull request, release or publication without explicit approval.
- No behaviour change hidden inside the port. Every intended difference is in
  `DECISIONS.md`.
