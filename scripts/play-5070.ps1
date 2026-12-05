# Starts the title tuned for this PC: Ryzen 7 9800X3D (8 cores / 16 threads, one CCD),
# NVIDIA GeForce RTX 5070 12 GB, 32 GB RAM, 1920x1080 display (125% scaling).
# Wraps scripts\play-nvidia.ps1 (v2026.12.01+ base) with 1080p Series X output,
# RTX adapter pinning, borderless fullscreen, and local logs.
#   scripts\play-5070.ps1
#   scripts\play-5070.ps1 -Res 1440 -FrameGen -FrameGenX 2
#   scripts\play-5070.ps1 -SeriesS -Dlss quality
#   scripts\play-5070.ps1 -Preload
#   scripts\play-5070.ps1 -WarmUsed -NoMenu
#   scripts\play-5070.ps1 -LeanRam   (less RAM held by the layer's caches; A/B it with run-summary.py)
#   scripts\play-5070.ps1 -Env 'VICTORY_X=1;VICTORY_Y=2'
param(
    [string]$Exe = '',
    [ValidateSet('release', 'release-zen5', 'diag', 'diag-zen5')][string]$Build = 'release-zen5',
    [ValidateSet('1080', '1440', '1080to1440', '4k')][string]$Res = '1080',
    [switch]$SeriesS,
    [ValidateSet('off', 'dlaa', 'quality', 'balanced', 'performance', 'ultraperformance')][string]$Dlss = 'quality',
    [switch]$FrameGen,
    [ValidateRange(2, 6)][int]$FrameGenX = 2,
    [ValidateRange(1, 1000)][int]$Fps = 1000,
    [switch]$Preload,
    [switch]$WarmUsed,
    [switch]$NoMenu,
    [switch]$LeanRam,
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
    VICTORY_ADAPTER                = 'RTX'
    VICTORY_DLSS_PRESET            = 'auto'
    VICTORY_LOG_FILE               = $runLog
    # Keep F1 menu restarts routed through play-5070.ps1 with the chosen build profile.
    VICTORY_MENU_PLAY              = $PSCommandPath
    VICTORY_MENU_CWD               = $repo
    VICTORY_MENU_ARGS              = "-Exe `$env:VICTORY_MENU_EXE -Build $Build"
    # Anti-stutter + anti-flicker + CPU tuning measured on RTX 5070 + 9800X3D (2026-11-30):
    # - Short async pipeline wait avoids 500-1400 ms combat shader hitches.
    # - WAIT_RESIDENT=textures cuts 99.5% of buffer MakeResident/map stalls (0 device losses).
    # - FETCH_CHECK=1 catches 9-12 torn fetches/frame (eliminates 1-frame flickers/deformations).
    # - CARD_STEPS_JOIN=4096 coalesces 1,300-2,155 intermediate buffer copies/frame.
    # - FRONT_SIFT_FAST=1 uses lock-free zero-alloc scoped parallel refresh sifting.
    # - SWEEP_IDLE=1: the 1 Hz sweep trims only idle spares under memory pressure and destroys them
    #   on a reaper thread (it was a 42-77 ms frame every second, timeline tl1 2026-11-30 night).
    VICTORY_SWEEP_IDLE             = '1'
    # - PROCESS_MEMORY=0: no 5 s walk of the address space (~88,000 VirtualQuery, 0.7 s; single
    #   queries of 83-129 ms contending with the title's mapping; it only makes a log line).
    VICTORY_PROCESS_MEMORY         = '0'
    # - SLOT_EVICT=0 (play-foxhound.ps1 turns it on): here it never let a texture go (0 in three
    #   sessions), but while VRAM sat over its line it scanned 45,000-77,000 textures every second,
    #   20-37 ms of the submitting thread (the user's gunfight: 210 s of it). With SWEEP_IDLE=1 it
    #   would back off anyway (2 s doubling to 30 s after a pass that frees nothing).
    VICTORY_SLOT_EVICT             = '0'
    # - SAMPLED_MARKS=0 (play-nvidia.ps1 turns it on by default for slot eviction):
    #   injects atomic UAV writes (`InterlockedOr` into u<SLOT_SAMPLED>) into every shader
    #   sampling from the view heap, costing ~8-10 ms/frame GPU while VICTORY_SLOT_EVICT=0.
    VICTORY_SAMPLED_MARKS          = '0'
    VICTORY_PIPELINE_WAIT_MS       = '16'
    VICTORY_PIPELINE_WAIT_FREE     = '1'
    VICTORY_SCREEN_WAIT_ONCE       = '1'
    VICTORY_WAIT_RESIDENT          = 'textures'
    VICTORY_NOT_ZEROED             = '1'
    VICTORY_FETCH_CHECK            = '1'
    VICTORY_AMBIENT_SPECULAR_BOUND = '1'
    VICTORY_CARD_STEPS_JOIN        = '4096'
    VICTORY_FRONT_SIFT_FAST        = '1'
    # Submit + translation + guard-avoidance + allocator CPU tuning (2026-12-01, RTX 5070 + 9800X3D):
    # - SUBMIT_SPLIT=1 + OFF_LINE=1: offload card_record, heap waits, slot writes, and queue submit
    #   onto victory-send (-5 to -8 ms/frame on victory-submit).
    # - KEEP_GUARD_LOCK=1 + COPY_BESIDE=1 + STORE_BESIDE=1: avoid VirtualProtect/page-fault churn on
    #   guarded pages and redundant GUARDS unlock/relock cycles.
    # - CARD_CPU_HEAP=1 + RYZEN_PREP=1: pageable CPU mirrors + Zen 5 partition/streaming snapshots.
    # - ALLOC_CACHE=1: FLS thread-local + global slab cache in release (cuts Windows heap contention).
    # - CARD_STEPS_FAST=1: skip Does::Refresh in card_steps::does_of when a submission has no Step::Copy.
    # - ROOT_SAME=1 + TABLE_SAME=1: per-list epoch-checked caches cutting victory-list CPU by ~15%.
    VICTORY_SUBMIT_SPLIT           = '1'
    VICTORY_OFF_LINE               = '1'
    VICTORY_KEEP_GUARD_LOCK        = '1'
    VICTORY_COPY_BESIDE            = '1'
    VICTORY_STORE_BESIDE           = '1'
    VICTORY_CARD_CPU_HEAP          = '1'
    VICTORY_RYZEN_PREP             = '1'
    VICTORY_ALLOC_CACHE            = '1'
    VICTORY_PIPELINE_WORKERS       = '6'
    VICTORY_CARD_STEPS_FAST        = '1'
    VICTORY_ROOT_SAME              = '1'
    VICTORY_TABLE_SAME             = '1'
    # GPU barrier + indirect batching tuning (2026-12-01): cuts global UAV barriers ~23% (849 -> 656/frame)
    # and shaves ~1.8-4.0 ms off GPU time in medium/heavy scenes with clean visuals. A/B on the opening
    # (dark bar cutscene, runs 005850 off / 010135 on): 36.1 -> 37.9 fps, card 21.9 -> 19.7 ms, the
    # dark shots alike. Only ~65 of the ~193 waits/frame they drop are proven redundant: if a dark or
    # GI-heavy place flickers or shows blotches, try -Env 'VICTORY_QUIET_WAITS=0;VICTORY_GROUP_WAITS=all;VICTORY_INDIRECT_BATCH=1'.
    # (NARROW_BARRIERS=legacy narrowed nothing in a whole session, every line 0: left out.)
    VICTORY_QUIET_WAITS            = '1'
    VICTORY_GROUP_WAITS            = 'ended'
    VICTORY_INDIRECT_BATCH         = '3'
    # Upstream 2026-11-30..12-01 safe bench switches (PR #3850, c71899d; CARD_ALL=0 saves CPU+GPU time):
    VICTORY_MAP_ONCE               = '1'
    VICTORY_CARD_ALL               = '0'
    VICTORY_UAV_FOLD               = '1'
    VICTORY_WAIT_SHARE             = '1'
    VICTORY_LAZY_COMPARE_MB        = '64'
    VICTORY_LAZY_NARROW            = '1'
    VICTORY_CARD_CPU_FILE          = '1'
    VICTORY_TEXTURE_SOFT_MB        = '3000'
    # Enable opt-in DOM_LOADS (bit 512 | default 447 = 959; A/B 1440p->4K: med 22.90->23.80, longest 172->155 ms):
    VICTORY_SHADER_OPT             = '959'
    # Async submission overlap (2026-12-01, RTX 5070 1440p->4K A/B, p1-overlap vs p1-ctrl):
    # - SEND_BESIDE=1 + SEND_FREE_FIRST=1 cut ~5.8-6.1 submissions (~50 lists/frame) ahead before
    #   flight waits: 23.42->23.50 fps (med 24.65->24.75), >50ms 485->477, longest 182.1->163.8 ms.
    VICTORY_SEND_BESIDE            = '1'
    VICTORY_SEND_FREE_FIRST        = '1'
    # ReBAR direct VRAM sends over PCIe 5.0 x16 (2026-12-02, RTX 5070 1440p->4K A/B, pcie5-sendbar vs pcie5-base):
    # - Requires PCIe 4.0/5.0 (it slightly regressed at PCIe 3.0); at PCIe 5.0 x16: 23.79->24.52 fps
    #   (harm 23.15->23.93, med 24.80->25.55, min 16.5->17.3, longest 149.9->138.8 ms, submit 16.40->16.03 ms).
    VICTORY_SEND_BAR               = '1'
    # Send-memory spares kept on the card: 512 MiB instead of 256 (2026-12-05, 4K DLSS Quality in the open world).
    # At 256 a 64 MiB send buffer was made and let go every 1-5 s (20-31 ms "taken" spikes); at 512 none after warm-up.
    # Paired by scene: >100 ms 0.59->0.22 % and 0.44->0.35 %, >50 ms 26.3->12.1 % and 12.5->11.2 %, min 9.2->11.3 and 8.6->14.3.
    VICTORY_SEND_KEPT_MB           = '512'
}
if ($LeanRam) {
    # Opt-in (2026-12-02): the layer's L0 caches use the 16 GB-PC sizes on this 32 GB PC. The title alone holds
    # ~24 GB of its two windows, so the PC sits at ~3 GB free all session (host memory pressure, 10-13 ms sweeps).
    # These are the same defaults small_host_ram() picks under 24 GB RAM (docs\bug-journal.md, #1520); no result
    # is recorded for this PC yet: compare run-summary.py with and without before keeping it.
    $moreMap.VICTORY_WINDOW_KB       = '1024'
    $moreMap.VICTORY_WINDOW_TAILS    = '1'
    $moreMap.VICTORY_BUFFERS_AHEAD   = '512'
    $moreMap.VICTORY_UPLOAD_POOL_MB  = '128'
    $moreMap.VICTORY_EXACT_POOL_MB   = '64'
    $moreMap.VICTORY_BUFFER_POOL     = '0'
    # Pressure starts at 1.5 GiB free (default 3) and ends above 3.5: this PC sits at ~3 GB free with 35 GB of commit
    # left, so the 1 Hz texture sweep (9-13 ms on the submitting thread) ran all session. Needs the 2026-12-02 build.
    $moreMap.VICTORY_PRESSURE_FREE_MB = '1536'
}
if ($NoMenu) {
    $moreMap.VICTORY_FULLSCREEN = '1'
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

$fhRes = if ($Res -eq '1080') {
    if (-not $SeriesS) { $moreMap.VICTORY_NATIVE_SIZE = '1920x1080' }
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

& (Join-Path $PSScriptRoot 'play-nvidia.ps1') @fhArgs
exit $LASTEXITCODE
