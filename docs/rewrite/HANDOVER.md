# Rust rewrite: handover

## State

Branch `dev/nifty-feynman-s1mygh`, local commits only. Nothing pushed.

## Resume

1. Read `PROGRESS.md`, then `PARITY.md` for open rows.
2. `cargo test` replays the golden files.
3. `tests/oracle/regenerate.sh` re-records them from the C# sources (needs the
   .NET 8 SDK and 64-bit Wine).

## Environment notes

- `wine64` aborts in the cloud container unless started with a clean
  environment (`env -i`); `regenerate.sh` does this.
- `.gitignore` excludes `bin/`, so do not use `src/bin/` in Rust crates.
