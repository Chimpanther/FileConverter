#!/bin/sh
# Differential media test: the port's engine against the original's outputs.
#
#   tests/differential/run.sh <backends> <original outputs> <work dir> [filter]
#
# <backends>         tools/fetch-backends.py output (ffmpeg.exe, gsdll64.dll, magick/)
# <original outputs> the files the original produced: the e2e-outputs directory
#                    of `ORACLE_WORK=<dir> tests/oracle/regenerate.sh` (which
#                    also re-records tests/golden/), completed with
#                    `tests/differential/record.sh <that directory>`
# <work dir>         disposable; port outputs, logs and results.json go here
#
# Needs: the x86_64-pc-windows-gnu target with mingw, 64-bit Wine, and on Linux
# ffmpeg, ffprobe, Ghostscript and Python with numpy and Pillow (AVIF capable).
# Wine is not Windows: a pass here is not evidence about real Windows.
set -eu

[ $# -ge 3 ] || { sed -n '2,17p' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
backends=$(cd "$1" && pwd)
original=$(cd "$2" && pwd)
mkdir -p "$3"
work=$(cd "$3" && pwd)
filter=${4:-}

win() { printf 'Z:%s' "$1" | tr / '\\'; }

if [ -z "${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER:-}" ]; then
    # A clean environment: some inherited variables make wine64 abort on start.
    cat >"$work/wine.sh" <<EOF
#!/bin/sh
exec env -i HOME="$HOME" PATH=/usr/bin:/bin LANG=C.UTF-8 WINEDEBUG=-all \\
    WINEPREFIX="${WINEPREFIX:-$HOME/.wine64}" "${WINE:-/usr/lib/wine/wine64}" "\$@"
EOF
    chmod +x "$work/wine.sh"
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER="$work/wine.sh"
fi

cd "$repo"
cargo test --quiet -p fc-engine --target x86_64-pc-windows-gnu --test differential -- \
    "$(win "$backends")" "$(win "$repo/tests/golden/fixtures")" "$(win "$work")" $filter

# -I: the outputs being read are data, never an import path.
python3 -I "$here/compare.py" "$work" "$original" "$filter" \
    "$repo/tests/golden/run.json" "$here/extra.json"
