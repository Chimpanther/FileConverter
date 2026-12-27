# Rust rewrite: progress log

## 2026-12-27

- Phase 1: inventory of all source files, formats, presets, integrations and
  quirks (six parallel reviewers plus a completeness review).
- Phase 2: oracle built from the unmodified C# sources, run as a Windows x64
  program under Wine. Recorded 1673 unit-level cases and 62 real conversions.
  Commit `732eefb`.
- Phase 3 started: `fc-core` complete, 1723 comparisons, 0 differences.
  Commit `dfa767f`.
