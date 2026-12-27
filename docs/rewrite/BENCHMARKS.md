# Rust rewrite: benchmarks

No measurements yet. See `PROGRESS.md`.

The original .NET Framework application cannot run in the Linux build
environment, so GUI startup time and working set of the original need a
Windows machine. Conversion throughput is dominated by FFmpeg and
ImageMagick, which can be compared directly.
