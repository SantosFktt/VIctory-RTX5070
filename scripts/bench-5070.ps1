# Runs the title once per setting, in the prison, without focus (VICTORY_KEYS), and prints the
# mean of the last frame-rate lines of each run. Diagnostics build.
#   scripts\bench-5070.ps1 -Sets 'VICTORY_X=1', 'VICTORY_Y=2;VICTORY_Z=3' [-Seconds 400]
param([string[]]$Sets = @(''), [int]$Seconds = 400, [string]$Build = 'diag')
$root = Split-Path $PSScriptRoot
foreach ($set in $Sets) {
    Stop-Process -Name victory, victory_sm -Force -ErrorAction SilentlyContinue
    Start-Sleep 3
    $envs = 'VICTORY_KEYS=60:Enter,75:Enter,90:Enter,105:Enter'
    if ($set) { $envs = "$envs;$set" }
    $args = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'play-5070.ps1'), '-Build', $Build, '-Env', $envs)
    Start-Process powershell -ArgumentList $args -WindowStyle Minimized
    Start-Sleep $Seconds
    $log = Get-ChildItem (Join-Path $root 'logs\run-*.log') | Sort-Object LastWriteTime | Select-Object -Last 1
    $lines = Select-String -Path $log.FullName -Pattern ' fps, ([\d.]+) ms/frame.*?(\d+) draws/frame' | Select-Object -Last 8
    $ms = @(); $draws = @()
    foreach ($l in $lines) { $ms += [double]$l.Matches[0].Groups[1].Value; $draws += [double]$l.Matches[0].Groups[2].Value }
    $m = if ($ms) { ($ms | Measure-Object -Average).Average } else { 0 }
    $d = if ($draws) { ($draws | Measure-Object -Average).Average } else { 0 }
    '{0,-60} {1,6:N1} ms {2,5:N1} fps {3,6:N0} draws  {4}' -f $(if ($set) { $set } else { '(base)' }), $m, $(if ($m) { 1000 / $m } else { 0 }), $d, $log.Name
}
Stop-Process -Name victory, victory_sm -Force -ErrorAction SilentlyContinue
