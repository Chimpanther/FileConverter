# Rust rewrite: progress log

## 2026-12-27

- Phase 1: inventory of all source files, formats, presets, integrations and
  quirks (six parallel reviewers plus a completeness review).
- Phase 2: oracle built from the unmodified C# sources, run as a Windows x64
  program under Wine. Recorded 1673 unit-level cases and 62 real conversions.
  Commit `732eefb`.
- Phase 3 started: `fc-core` complete, 1723 comparisons, 0 differences.
  Commit `dfa767f`.
- Phase 3 completed: settings, string tables, engine and queue, Windows layer,
  Explorer extension, command line and Slint application, installer and release
  tools (commits `442d367` to `83fb10a`, then `7b75a04` and `dd10fc4`).
- Acceptance check at `dd10fc4`, all on Linux with Wine 9. Every evidence run
  listed in `PARITY.md` was repeated from a fresh clone: native and Windows
  target tests, 25 ignored engine tests, 39 Explorer checks, the registry test,
  the media differential (116 cases, no unexpected difference), the installer
  scenarios (68 checks), golden re-recording from the C# sources, the release
  build, format and lint. The staged payload (270 PE files) has no .NET
  dependency. The application was also driven with xdotool under Xvfb.
- `PARITY.md` rewritten with a status, evidence and remaining gap per row, and
  rows added for behaviour that had none. No code was changed.
- Open, needing code: C16 (CD eject and drive open errors), A13 (session end),
  A14 (automatic proxy configuration), W12 (three unloadable ImageMagick
  libraries), and the racy assertion in `crates/fc-shell/tests/menu.rs`.
- Open, not code: W09 (signing), W11 (README and change log), owner questions
  O1 to O4 in `DECISIONS.md`, and every "Needs Windows" entry. Phase 4 is not
  complete until those Windows checks have run.
- The open code items were then checked against the original. C16 was not a
  gap: the original never receives the eject notification and reports a drive
  it cannot open as not ready (K12, K13). A13 (session end), A14 (automatic
  proxy configuration), W12 (unloadable libraries) and the racy menu recording
  were fixed, with tests. Verified under Wine only.
- Image conversions were up to 29 times slower than the original under Wine,
  mostly from the `magick -monitor` output on a Windows pipe. It now goes
  through a temporary file (12 MP PNG to JPG: 26.8 s before, 2.9 s after).
- A review of the session end, proxy and process changes led to: the next proxy
  or the fixed settings when a script's proxy is unreachable, `Registry.xml`
  saved before waiting for conversions, no message box while the session ends,
  and a listener that may be dropped from its own handler.
- The package was rebuilt and the installer test passed again. `HANDOVER.md`
  lists the release blockers.
- A fact and completeness check of the documents led to a last round.
  Cancellation, parallel jobs and colliding names were recorded from the
  original (66 scenarios) and replayed on the port. One deterministic
  difference was found and fixed: two image jobs writing one file at the same
  time both succeeded (D13). The input type categories collapse again, and the
  intended differences that only code comments described are now V14 to V22.
  Independent reviews of the round led to further fixes, the last of them a job
  that would have hung if a shared image conversion panicked. Verified under
  Wine only.
