# Starts the title tuned for this PC: Ryzen 7 9800X3D (8 cores / 16 threads, one CCD,
# so no fast/slow core split), GeForce RTX 5070 12 GB, 32 GB of RAM.
#   scripts\play-5070.ps1                     (game_scarlett_master.exe in victory.toml's game_dir)
#   scripts\play-5070.ps1 -Exe <path of game_scarlett_master.exe>
# By default the NVIDIA preset (scripts\play-nvidia.ps1, from trustno1-coder/VIctory-NVIDIA,
# measured on the same card and processor): Series S profile, rendered at 720p (the highest
# stable Series S render scale, +78% pixels over 540p) and upscaled by the title's own upscaler,
# ray tracing mostly off. Pass -Resolution 540 for the old 540p scale.
# -SeriesX / -Resolution / -Quality / -RayTracing as in play-nvidia.ps1:
#   -Resolution 720       a sharper world (Series S outputs 1080p; 1080 there stops at start)
#   -SeriesX -Resolution 1080
# -SmoothMotion  the copy victory_sm.exe, for an NVIDIA App Smooth Motion profile (off here:
#                measurements are of real frames).
# -Mine          this PC's own switches on top (thread counts for 16 threads, wide indirect
#                dispatches, slots back at landing; see below).
# -Old           the 7900 XTX fork's way (scripts\play.ps1): Series X at full size, about 5 fps.
# -Build diag-zen5: the build for this processor (scripts\build-5070.ps1).
# -Env 'VICTORY_X=1;VICTORY_Y=2' adds or overrides switches (also for `powershell -File`).
param(
    [string]$Exe = '',
    [switch]$SeriesX,
    [ValidateSet('', '2160', '1440', '1080', '720', '540', '480')][string]$Resolution = '',
    [switch]$Quality,
    [switch]$RayTracing,
    [switch]$SmoothMotion,
    [switch]$Mine,
    [switch]$Old,
    [switch]$Safe,
    [ValidateSet('diag', 'diag-zen5', 'release')][string]$Build = 'diag',
    [hashtable]$More = @{},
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
# The RTX 5070, never the Radeon inside the processor (host.rs chosen_adapter, adapter.rs).
$tuned = @{ VICTORY_ADAPTER = 'RTX' }
# Fills of constants behind a copy at its place read the copy's own buffer (place.rs `forward`), and
# a copy at its place refuses the card's steps only for what stands behind it (card_steps.rs
# `placed_order`): together 0 submissions a frame wait for flights to land, against 0.8 that stood
# 18-33 ms each; frames 58.6 -> 55.3 ms in one A/B run (prison window, 2026-11-26).
# -Env 'VICTORY_FORWARD_PLACED=0;VICTORY_PLACED_ORDER=0' turns them off.
$tuned.VICTORY_FORWARD_PLACED = '1'; $tuned.VICTORY_PLACED_ORDER = '1'
# On by default since 2026-11-26 (prison, ~4.4k draws, with MIN_KB=64: 25-26 -> ~27 fps).
if ($true) {
    # 16 hardware threads, shared with the title's own: the fork's thread counts were for a
    # 24-thread i9-12900K. Lists translated by 6 (8), descriptor records by 4 (6), views by 3 (4),
    # the title's bytes under shader writes by 4 (6), pipelines made by 8 (10).
    $tuned.VICTORY_THIN_THREADS = '6'; $tuned.VICTORY_VIEW_THREADS = '4'
    $tuned.VICTORY_PIPELINE_WORKERS = '8'; $tuned.VICTORY_LAND_THREADS = '4'
    if (-not $Safe) { $tuned.VICTORY_JOIN_PARTS = '12' }
    # Together with the two above: 38.3 -> 37.1 ms in the prison (bench-5070.ps1, 2026-11-26).
    $tuned.VICTORY_UNDER_THREADS = '6'; $tuned.VICTORY_WIDE_SPIN = '50'
    # card_dirty looks only at touched copies (A/B same session: ~0.7 ms less a frame).
    $tuned.VICTORY_CARD_TOUCHED_LIST = '1'
    # Reuse compact run/dirty/written buffers and pre-size hot submit vectors (A/B same session:
    # merge_under_writes 5.0 -> 2.9 ms, frame 37.5 -> 35.5 / 36.4 -> 35.1 ms, picture verified).
    $tuned.VICTORY_POOL_SCRATCH = '1'
    # Finer parallel chunks + thread-local buffers in sync_heaps (A/B: SyncedHeaps wait 3.0 -> 1.4-1.7 ms,
    # frame -0.8..-0.9 ms, picture verified).
    $tuned.VICTORY_HEAP_SYNC_FINE = '1'
    # Skip unused Does::Refresh without Step::Copy, fast-reject cut_for, batch constant_slots + retirements
    # (A/B: frame -1.0..-1.3 ms; together with HEAP_SYNC_FINE: 36.4 -> 34.6 ms / median 33.9 ms, 29-30 fps).
    $tuned.VICTORY_CARD_STEPS_FAST = '1'
    # Share Arc<Vec> between card_dirty and SentRuns + unified single-pass 6-thread send::take
    # (A/B 720p: card 6.3 -> 5.7 ms every phase, -0.6 ms; picture verified).
    $tuned.VICTORY_SEND_FAST = '1'
    # Keep GUARDS lock in guard() when no holes need VirtualQuery, avoid publish Vec alloc, pre-size detach/take_along.
    $tuned.VICTORY_SUBMIT_TRIM = '1'
    # Word-level bitmap scans under GUARDS, zero-alloc single-block open(), flat 4 MiB group-max Journal for
    # nothing_new + batched JOURNAL.read() in flushes (A/B 720p: refreshes -0.6..-1.1 ms, frame -0.5..-0.6 ms).
    $tuned.VICTORY_WATCH_FAST = '1'
    # Thread-local (FLS) + per-class batch free-list cache for alloc/realloc <= 512 KiB in diagnostics Counting
    # allocator (720p prison ~4.4k draws: 37.8 -> 35.4 ms avg / 28.3 fps, peaks 29 fps; picture verified).
    $tuned.VICTORY_ALLOC_CACHE = '1'
    # Hold only the actual write-watched page runs in ASKING during ask_ahead/ask_rest so victory-heap-sync runs
    # in parallel, and fill writes_into/writes/asked from Journal::flat (A/B 720p: ranges_held -0.3 ms, heap_ask -0.3 ms).
    $tuned.VICTORY_ASK_RANGE = '1'
    # Lock-free in_textures/in_placed slot bitsets skipping mutexes for non-texture/non-placed slots + batched
    # retire_resources in sync_heaps (A/B 720p: heap_make -0.95 ms, heaps_wait -0.8..-1.0 ms; together 35.6 -> 34.8 ms,
    # median 35.1 -> 34.2 ms = 29.2 fps at 720p; picture verified).
    $tuned.VICTORY_HEAP_SYNC_FAST = '1'
    # Skip building/sorting ask_ahead ranges while ask_once stands (KEPT atomic) and batch wide_each refreshes
    # in 32-span chunks sharing one JOURNAL.read() (A/B 720p 4/4 cycles: lists_steps -0.2..-0.47 ms, med 33.4 ms).
    $tuned.VICTORY_WIDE_BATCH = '1'
    # Windows in card memory the CPU fills through the bus (with MIN_KB=64: 36.9 -> 36.0-36.7 ms, picture right).
    $tuned.VICTORY_WINDOWS_BAR_MB = '2048'
    # Indirect dispatches past 65,535 groups run as asked: the RTX 5070 (driver 621.40) runs every
    # group once (`card_runs_wide_indirect_dispatches`, 2026-11-25).
    $tuned.VICTORY_INDIRECT_WIDE = '2'
    # Dynamic descriptor slots given back as soon as a submission has run (draw.rs
    # `slots_at_landing`): on Series X at full size, 0 tables refused against 3,000 a frame.
    $tuned.VICTORY_SLOTS_AT_LANDING = '1'
}
# Copies of title buffers from 64 KiB up in the card's memory (default 1 MiB): the prison,
# ~4.4k draws, 18-19 fps -> 25-26 fps, picture right (runs 20261126-1704/1712).
# -Env 'VICTORY_CARD_BUFFERS_MIN_KB=1024' is the old size.
$tuned.VICTORY_CARD_BUFFERS_MIN_KB = '64'
foreach ($k in $More.Keys) { $tuned[$k] = $More[$k] }
# Every run's log kept in logs\, for measuring (crates\victory-core\src\logging.rs).
$logs = Join-Path $PSScriptRoot '..\logs'
New-Item -ItemType Directory -Force $logs | Out-Null
$tuned.VICTORY_LOG_FILE = Join-Path (Resolve-Path $logs) ("run-{0:yyyyMMdd-HHmmss}.log" -f (Get-Date))
Write-Host "Log: $($tuned.VICTORY_LOG_FILE)"

$ram = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)
$page = (Get-CimInstance Win32_PageFileUsage | Measure-Object AllocatedBaseSize -Sum).Sum / 1024
if ($ram + $page -lt 64) {
    Write-Host "Aviso: $ram GB de RAM + $([math]::Round($page)) GB de arquivo de paginacao; o jogo chega a 28-30 GB:"
    Write-Host "       deixe o arquivo de paginacao fixo em 32-48 GB num SSD (sysdm.cpl > Avancado > Desempenho)."
}

if ($Old) {
    & (Join-Path $PSScriptRoot 'play.ps1') -Exe $Exe -Safe:$Safe -RayTracing:$RayTracing -Build $Build -More $tuned
    return
}
$nvidia = @{ Exe = $Exe; SeriesX = $SeriesX; Quality = $Quality; RayTracing = $RayTracing
    NoSmoothMotion = (-not $SmoothMotion); Build = $Build; More = $tuned }
if ($Resolution) { $nvidia.Resolution = $Resolution }
elseif (-not $SeriesX) { $nvidia.Resolution = '720' }
& (Join-Path $PSScriptRoot 'play-nvidia.ps1') @nvidia
