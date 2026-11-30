# Starts the title tuned for this PC: Ryzen 7 9800X3D (8 cores / 16 threads, one CCD),
# NVIDIA GeForce RTX 5070 12 GB, 32 GB RAM, 1920x1080 display (125% scaling).
# Wraps scripts\play-foxhound.ps1 (v2026.11.29.05+ base) with 1080p Series X output,
# RTX adapter pinning, borderless fullscreen, and local logs.
#   scripts\play-5070.ps1
#   scripts\play-5070.ps1 -Res 1440 -FrameGen -FrameGenX 2
#   scripts\play-5070.ps1 -SeriesS -Dlss quality
#   scripts\play-5070.ps1 -Preload
#   scripts\play-5070.ps1 -WarmUsed -NoMenu
#   scripts\play-5070.ps1 -Env 'VICTORY_X=1;VICTORY_Y=2'
param(
    [string]$Exe = '',
    [ValidateSet('release', 'release-zen5', 'diag', 'diag-zen5')][string]$Build = 'release',
    [ValidateSet('1080', '1440', '1080to1440', '4k')][string]$Res = '1080',
    [switch]$SeriesS,
    [ValidateSet('off', 'dlaa', 'quality', 'balanced', 'performance', 'ultraperformance')][string]$Dlss = 'quality',
    [switch]$FrameGen,
    [ValidateRange(2, 6)][int]$FrameGenX = 2,
    [ValidateRange(1, 1000)][int]$Fps = 1000,
    [switch]$Preload,
    [switch]$WarmUsed,
    [switch]$NoMenu,
    [hashtable]$More = @{},
    [string]$Env = ''
)

$repo = Split-Path $PSScriptRoot -Parent
if (-not $Exe) {
    $dir = $env:VICTORY_GAME_DIR
    $toml = Join-Path $repo 'victory.toml'
    if (-not $dir -and (Test-Path $toml)) {
        $line = Select-String $toml -Pattern "^\s*game_dir\s*=\s*['""](.+)['""]" | Select-Object -First 1
        if ($line) { $dir = $line.Matches[0].Groups[1].Value }
    }
    if (-not $dir) { Write-Host 'No game_dir in victory.toml: pass -Exe <path of game_scarlett_master.exe>.'; return }
    $Exe = Join-Path $dir 'game_scarlett_master.exe'
}

# Pin RTX 5070 before play-foxhound.ps1 probes `victory shader-model` (avoids the CPU's Radeon iGPU).
$env:VICTORY_ADAPTER = 'RTX'
if (-not $env:VICTORY_HOME) {
    $env:VICTORY_HOME = 'C:\gta6\victory-home'
}
New-Item -ItemType Directory -Force $env:VICTORY_HOME | Out-Null

$logs = Join-Path $repo 'logs'
New-Item -ItemType Directory -Force $logs | Out-Null
$runLog = Join-Path (Resolve-Path $logs) ("run-{0:yyyyMMdd-HHmmss}.log" -f (Get-Date))

$moreMap = [ordered]@{
    VICTORY_ADAPTER     = 'RTX'
    VICTORY_FULLSCREEN  = '1'
    VICTORY_DLSS_PRESET = 'auto'
    VICTORY_LOG_FILE    = $runLog
}

try {
    $ram = [math]::Round((Get-CimInstance Win32_ComputerSystem -ErrorAction Stop).TotalPhysicalMemory / 1GB)
    $page = (Get-CimInstance Win32_PageFileUsage -ErrorAction Stop | Measure-Object AllocatedBaseSize -Sum).Sum / 1024
    if ($ram + $page -lt 48) {
        # Auto pagefile starts small (~8 GB), so the default 4096 MB commit floor in memguard.rs
        # blocks driver pipeline compiles; lower the floor and halve worker concurrency.
        $moreMap.VICTORY_COMMIT_FLOOR_MB = '512'
        $moreMap.VICTORY_PIPELINE_WORKERS = '6'
    }
    if ($ram + $page -lt 64) {
        Write-Host "Aviso: $ram GB de RAM + $([math]::Round($page)) GB de arquivo de paginacao; o jogo chega a 28-30 GB:"
        Write-Host "       deixe o arquivo de paginacao fixo em 32-48 GB num SSD (sysdm.cpl > Avancado > Desempenho)."
    }
} catch { }

$fhRes = if (-not $SeriesS -and $Res -eq '1080') {
    $moreMap.VICTORY_NATIVE_SIZE = '1920x1080'
    '1440'
} else {
    $Res
}

foreach ($k in $More.Keys) {
    $moreMap[$k] = "$($More[$k])"
}
foreach ($pair in ($Env -split ';(?=\s*VICTORY_[A-Z0-9_]+\s*=)' | Where-Object { $_ -match '=' })) {
    $k, $v = $pair -split '=', 2
    $moreMap[$k.Trim()] = $v.Trim()
}

Write-Host "Run log: $runLog"

$fhArgs = @{
    Exe       = $Exe
    Build     = $Build
    Res       = $fhRes
    Dlss      = $Dlss
    FrameGenX = $FrameGenX
    Fps       = $Fps
    More      = $moreMap
}
if ($SeriesS)  { $fhArgs.SeriesS  = $true }
if ($FrameGen) { $fhArgs.FrameGen = $true }
if ($Preload)  { $fhArgs.Preload  = $true }
if ($WarmUsed) { $fhArgs.WarmUsed = $true }
if ($NoMenu)   { $fhArgs.NoMenu   = $true }

& (Join-Path $PSScriptRoot 'play-foxhound.ps1') @fhArgs
exit $LASTEXITCODE
