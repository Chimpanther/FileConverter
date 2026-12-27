#!/bin/sh
# Performance and memory: original conversion code against the port, and the
# port's own figures. See docs/rewrite/BENCHMARKS.md for method and results.
#
#   tests/bench/run.sh <work dir> [bench.py options]
#
# <work dir> is disposable (builds, inputs, a Wine prefix, results) and needs
# about 3 GB. tools/build-release.sh must have produced
# target/package/x86_64-pc-windows-gnu (or set PACKAGE).
#
# Linux only, as root (control groups v1: memory, cpuacct), with 64-bit Wine,
# Xvfb, libX11, mingw-w64, the .NET SDK 8, Python 3 and the Rust target
# x86_64-pc-windows-gnu. Wine is not Windows: nothing measured here is a
# Windows figure. Run it on an otherwise idle machine; it takes more than an
# hour, most of it the port's image conversions.
#
#   tests/bench/run.sh /tmp/fc-bench                      everything
#   tests/bench/run.sh /tmp/fc-bench --only single --filter MP3
set -eu

[ $# -ge 1 ] || { sed -n '2,19p' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
mkdir -p "$1"
work=$(cd "$1" && pwd)
shift
package=${PACKAGE:-$repo/target/package/x86_64-pc-windows-gnu}
[ -f "$package/stage/FileConverter.exe" ] || { echo "no package in $package" >&2; exit 1; }

(cd "$here/port" && CARGO_TARGET_DIR="$work/target-port" \
    cargo build --quiet --release --locked --target x86_64-pc-windows-gnu)
# Intermediate files stay out of the checkout.
dotnet publish "$here/original/Bench.csproj" -c Release -o "$work/original-bin" --nologo -v quiet \
    -p:BaseIntermediateOutputPath="$work/original-obj/" -p:BaseOutputPath="$work/original-build/"

python3 -B "$here/bench.py" --work "$work" --package "$package" "$@"
python3 -B "$here/report.py" "$work/results.json" >"$work/tables.md"
python3 -B "$here/sizes.py" --package "$package" --work "$work" >"$work/sizes.md"
echo "tables: $work/tables.md $work/sizes.md"
