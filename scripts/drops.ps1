# Boat-scene run (Series X 1080p + DLSS quality, -NoMenu) with Windows memory counters each second.
# Takes a mid-cutscene shot (~45s after world entry, Cal's shirt) and a final shot at end of Seconds,
# writes <Out>.csv, and always closes victory.exe.
param(
    [ValidateSet('release', 'release-zen5', 'diag', 'diag-zen5')][string]$Build = 'release',
    [string]$Env = '',
    [string]$Play = '',
    [int]$Seconds = 240,
    [switch]$Focus,
    [Parameter(Mandatory)][string]$Out
)
$root = Split-Path $PSScriptRoot -Parent
# .NET (Bitmap.Save in shot.ps1) resolves relative paths against the process directory, not
# PowerShell's: a relative -Out made the mid-scene shot throw, and the finally closed the game.
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
$outDir = Split-Path $Out -Parent
if ($outDir) { New-Item -ItemType Directory -Force $outDir | Out-Null }
function Stop-Game {
    Get-Process victory, victory_sm -ErrorAction SilentlyContinue | ForEach-Object { taskkill /F /T /PID $_.Id 2>$null | Out-Null }
    for ($i = 0; $i -lt 30 -and (Get-Process victory, victory_sm -ErrorAction SilentlyContinue); $i++) { Start-Sleep 1 }
}
Stop-Game
$envArg = $Env
if ($envArg -notmatch 'VICTORY_KEYS=') {
    $keys = 'VICTORY_KEYS=30:Enter,40:Enter,50:Enter,60:Enter,70:Enter,85:Enter'
    $envArg = if ($envArg) { "$envArg;$keys" } else { $keys }
}
$args = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "$root\scripts\play-5070.ps1", '-Build', $Build, '-NoMenu', '-Env', $envArg)
if ($Play) { $args += @($Play -split '\s+' | Where-Object { $_ }) }
# Load VicWin in a child scope so dot-sourcing shot.ps1 does not overwrite $Out!
& { . "$root\scripts\shot.ps1" -Out "$env:TEMP\victory-shot-init.png" | Out-Null }
$launchTime = Get-Date
Start-Process powershell -ArgumentList $args -WindowStyle Minimized
$rows = New-Object System.Collections.Generic.List[string]
$rows.Add('utc,hard_in_s,page_reads_s,faults_s,avail_mb,commit_mb,ws_mb,priv_mb,compressed_mb')
$prev = Get-CimInstance Win32_PerfRawData_PerfOS_Memory
$world = $null
$mid1Shot = $false
$mid2Shot = $false
$lastFocusTry = [datetime]::MinValue
$lastFocusState = $null
$start = Get-Date
$enterUntil = $start.AddMinutes(5.5)
function Get-LatestLogDraws([datetime]$since) {
    $lf = Get-ChildItem "$root\logs\run-*.log" -ErrorAction SilentlyContinue |
        Where-Object { $_.LastWriteTime -ge $since.AddSeconds(-5) } |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $lf) { return 0 }
    try {
        $fs = [IO.File]::Open($lf.FullName, 'Open', 'Read', 'ReadWrite')
        $sr = [IO.StreamReader]::new($fs)
        $txt = $sr.ReadToEnd()
        $sr.Close(); $fs.Close()
        $m = [regex]::Matches($txt, '(\d+) draws/frame')
        if ($m.Count -gt 0) { return [int]$m[$m.Count - 1].Groups[1].Value }
    } catch { }
    return 0
}
try {
    while ($true) {
        Start-Sleep -Milliseconds 1000
        $cur = Get-CimInstance Win32_PerfRawData_PerfOS_Memory
        $dt = ($cur.Timestamp_PerfTime - $prev.Timestamp_PerfTime) / $cur.Frequency_PerfTime
        $p = Get-Process victory, victory_sm -ErrorAction SilentlyContinue | Select-Object -First 1
        $ws = if ($p) { [int]($p.WorkingSet64 / 1MB) } else { 0 }
        $pv = if ($p) { [int]($p.PrivateMemorySize64 / 1MB) } else { 0 }
        $mc = Get-Process -Name 'Memory Compression' -ErrorAction SilentlyContinue | Select-Object -First 1
        $cm = if ($mc) { [int]($mc.WorkingSet64 / 1MB) } else { -1 }
        if ($dt -gt 0) {
            $rows.Add(('{0},{1:F0},{2:F0},{3:F0},{4},{5},{6},{7},{8}' -f (Get-Date).ToUniversalTime().ToString('o'),
                (($cur.PagesInputPersec - $prev.PagesInputPersec) / $dt), (($cur.PageReadsPersec - $prev.PageReadsPersec) / $dt),
                (($cur.PageFaultsPersec - $prev.PageFaultsPersec) / $dt), $cur.AvailableMBytes, [int]($cur.CommittedBytes / 1MB), $ws, $pv, $cm))
        }
        $prev = $cur
        $now = Get-Date
        if (($now - $start).TotalSeconds -gt 60 -and -not $p) { 'THE GAME CLOSED'; break }
        if (-not $world -and ($now - $start).TotalSeconds -gt 20) {
            $title = ''
            if ($p) {
                $gw = [VicWin]::FindGameWindow([uint32]$p.Id)
                $title = [VicWin]::GetTitle($gw)
            }
            $draws = 0
            if ($title -match '(\d+) draws/frame') { $draws = [int]$matches[1] }
            elseif ([int]($now - $start).TotalSeconds % 3 -eq 0) { $draws = Get-LatestLogDraws $launchTime }
            if ($draws -gt 1000) {
                $world = $now
                "world at $($now.ToString('HH:mm:ss')) (draws=$draws)"
            } elseif ($now -lt $enterUntil -and [int]($now - $start).TotalSeconds % 8 -eq 0) {
                & "$root\scripts\shot.ps1" -Out "$env:TEMP\victory-shot.png" -Enter 1 | Out-Null
            }
        }
        if ($Focus -and $world -and $p) {
            $gw = [VicWin]::FindGameWindow([uint32]$p.Id)
            if ($gw -ne [IntPtr]::Zero) {
                $isFg = [VicWin]::GetForegroundWindow() -eq $gw
                if ($lastFocusTry -eq [datetime]::MinValue -or (-not $isFg -and ($now - $lastFocusTry).TotalSeconds -ge 10)) {
                    $ok = [VicWin]::FocusWindow($gw)
                    $lastFocusTry = $now
                    if ($lastFocusState -ne $ok) {
                        $lastFocusState = $ok
                        "focus: $ok"
                    }
                } elseif ($isFg -and $lastFocusState -eq $false) {
                    $lastFocusState = $true
                    "focus: True"
                }
            }
        }
        if ($world -and -not $mid1Shot -and ($now - $world).TotalSeconds -ge 35) {
            $mid1Shot = $true
            & "$root\scripts\shot.ps1" -Out "${Out}-mid1.png" | Out-Null
        }
        if ($world -and -not $mid2Shot -and ($now - $world).TotalSeconds -ge 80) {
            $mid2Shot = $true
            & "$root\scripts\shot.ps1" -Out "${Out}-mid2.png" | Out-Null
        }
        if ($world -and ($now - $world).TotalSeconds -gt $Seconds) { break }
        if (($now - $start).TotalMinutes -gt 15) { 'TIMEOUT'; break }
    }
    $rows | Set-Content -Encoding utf8 "$Out.csv"
    & "$root\scripts\shot.ps1" -Out "$Out.png" | Out-Null
    $log = (Get-ChildItem "$root\logs\run-*.log" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1).FullName
    "log: $log"
} finally {
    Stop-Game
    if (Get-Process victory, victory_sm -ErrorAction SilentlyContinue) { 'game still running' } else { 'game closed' }
}
