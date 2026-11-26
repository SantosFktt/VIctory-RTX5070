# One measuring round: closes the game, builds the diag build, starts the game (play-5070.ps1),
# presses Enter (= A) past the profile screen, waits in the world, then prints the averages.
#   scripts\measure.ps1                  build, run, measure
#   scripts\measure.ps1 -NoBuild -Env 'VICTORY_X=1;VICTORY_Y=2'
# (-Env, not a hashtable: `powershell -File` passes every argument as text.)
#   scripts\measure.ps1 -Build diag-zen5 (the build for this PC's processor, scripts\build-5070.ps1)
#   scripts\measure.ps1 -Play '-Mine -Resolution 720'   (switches of play-5070.ps1)
param([switch]$NoBuild, [int]$Seconds = 150, [string]$Env = '',
    [ValidateSet('diag', 'diag-zen5')][string]$Build = 'diag', [string]$Play = '')
$root = Split-Path $PSScriptRoot
# (Passed on to play-5070.ps1: play.ps1 clears every VICTORY_* variable it does not set.)
if ($Env) { Write-Host "env $Env" }
Write-Host "build $Build"
Get-Process victory -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep 3
if (-not $NoBuild -and $Build -eq 'diag-zen5') {
    $out = & "$root\scripts\build-5070.ps1" 2>&1
    if (-not ($out -match '^BUILT')) { $out | Select-Object -Last 20; Write-Host 'BUILD FAILED'; return }
} elseif (-not $NoBuild) {
    $cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
    Push-Location $root
    $out = & $cargo build --locked --profile diag -p victory --features diagnostics 2>&1
    Pop-Location
    $errors = $out | Select-String -Pattern '^error' -Context 0,6
    if ($errors) { $errors | ForEach-Object { $_.ToString() }; Write-Host 'BUILD FAILED'; return }
}
$before = Get-ChildItem "$root\logs\*.log" -ErrorAction SilentlyContinue | Measure-Object | Select-Object -ExpandProperty Count
$args = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "$root\scripts\play-5070.ps1", '-Build', $Build)
if ($Env) { $args += @('-Env', "`"$Env`"") }
if ($Play) { $args += @($Play -split '\s+' | Where-Object { $_ }); Write-Host "play $Play" }
Start-Process powershell -ArgumentList $args -WindowStyle Minimized
Start-Sleep 90
# Enter until the world draws (over 1,000 draws a frame), at most 4 minutes.
$deadline = (Get-Date).AddMinutes(4)
while ((Get-Date) -lt $deadline) {
    $p = Get-Process victory -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $p) { Write-Host 'THE GAME CLOSED'; break }
    if ($p.MainWindowTitle -match '(\d+) draws/frame' -and [int]$matches[1] -gt 1000) { break }
    & "$root\scripts\shot.ps1" -Out "$env:TEMP\victory-shot.png" -Enter 1 | Out-Null
    Start-Sleep 8
}
Start-Sleep $Seconds
$log = (Get-ChildItem "$root\logs\*.log" | Sort-Object LastWriteTime | Select-Object -Last 1).FullName
& "$root\scripts\shot.ps1" -Out "$env:TEMP\victory-shot.png"
function Last($pattern, $n = 4) {
    Select-String $log -Pattern $pattern | Select-Object -Last $n | ForEach-Object {
        $l = $_.Line; $at = $l.IndexOf('victory_'); if ($at -lt 0) { $at = 0 }; $l.Substring($at)
    }
}
"log: $log"
$fps = @(Select-String $log -Pattern 'victory_gpu::host: ([\d.]+) fps, ([\d.]+) ms/frame.*?(\d+) draws/frame, dropped (\d+) without a host pipeline \((\d+) being made\) and (\d+) indirect' |
    Select-Object -Last 20 | ForEach-Object {
        $g = $_.Matches[0].Groups
        [pscustomobject]@{ fps = [double]$g[1].Value; ms = [double]$g[2].Value; draws = [double]$g[3].Value
            dropped = [double]$g[4].Value; indirect = [double]$g[6].Value
            gpu = $(if ($_.Line -match '([\d.]+) on the GPU') { [double]$matches[1] } else { 0 })
            prep = $(if ($_.Line -match '\(([\d.]+) preparing') { [double]$matches[1] } else { 0 }) }
    })
if ($fps.Count) {
    $avg = { param($p) [math]::Round(($fps | Measure-Object -Property $p -Average).Average, 1) }
    $sorted = $fps.fps | Sort-Object
    $median = $sorted[[int][math]::Floor($sorted.Count / 2)]
    "AVERAGE last $($fps.Count): fps $(& $avg 'fps') (median $median)  ms $(& $avg 'ms') (GPU $(& $avg 'gpu'), preparing $(& $avg 'prep'))  draws $(& $avg 'draws')  dropped $(& $avg 'dropped')  indirect-dropped $(& $avg 'indirect')"
}
Last 'display mode reported to the title|title window fitted|presenting to a window' 3
Last 'fresh tables per frame' 3
Last 'without a host pipeline:' 8 | ForEach-Object { $_.Substring(0, [math]::Min(160, $_.Length)) }
Last 'dynamic descriptor slots refused' 1
Select-String $log -Pattern 'dynamic slots: [^;]+' | Select-Object -Last 3 | ForEach-Object { $_.Matches[0].Value }
Last '(?i)device (removed|lost)|panicked|TDR' 3
$p = Get-Process victory -ErrorAction SilentlyContinue | Select-Object -First 1
if ($p) { "running: $($p.MainWindowTitle)  private $([math]::Round($p.PrivateMemorySize64/1GB,1)) GB" } else { 'not running' }
