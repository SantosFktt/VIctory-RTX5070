# Averages of a VICTORY_AB run, phase by phase and then by which switches were on: fps,
# draws, draws dropped (all, and indirect "prepare failed"), tables asked and refused.
# Phases with under 1,000 draws a frame (menus, loading) are left out.
#   scripts\ab-summary.ps1                 (the newest log in logs\)
#   scripts\ab-summary.ps1 -Log logs\run-....log
param([string]$Log = '')
$root = Split-Path $PSScriptRoot
if (-not $Log) { $Log = (Get-ChildItem "$root\logs\run-*.log" | Sort-Object LastWriteTime | Select-Object -Last 1).FullName }
function New-Bucket { @{ fps = @(); dropped = @(); indirect = @(); asked = @(); refused = @(); prepare = @() } }
$bucket = New-Bucket
$phases = @()
# (Shared: the game may still be writing it.)
$stream = [System.IO.FileStream]::new($Log, 'Open', 'Read', 'ReadWrite')
$reader = [System.IO.StreamReader]::new($stream)
$lines = while ($null -ne ($l = $reader.ReadLine())) { $l }
$reader.Dispose()
foreach ($line in $lines) {
    if ($line -match 'victory_gpu::host: ([\d.]+) fps, ([\d.]+) ms/frame.*?(\d+) draws/frame, dropped (\d+) without a host pipeline \((\d+) being made\) and (\d+) indirect') {
        $bucket.fps += [double]$matches[1]; $bucket.dropped += [double]$matches[4]; $bucket.indirect += [double]$matches[6]
    } elseif ($line -match 'dynamic slots: (\d+) tables asked, (\d+) refused') {
        $bucket.asked += [double]$matches[1]; $bucket.refused += [double]$matches[2]
    } elseif ($line -match 'dropped ([\d.]+)/frame without a host pipeline: indirect kind \d+: prepare failed') {
        $bucket.prepare += [double]$matches[1]
    } elseif ($line -match 'A/B phase (\d+) bits (\d+) on \[([^\]]*)\]: (\d+) frames, mean ([\d.]+) ms, median ([\d.]+), p90 ([\d.]+), (\d+) draws') {
        $avg = { param($xs) if ($xs.Count) { [math]::Round(($xs | Measure-Object -Average).Average, 1) } else { $null } }
        $phases += [pscustomobject]@{
            phase = [int]$matches[1]; on = $matches[3]; frames = [int]$matches[4]
            mean_ms = [double]$matches[5]; median_ms = [double]$matches[6]; p90_ms = [double]$matches[7]; draws = [int]$matches[8]
            dropped = & $avg $bucket.dropped; indirect = & $avg $bucket.indirect
            # (one line per kind of draw dropped: the sum per report is what a frame lost)
            prepare = if ($bucket.prepare.Count) { [math]::Round(($bucket.prepare | Measure-Object -Sum).Sum / [math]::Max(1, $bucket.fps.Count), 1) } else { $null }
            asked = & $avg $bucket.asked; refused = & $avg $bucket.refused
        }
        $bucket = New-Bucket
    }
}
"log: $Log"
$kept = $phases | Where-Object { $_.draws -ge 1000 }
$kept | Format-Table phase, on, frames, mean_ms, median_ms, p90_ms, draws, dropped, indirect, prepare, asked, refused -AutoSize | Out-String -Width 200
'By switches on:'
$kept | Group-Object on | ForEach-Object {
    $g = $_.Group
    $m = { param($p) [math]::Round(($g | Where-Object { $null -ne $_.$p } | Measure-Object -Property $p -Average).Average, 1) }
    [pscustomobject]@{ on = if ($_.Name) { $_.Name } else { '(none)' }; phases = $g.Count
        mean_ms = & $m 'mean_ms'; median_ms = & $m 'median_ms'; p90_ms = & $m 'p90_ms'; draws = & $m 'draws'
        dropped = & $m 'dropped'; indirect = & $m 'indirect'; prepare = & $m 'prepare'; asked = & $m 'asked'; refused = & $m 'refused' }
} | Format-Table -AutoSize | Out-String -Width 200
