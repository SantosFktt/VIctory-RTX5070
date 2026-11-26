# Starts the title tuned for this PC: Ryzen 7 9800X3D (8 cores / 16 threads, one CCD,
# so no fast/slow core split), GeForce RTX 5070 12 GB, 32 GB of RAM.
#   scripts\play-5070.ps1                     (game_scarlett_master.exe in victory.toml's game_dir)
#   scripts\play-5070.ps1 -Exe <path of game_scarlett_master.exe>
# -Safe / -RayTracing / -Build / -More as in play.ps1 (-Build diag-zen5: scripts\build-5070.ps1).
# Indirect dispatches past 65,535 groups run as asked (VICTORY_INDIRECT_WIDE=2): on the
# 7900 XTX that ended the blocky patches. The RTX 5070 (driver 621.40) runs every group once
# (`card_runs_wide_indirect_dispatches` with VICTORY_INDIRECT_WIDE=2, 2026-11-25).
# -NoWide cuts them at 65,535 again.
param(
    [string]$Exe = '',
    [switch]$Safe,
    [switch]$RayTracing,
    [switch]$NoWide,
    [ValidateSet('diag', 'diag-zen5', 'release')][string]$Build = 'diag',
    [hashtable]$More = @{},
    # 'VICTORY_X=1;VICTORY_Y=2', like -More but as text (for `powershell -File`, scripts\measure.ps1).
    [string]$Env = ''
)
if (-not $Exe) {
    # The title's folder from victory.toml (git-ignored), or VICTORY_GAME_DIR.
    $dir = $env:VICTORY_GAME_DIR
    $toml = Join-Path $PSScriptRoot '..\victory.toml'
    if (-not $dir -and (Test-Path $toml)) {
        $line = Select-String $toml -Pattern "^\s*game_dir\s*=\s*['""](.+)['""]" | Select-Object -First 1
        if ($line) { $dir = $line.Matches[0].Groups[1].Value }
    }
    if (-not $dir) { Write-Host 'No game_dir in victory.toml: pass -Exe <path of game_scarlett_master.exe>.'; return }
    $Exe = Join-Path $dir 'game_scarlett_master.exe'
}
foreach ($pair in ($Env -split ';' | Where-Object { $_ -match '=' })) {
    $k, $v = $pair -split '=', 2
    $More[$k.Trim()] = $v.Trim()
}
$tuned = @{
    # The RTX 5070, never the Radeon inside the processor (crates\victory-gpu\src\adapter.rs).
    VICTORY_ADAPTER = 'RTX'
    # 16 hardware threads, shared with the title's own: the fork's thread counts were for a
    # 24-thread i9-12900K. Lists translated by 6 (8), descriptor records by 4 (6), views by 3 (4),
    # the title's bytes under shader writes by 4 (6), pipelines made by 8 (10).
    VICTORY_THIN_THREADS = '6'; VICTORY_VIEW_THREADS = '4'; VICTORY_UNDER_THREADS = '4'
    VICTORY_PIPELINE_WORKERS = '8'; VICTORY_LAND_THREADS = '3'
}
# Submissions joined: 6 rather than 8 (8 cores, not 24 threads). Not with -Safe.
if (-not $Safe) { $tuned.VICTORY_JOIN_PARTS = '6' }
# (12 GB card and 32 GB RAM: the buffer, staging and idle limits already scale from the card's
# budget and the free RAM. VICTORY_KEEP_FREED stays on: memory given back early was what the
# device losses of 2026-11-25 read.)
$tuned.VICTORY_INDIRECT_WIDE = if ($NoWide) { '0' } else { '2' }
# Dynamic descriptor slots given back as soon as a submission has run, not two frames later at
# the lists' reset (crates\victory-gpu\src\draw.rs `slots_at_landing`): in the prison window
# 0 tables refused and 0 indirect draws dropped, against 3,000 and 1,000-1,550 a frame; the
# draws that now run cost the card 74 -> 141 ms a frame (8 -> 5 fps), 2026-11-26.
# -Env 'VICTORY_SLOTS_AT_LANDING=0' turns it off.
$tuned.VICTORY_SLOTS_AT_LANDING = '1'
foreach ($k in $More.Keys) { $tuned[$k] = $More[$k] }
# Every run's log kept in logs\, for measuring (crates\victory-core\src\logging.rs).
$logs = Join-Path $PSScriptRoot '..\logs'
New-Item -ItemType Directory -Force $logs | Out-Null
$tuned.VICTORY_LOG_FILE = Join-Path (Resolve-Path $logs) ("run-{0:yyyyMMdd-HHmmss}.log" -f (Get-Date))
Write-Host "Log: $($tuned.VICTORY_LOG_FILE)"

$ram = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)
$page = (Get-CimInstance Win32_PageFileUsage | Measure-Object AllocatedBaseSize -Sum).Sum / 1024
if ($ram + $page -lt 72) {
    Write-Host "Aviso: $ram GB de RAM + $([math]::Round($page)) GB de arquivo de paginacao. O jogo usa 40-46 GB:"
    Write-Host "       deixe o arquivo de paginacao em pelo menos 40 GB num SSD (sysdm.cpl > Avancado > Desempenho)."
}

& (Join-Path $PSScriptRoot 'play.ps1') -Exe $Exe -Safe:$Safe -RayTracing:$RayTracing -Build $Build -More $tuned
