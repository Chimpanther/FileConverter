#!/usr/bin/env bash
# Build the binaries and the MSI, and print their SHA-256.
#
#   tools/build-release.sh [--target TRIPLE] [--out DIR] [--wixl PATH] [--skip-build]
#
# The work is in tools/release.py, which build-release.ps1 runs as well.
# Needs: cargo with the chosen Windows target, Python 3.9+, tar with zstd
# support and wixl (msitools). See docs/rewrite/RELEASE.md.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

for python in python3 python; do
    if command -v "$python" >/dev/null 2>&1; then
        exec "$python" -B "$here/release.py" "$@"
    fi
done
echo "build-release.sh: Python 3 not found" >&2
exit 1
