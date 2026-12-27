#!/bin/sh
# Record the original's behaviour on the cases of extra_cases.py.
#
#   tests/differential/record.sh <original outputs> [work dir]
#
# Writes extra.json next to this script and the original's output files below
# <original outputs>/run/, beside those of tests/oracle/regenerate.sh. Unlike
# that script it leaves tests/golden/ alone. Needs the .NET SDK 8, 64-bit Wine
# and python3.
set -eu

[ $# -ge 1 ] || { sed -n '2,10p' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
mkdir -p "$1"
original=$(cd "$1" && pwd)
work=${2:-$(mktemp -d)}
mkdir -p "$work"
work=$(cd "$work" && pwd)

win() { printf 'Z:%s' "$1" | tr / '\\'; }

dotnet publish "$repo/tests/oracle/Oracle.csproj" -c Release -o "$work/bin" \
    -p:NoWarn=NU1901%3BNU1902%3BNU1903 --nologo -v quiet

python3 "$here/extra_cases.py" cases "$(win "$repo/tests/golden/fixtures")" "$(win "$original")" >"$work/cases.json"

cd "$work/bin"
# A clean environment: some inherited variables make wine64 abort on start.
env -i HOME="$HOME" PATH=/usr/bin:/bin LANG=C.UTF-8 WINEDEBUG=-all \
    WINEPREFIX="${WINEPREFIX:-$HOME/.wine64}" "${WINE:-/usr/lib/wine/wine64}" \
    Oracle.exe "$(win "$work/cases.json")" "$(win "$work/results.json")"

python3 "$here/extra_cases.py" merge "$work/cases.json" "$work/results.json" "$here/extra.json"
