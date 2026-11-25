# Starts the title tuned for this PC: Ryzen 7 9800X3D (8 cores / 16 threads, one CCD,
# so no fast/slow core split), GeForce RTX 5070 12 GB, 32 GB of RAM.
#   scripts\play-5070.ps1                     (the game folder next to this repository)
#   scripts\play-5070.ps1 -Exe <path of game_scarlett_master.exe>
# -Safe / -RayTracing / -Build / -More as in play.ps1.
# Indirect dispatches past 65,535 groups run as asked (VICTORY_INDIRECT_WIDE=2): on the
# 7900 XTX that ended the blocky patches. The RTX 5070 (driver 621.40) runs every group once
# (`card_runs_wide_indirect_dispatches` with VICTORY_INDIRECT_WIDE=2, 2026-11-25).
# -NoWide cuts them at 65,535 again.
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\..\GTA6.Xbox.v1.0.2.1-CYBERLEEK\game_scarlett_master.exe'),
    [switch]$Safe,
    [switch]$RayTracing,
    [switch]$NoWide,
    [ValidateSet('diag', 'release')][string]$Build = 'diag',
    [hashtable]$More = @{}
)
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
foreach ($k in $More.Keys) { $tuned[$k] = $More[$k] }

$ram = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)
$page = (Get-CimInstance Win32_PageFileUsage | Measure-Object AllocatedBaseSize -Sum).Sum / 1024
if ($ram + $page -lt 72) {
    Write-Host "Aviso: $ram GB de RAM + $([math]::Round($page)) GB de arquivo de paginacao. O jogo usa 40-46 GB:"
    Write-Host "       deixe o arquivo de paginacao em pelo menos 40 GB num SSD (sysdm.cpl > Avancado > Desempenho)."
}

& (Join-Path $PSScriptRoot 'play.ps1') -Exe $Exe -Safe:$Safe -RayTracing:$RayTracing -Build $Build -More $tuned
