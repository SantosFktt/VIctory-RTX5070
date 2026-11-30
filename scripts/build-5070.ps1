# Builds VIctory for this PC (Ryzen 7 9800X3D + RTX 5070):
#   scripts\build-5070.ps1                       release (default)
#   scripts\build-5070.ps1 -Build release-zen5   fat LTO + -C target-cpu=znver5
#   scripts\build-5070.ps1 -Build diag          diagnostics build
#   scripts\build-5070.ps1 -Build diag-zen5     diagnostics + fat LTO + znver5
param(
    [ValidateSet('release', 'release-zen5', 'diag', 'diag-zen5')][string]$Build = 'release',
    [string]$Cpu = 'znver5'
)
$root = Split-Path $PSScriptRoot -Parent
$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }
Get-Process victory, victory_sm -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -like "$root\target\$Build\*" } | Stop-Process -Force
$old = $env:RUSTFLAGS
if ($Build -like '*-zen5') {
    $env:RUSTFLAGS = "-C target-cpu=$Cpu"
}
$watch = [Diagnostics.Stopwatch]::StartNew()
Push-Location $root
try {
    switch ($Build) {
        'release'      { & $cargo build --release --locked -p victory }
        'release-zen5' { & $cargo build --locked --profile release-zen5 -p victory }
        'diag'         { & $cargo build --locked --profile diag -p victory --features diagnostics }
        'diag-zen5'    { & $cargo build --locked --profile diag-zen5 -p victory --features diagnostics }
    }
    $ok = $LASTEXITCODE -eq 0
} finally {
    Pop-Location
    $env:RUSTFLAGS = $old
}
"{0} in {1:n0} s: {2}" -f $(if ($ok) { 'BUILT' } else { 'BUILD FAILED' }), $watch.Elapsed.TotalSeconds, "$root\target\$Build\victory.exe"
if (-not $ok) { exit 1 }
