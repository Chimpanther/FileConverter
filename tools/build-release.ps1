# Build the binaries and the MSI, and print their SHA-256.
#
#   tools\build-release.ps1 [--target TRIPLE] [--out DIR] [--wixl PATH] [--skip-build]
#
# The work is in tools/release.py, which build-release.sh runs as well.
# Needs: cargo with the chosen Windows target, Python 3.9+, tar with zstd
# support and wixl (msitools). See docs/rewrite/RELEASE.md.
$ErrorActionPreference = 'Stop'

$python = $null
foreach ($name in 'python3', 'python', 'py') {
    $found = Get-Command $name -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($found) {
        # Windows has "python" aliases that only open the Store. Windows
        # PowerShell turns their message on stderr into a terminating error.
        try {
            & $found.Source -c 'import sys; sys.exit(sys.version_info < (3, 9))' 2>$null
            if ($LASTEXITCODE -eq 0) { $python = $found.Source; break }
        } catch {
            continue
        }
    }
}
if (-not $python) {
    Write-Error 'build-release.ps1: Python 3.9 or later not found'
}

& $python -B (Join-Path $PSScriptRoot 'release.py') @args
exit $LASTEXITCODE
