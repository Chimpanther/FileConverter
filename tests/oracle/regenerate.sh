#!/bin/sh
# Rebuild the oracle from the original C# sources and re-record tests/golden/.
# Needs: dotnet SDK 8, Wine (64-bit), python3. See README.md.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
work=${ORACLE_WORK:-$(mktemp -d)}
wine=${WINE:-/usr/lib/wine/wine64}

win() { printf 'Z:%s' "$1" | tr / '\\'; }

# A clean environment: some inherited variables make wine64 abort on start.
run_wine() {
    env -i HOME="$HOME" PATH=/usr/bin:/bin LANG=C.UTF-8 WINEDEBUG=-all \
        WINEPREFIX="${WINEPREFIX:-$work/wineprefix}" "$wine" "$@"
}

dotnet publish "$here/Oracle.csproj" -c Release -o "$work/bin" \
    -p:NoWarn=NU1901%3BNU1902%3BNU1903 --nologo -v quiet

python3 "$here/generate_cases.py" >"$work/cases.json"
python3 "$here/generate_cases.py" e2e "$(win "$repo/tests/golden/fixtures")" "$(win "$work/e2e-outputs")" >"$work/e2e.json"

cd "$work/bin"
run_wine Oracle.exe "$(win "$work/cases.json")" "$(win "$work/results.json")"
run_wine Oracle.exe "$(win "$work/e2e.json")" "$(win "$work/e2e-results.json")"

python3 "$here/merge_golden.py" "$work/cases.json" "$work/results.json" "$work/e2e.json" "$work/e2e-results.json"
echo "work directory: $work"
