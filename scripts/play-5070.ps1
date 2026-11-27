# Starts the title tuned for this PC: Ryzen 7 9800X3D (8 cores / 16 threads, one CCD,
# so no fast/slow core split), GeForce RTX 5070 12 GB, 32 GB of RAM.
#   scripts\play-5070.ps1                     (game_scarlett_master.exe in victory.toml's game_dir)
#   scripts\play-5070.ps1 -Exe <path of game_scarlett_master.exe>
# By default the NVIDIA preset (scripts\play-nvidia.ps1, from trustno1-coder/VIctory-NVIDIA,
# measured on the same card and processor): Series S profile, rendered at 720p (the highest
# stable Series S render scale, +78% pixels over 540p) and upscaled by the title's own upscaler,
# ray tracing mostly off. Pass -Resolution 540 for the old 540p scale.
# -SeriesX / -Output / -Resolution / -Dlss / -DlssDir / -Quality / -RayTracing:
#   (default)                       Series S 720p->1080p (~28-30 fps, lowest RAM, 60 fps menus)
#   -Resolution 540                 Series S 540p->1080p (30+ fps unlocked)
#   -SeriesX                        Series X 810p->1080p via VICTORY_OUTPUT=1920x1080 (~25 fps, full Series X quality)
#   -SeriesX -Dlss quality          Series X 720p->1080p via NVIDIA DLSS 4 Preset K (~24-28 fps)
#   -SeriesX -Dlss balanced -Build diag-zen5  Series X 636p->1080p DLSS 4 Preset K (Zen 5 build)
#   -SeriesX -Resolution 720        Series X 720p->1080p (~27-28 fps, full Series X quality)
#   -SeriesX -Resolution 1080       Series X native 1080p (~23 fps, sharpest 1080p)
#   -SeriesX -Output 1440 -Resolution 1080  Series X 1080p->1440p via VICTORY_OUTPUT=2560x1440
#   -Dlss <mode> -DlssDir <dir>     Uses nvngx_dlss.dll (Preset K) in place of console FidelityFX.
#   Sets VICTORY_PIPELINE_WAIT_MS=8 for async shader compilation without multi-second stalls
#   (VICTORY_SCREEN_WAIT_MS stays 10000 for one-off lighting/screen passes).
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
    [ValidateSet('', '2160', '1440', '1080')][string]$Output = '',
    [ValidateSet('', '2160', '1440', '1080', '900', '810', '720', '540', '480')][string]$Resolution = '',
    [ValidateSet('', 'dlaa', 'quality', 'balanced', 'performance', 'ultra-performance')][string]$Dlss = '',
    [string]$DlssDir = '',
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
    # Ported from Belobug/VIctory-Belobug-AMD and verified on RTX 5070 (2026-11-27):
    # - Port 2 (VICTORY_PORT_DESCRIPTORS=1): patches the title's 6 descriptor-table stores;
    #   heap sync drops 9.6 -> 3.4-4.0 ms (218k -> 18k slots scanned, 0.00 ms wait).
    # - Port 7 (VICTORY_PORT_JOURNAL=1): triggers heap sync at title submit; submit wait 2.3 -> 0.00 ms.
    # - VICTORY_FRAME_INTERVAL_MS=16.667: unlocks 60 fps in menus/videos and lifts the 30 fps ceiling.
    # Note: VICTORY_RESIDENCY=1 (-2.7 GB private RAM) is available via -Env 'VICTORY_RESIDENCY=1',
    # kept OFF by default because on a 2 GB auto pagefile available commit dips under 1 GiB and can
    # defer ped textures (black triangles on shirt) and churn upload buffers; turn it ON once pagefile >= 16 GB.
    # Note: VICTORY_PORT_CONSTANTS=1 (Port 1) and VICTORY_PORT_CBV=1 (Port 5) stay OFF on discrete NVIDIA GPUs
    # because placing the 185 MB heap in system RAM over PCIe increased RTX 5070 GPU time from 28 -> 114 ms (9 fps).
    # VICTORY_UP_QUEUE=1 also stays OFF by default (+0.8 ms overhead on RTX 5070).
    if (-not $Safe) {
        $tuned.VICTORY_PORT_DESCRIPTORS = '1'
        $tuned.VICTORY_PORT_JOURNAL = '1'
    }
    $tuned.VICTORY_FRAME_INTERVAL_MS = '16.667'
    # Avoid up to 1.2s freezes while compiling shaders on the fly (play-nvidia.ps1 defaults this
    # to 10000 ms; VICTORY_SCREEN_WAIT_MS stays 10000 for one-off screen/lighting passes). Override
    # with -Env 'VICTORY_PIPELINE_WAIT_MS=10000' if needed.
    $tuned.VICTORY_PIPELINE_WAIT_MS = '8'
    # Fixes rainbow skin on NPCs (arms/faces) when texture refreshes race memory remapping,
    # at 0.0-0.5 ms/frame cost on RTX 5070 (verified in run-20261127-105444.log, 25.5-26 fps).
    # Override with -Env 'VICTORY_TEXTURE_NO_WAIT=1' if needed.
    $tuned.VICTORY_TEXTURE_NO_WAIT = '0'
    # 8 console wave64 compute programs (water volumetrics/underwater, alpha prefilter, particle
    # visibility, triangle clip) came out WaveSize(64), which the 32-lane RTX 5070 refuses
    # (0x80070057 at the pipeline): split into two 32-lane waves anyway, approximate, only for
    # programs that translate no other way. Off: -Env 'VICTORY_WAVE_LDS_LOOSE=0'.
    $tuned.VICTORY_WAVE_LDS_LOOSE = '1'
}
# Copies of title buffers from 64 KiB up in the card's memory (default 1 MiB): the prison,
# ~4.4k draws, 18-19 fps -> 25-26 fps, picture right (runs 20261126-1704/1712).
# -Env 'VICTORY_CARD_BUFFERS_MIN_KB=1024' is the old size.
$tuned.VICTORY_CARD_BUFFERS_MIN_KB = '64'
# Series X output resolution patching (resolution.rs, Belobug): default to 1920x1080 output on -SeriesX
# so Series X runs at 23-28 fps instead of 4K's 7 fps. Pass -Output 2160 for native 4K output.
if ($SeriesX -and -not $Old) {
    $outHeight = if ($Output) { [int]$Output } else { 1080 }
    if ($outHeight -eq 1080) { $tuned.VICTORY_OUTPUT = '1920x1080' }
    elseif ($outHeight -eq 1440) { $tuned.VICTORY_OUTPUT = '2560x1440' }
    if (-not $Dlss) {
        $renderH = if ($Resolution) { [int]$Resolution } elseif ($outHeight -eq 1080) { 810 } else { [int]($outHeight / 2) }
        if ($renderH -gt $outHeight) { $renderH = $outHeight }
        $tuned.VICTORY_RENDER_SCALE = ($renderH / $outHeight).ToString('0.####', [Globalization.CultureInfo]::InvariantCulture)
    }
}
if ($Dlss) {
    $tuned.VICTORY_DLSS = $Dlss
    $tuned.VICTORY_OWN_UPSCALER = '0'
    if ($DlssDir) { $tuned.VICTORY_DLSS_DIR = $DlssDir }
}
# Diagnostics this card does not use (2026-11-27): the book of card memory (book.rs) decodes AMD
# descriptors only and was kept because DRED=light was on; the memory map line walks the whole
# address space; DRED=faults still keeps a removed device's faulting address, at next to no cost.
# -Env 'VICTORY_BOOK=1;VICTORY_MEMORY_MAP=1;VICTORY_D3D12_DRED=light' is the old way.
$tuned.VICTORY_BOOK = '0'; $tuned.VICTORY_MEMORY_MAP = '0'; $tuned.VICTORY_D3D12_DRED = 'faults'
# With these three: 1.0-1.4 GB less private memory at the same time into the run (run-20261127-145100
# against -144058). The window in the screen's own pixels (lifecycle.rs dpi_aware): on the 125 %
# display the 1920x1080 picture goes to a 1813x1020 window once, not to 1450x816 then stretched back
# up by Windows. -Env 'VICTORY_DPI_AWARE=0' is the old way.
$tuned.VICTORY_DPI_AWARE = '1'
# Placed buffer views' padding words made 0 (descriptor.rs without_padding): shapes of placed views
# 7,500/s up to the 4,194,304 limit at ~14 min (then every view is a table entry) -> ~200/s, 66k at
# 6 min, the 464 MB block gone (runs 20261127-145100 / -153217). -Env 'VICTORY_SHAPE_NORM=0' is the old way.
$tuned.VICTORY_SHAPE_NORM = '1'
# The window over the whole screen without a border (lifecycle.rs full_window): the 1920x1080 picture
# 1:1 on the 1920x1080 screen instead of 1813x1020 in a bordered window (run-20261127-172307: sharp,
# same fps). Alt+F4 or the taskbar closes it. -Env 'VICTORY_WINDOW_FULL=0' is the bordered window.
$tuned.VICTORY_WINDOW_FULL = '1'
# Pieces of card copies fetched while a later flight was writing them (host/torn.rs): 5-10 a frame of
# ~900 came down torn (run-20261127-190045), went into title memory and the CPU side, and could go back
# up over the right bytes. The check re-fetches them until they come down whole; no fps cost measured
# (34.3 fps / 31.1 ms against 33.5-33.9 / 31-32.6). -Env 'VICTORY_FETCH_CHECK=0' turns it off.
$tuned.VICTORY_FETCH_CHECK = '1'
# Reflection rays that find nothing get the sky's light (no ray-tracing structures on NVIDIA), indoors too:
# eyes in shadow shone lilac, glossy things took the sky's colour. Bounded to 2 times the light around
# (crates\victory-gpu\src\ambient.rs Role::Miss; no fps cost measured). -Env 'VICTORY_AMBIENT_MISS=0' turns it off.
$tuned.VICTORY_AMBIENT_MISS = '2'
foreach ($k in $More.Keys) { $tuned[$k] = $More[$k] }
# Every run's log kept in logs\, for measuring (crates\victory-core\src\logging.rs).
$logs = Join-Path $PSScriptRoot '..\logs'
New-Item -ItemType Directory -Force $logs | Out-Null
$tuned.VICTORY_LOG_FILE = Join-Path (Resolve-Path $logs) ("run-{0:yyyyMMdd-HHmmss}.log" -f (Get-Date))
Write-Host "Log: $($tuned.VICTORY_LOG_FILE)"

try {
    $ram = [math]::Round((Get-CimInstance Win32_ComputerSystem -ErrorAction Stop).TotalPhysicalMemory / 1GB)
    $page = (Get-CimInstance Win32_PageFileUsage -ErrorAction Stop | Measure-Object AllocatedBaseSize -Sum).Sum / 1024
    if ($ram + $page -lt 64) {
        Write-Host "Aviso: $ram GB de RAM + $([math]::Round($page)) GB de arquivo de paginacao; o jogo chega a 28-30 GB:"
        Write-Host "       deixe o arquivo de paginacao fixo em 32-48 GB num SSD (sysdm.cpl > Avancado > Desempenho)."
    }
} catch { }

if ($Old) {
    & (Join-Path $PSScriptRoot 'play.ps1') -Exe $Exe -Safe:$Safe -RayTracing:$RayTracing -Build $Build -More $tuned
    return
}
$nvidia = @{ Exe = $Exe; SeriesX = $SeriesX; Quality = $Quality; RayTracing = $RayTracing
    NoSmoothMotion = (-not $SmoothMotion); Build = $Build; More = $tuned }
if (-not $SeriesX -and -not $Dlss) {
    if ($Resolution) {
        if ($Resolution -in @('1080', '720', '540', '480')) { $nvidia.Resolution = $Resolution }
        else { $tuned.VICTORY_RENDER_SCALE = ([int]$Resolution / 1080).ToString('0.####', [Globalization.CultureInfo]::InvariantCulture) }
    } else {
        $nvidia.Resolution = '720'
    }
}
& (Join-Path $PSScriptRoot 'play-nvidia.ps1') @nvidia
