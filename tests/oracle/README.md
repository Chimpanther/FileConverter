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

## What the oracle cannot tell us

- It runs on .NET 8, the product runs on .NET Framework 4.8. Known differences
  that matter here are listed in `docs/rewrite/PARITY.md`.
- Wine is not Windows. Explorer behaviour, COM registration, MSI and Office
  automation are not covered by these cases.
- UI behaviour (XAML) is not executed.
