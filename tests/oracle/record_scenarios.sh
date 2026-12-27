#!/bin/sh
# Record the original's behaviour on cancellation, concurrency and colliding
# file names into tests/golden/scenarios.json.
#
#   tests/oracle/record_scenarios.sh [runs] [work dir] [filter]
#
# Every scenario is recorded `runs` times (3 by default); see scenarios.py for
# what has to be the same each time. With `filter`, only the scenarios whose name
# contains it are recorded, and the others stay as they are. Run it under
# `taskset -c 0` too to see the outcomes of a busy machine.
# Needs: dotnet SDK 8, 64-bit Wine, python3.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
runs=${1:-3}
work=${2:-$(mktemp -d)}
filter=${3:-}
mkdir -p "$work"
work=$(cd "$work" && pwd)

win() { printf 'Z:%s' "$1" | tr / '\\'; }

# A clean environment: some inherited variables make wine64 abort on start.
run_wine() {
    env -i HOME="$HOME" PATH=/usr/bin:/bin LANG=C.UTF-8 WINEDEBUG=-all \
        WINEPREFIX="${WINEPREFIX:-$HOME/.wine64}" "${WINE:-/usr/lib/wine/wine64}" "$@"
}

dotnet publish "$here/Oracle.csproj" -c Release -o "$work/bin" \
    -p:NoWarn=NU1901%3BNU1902%3BNU1903 --nologo -v quiet

mkdir -p "$work/fixtures" "$work/disc"
cp "$repo/tests/golden/fixtures/four-pages.pdf" "$work/fixtures/"
python3 "$here/scenarios.py" spec >"$work/spec.json"

results=
i=1
while [ "$i" -le "$runs" ]; do
    echo "recording run $i of $runs"
    (cd "$work/bin" && run_wine Oracle.exe scenarios "$(win "$work/spec.json")" \
        "$(win "$work/run-$i.json")" "$(win "$work/disc")" $filter)
    results="$results $work/run-$i.json"
    i=$((i + 1))
done

# Unquoted on purpose: one argument per run.
python3 "$here/scenarios.py" merge "$work/spec.json" $results
echo "work directory: $work"
