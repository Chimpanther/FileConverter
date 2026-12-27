#!/bin/sh
# Re-record tests/golden/probe.json from the original C# sources.
# Needs: dotnet SDK 8, Wine (64-bit), python3.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../.." && pwd)
work=${PROBE_WORK:-$(mktemp -d)}
wine=${WINE:-/usr/lib/wine/wine64}

mkdir -p "$work/src"
cp "$here/Probe.csproj" "$here/Program.cs" "$work/src/"
dotnet publish "$work/src/Probe.csproj" -c Release -o "$work/bin" -p:RepoRoot="$repo" --nologo -v quiet
python3 "$here/generate_cases.py" >"$work/cases.json"

win() { printf 'Z:%s' "$1" | tr / '\\'; }
cd "$work/bin"
env -i HOME="$HOME" PATH=/usr/bin:/bin LANG=C.UTF-8 WINEDEBUG=-all \
    WINEPREFIX="${WINEPREFIX:-$work/wineprefix}" \
    "$wine" Probe.exe "$(win "$work/cases.json")" "$(win "$work/results.json")"

python3 - "$work/cases.json" "$work/results.json" "$here/../golden/probe.json" <<'PY'
import json, sys
cases = json.load(open(sys.argv[1], encoding="utf-8"))
results = json.load(open(sys.argv[2], encoding="utf-8-sig"))
merged = [{**case, "expected": results[case["id"]]} for case in cases]
with open(sys.argv[3], "w", encoding="utf-8", newline="\n") as out:
    json.dump(merged, out, indent=1)
    out.write("\n")
print(f"recorded {len(merged)} cases")
PY
