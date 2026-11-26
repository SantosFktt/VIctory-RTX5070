# Builds VIctory for this PC: the diag build (with the diagnostics feature, like every
# measured build) for the Ryzen 7 9800X3D (Zen 5: AVX-512, -C target-cpu=znver5), with the
# whole program optimized as one (profile diag-zen5 in Cargo.toml: fat LTO, one codegen unit).
# The result is target\diag-zen5\victory.exe; play-5070.ps1 / measure.ps1 run it with -Build zen5.
# It runs only on a processor with the same instructions (Zen 4/5): not for other PCs.
#   scripts\build-5070.ps1            build
#   scripts\build-5070.ps1 -Cpu native
param([string]$Cpu = 'znver5')
$root = Split-Path $PSScriptRoot
$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
# A running victory.exe from this folder keeps its file locked.
Get-Process victory -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -like "$root\target\diag-zen5\*" } | Stop-Process -Force
$old = $env:RUSTFLAGS
$env:RUSTFLAGS = "-C target-cpu=$Cpu"
$watch = [Diagnostics.Stopwatch]::StartNew()
Push-Location $root
try {
    & $cargo build --locked --profile diag-zen5 -p victory --features diagnostics
    $ok = $LASTEXITCODE -eq 0
} finally {
    Pop-Location
    $env:RUSTFLAGS = $old
}
"{0} in {1:n0} s: {2}" -f $(if ($ok) { 'BUILT' } else { 'BUILD FAILED' }), $watch.Elapsed.TotalSeconds, "$root\target\diag-zen5\victory.exe"
