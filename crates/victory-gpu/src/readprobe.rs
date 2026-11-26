//! LOCAL (RTX 5070), diagnostics: who touches title memory that a landing
//! has just written (`VICTORY_READ_PROBE=<stride>`, off unless given).
//!
//! On the console the CPU and the GPU share one memory: what shaders write
//! is simply there. Here the landing copies it back into title memory,
//! some 27-30 MB a frame, before the title is told. If the title's CPU
//! never reads most of it, it need not be copied back every frame, only when
//! read. This measures that: one page in `<stride>` of those a landing put
//! through the title's address (and that are plain read-write) is made
//! inaccessible; the first access to it faults, is counted by who made it
//! (the title's code, our own copies, other) and how (read or write), and the
//! page is made read-write again. Pages untouched after [`LIFE`] are made
//! read-write again and counted as such.
//!
//! Nothing else changes: a page another protection change took over since
//! is left alone, and so is any fault on a page not probed.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_NOACCESS, PAGE_READWRITE, VirtualProtect, VirtualQuery,
};

const PAGE: usize = 4096;
/// How long a probe stands untouched before it is taken back.
const LIFE: Duration = Duration::from_secs(2);
/// The most probes standing at once.
const MOST: usize = 20_000;

/// One page in so many is probed; 0: off.
fn stride() -> u64 {
    static S: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *S.get_or_init(|| std::env::var("VICTORY_READ_PROBE").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

pub(crate) fn on() -> bool {
    stride() != 0
}

/// Probes standing, by page: when probed.
static PROBES: Mutex<Option<HashMap<usize, Instant>>> = Mutex::new(None);
static SEEN: AtomicU64 = AtomicU64::new(0);

/// Since the last line: probed; touched by the title (read, write), by our
/// copies, by other code of ours (read, write); untouched; lost (another
/// protection took over); and the title's touches by time since the landing
/// (under 5 ms, 33 ms, 100 ms, more).
static STATS: [AtomicU64; 13] = [const { AtomicU64::new(0) }; 13];
const KERNEL: usize = 12;
const PROBED: usize = 0;
const TITLE_READ: usize = 1;
const TITLE_WRITE: usize = 2;
const OUR_COPY: usize = 3;
const OURS_READ: usize = 4;
const OURS_WRITE: usize = 5;
const UNTOUCHED: usize = 6;
const LOST: usize = 7;
const AFTER: usize = 8;

fn protection(page: usize) -> Option<u32> {
    // SAFETY: plain data filled in by the query.
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    let n = unsafe { VirtualQuery(page as *const _, &mut info, size_of_val(&info)) };
    (n != 0 && info.State == MEM_COMMIT).then_some(info.Protect)
}

fn protect(page: usize, to: u32) -> bool {
    let mut old = 0;
    // SAFETY: one committed page of title memory; only its protection changes.
    unsafe { VirtualProtect(page as *const _, PAGE, to, &mut old) != 0 }
}

/// A landing put new bytes into the page at `page` through the title's own
/// address.
pub(crate) fn landed(page: usize) {
    if !on() || !SEEN.fetch_add(1, Relaxed).is_multiple_of(stride()) {
        return;
    }
    install();
    let rearm = std::mem::take(&mut *REARM.lock().unwrap_or_else(|e| e.into_inner()));
    for (p, since) in rearm {
        if since.elapsed() < LIFE {
            arm(p, since);
        } else {
            STATS[UNTOUCHED].fetch_add(1, Relaxed);
        }
    }
    if arm(page, Instant::now()) {
        STATS[PROBED].fetch_add(1, Relaxed);
    }
}

/// Probes taken by our own code first, to stand again (none now).
static REARM: Mutex<Vec<(usize, Instant)>> = Mutex::new(Vec::new());
/// Where our own code touched probes first: instruction, times.
static SITES: Mutex<Option<HashMap<[usize; 3], u64>>> = Mutex::new(None);

/// Makes `page` a probe, first made at `since`.
fn arm(page: usize, since: Instant) -> bool {
    if protection(page) != Some(PAGE_READWRITE) {
        return false;
    }
    // In the table before the protection: a fault finds it there.
    {
        let mut probes = PROBES.lock().unwrap_or_else(|e| e.into_inner());
        let probes = probes.get_or_insert_with(HashMap::new);
        if probes.len() >= MOST || probes.contains_key(&page) {
            return false;
        }
        probes.insert(page, since);
    }
    let mut old = 0;
    // SAFETY: as in `protect`.
    let made = unsafe { VirtualProtect(page as *const _, PAGE, PAGE_NOACCESS, &mut old) != 0 };
    if made && old == PAGE_READWRITE {
        return true;
    }
    // Another thread changed it between the look and the change (a guard):
    // it is given back as that thread left it.
    if made {
        protect(page, old);
    }
    if let Some(p) = PROBES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        p.remove(&page);
    }
    false
}

/// The kernel or the runtime is about to touch `[at, at + len)` (a file
/// read, a change of mapping), which does not fault into a handler: the
/// probes there are taken back first, counted as lost.
pub(crate) fn clear(at: usize, len: usize) {
    if !on() || len == 0 {
        return;
    }
    let (from, to) = (at & !(PAGE - 1), at.saturating_add(len));
    let pages: Vec<usize> = {
        let mut probes = PROBES.lock().unwrap_or_else(|e| e.into_inner());
        let Some(p) = probes.as_mut() else {
            return;
        };
        if p.is_empty() {
            return;
        }
        let pages: Vec<usize> = if (to - from) / PAGE < p.len() {
            (from..to).step_by(PAGE).filter(|q| p.contains_key(q)).collect()
        } else {
            p.keys().copied().filter(|q| (from..to).contains(q)).collect()
        };
        for q in &pages {
            p.remove(q);
        }
        pages
    };
    for page in pages {
        release(page);
        if protection(page) == Some(PAGE_NOACCESS) {
            protect(page, PAGE_READWRITE);
        }
        STATS[KERNEL].fetch_add(1, Relaxed);
    }
}

/// Probes taken back lately, any way: a fault on one of them from a thread
/// that came second is the probe's, not a real one.
static RELEASED: [AtomicU64; 256] = [const { AtomicU64::new(0) }; 256];
static RELEASED_AT: AtomicU64 = AtomicU64::new(0);

fn release(page: usize) {
    let i = RELEASED_AT.fetch_add(1, Relaxed) as usize % RELEASED.len();
    RELEASED[i].store(page as u64, Relaxed);
}

fn released(page: usize) -> bool {
    RELEASED.iter().any(|r| r.load(Relaxed) == page as u64)
}

/// Whether `at` (an instruction) is in our own executable.
fn ours(at: usize) -> bool {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    static RANGE: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();
    let (from, to) = *RANGE.get_or_init(|| {
        // SAFETY: our own module, always loaded.
        let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
        // SAFETY: the image's headers are mapped at its base.
        let size = unsafe {
            let pe = base + *((base + 0x3c) as *const u32) as usize;
            *((pe + 0x18 + 0x38) as *const u32) as usize
        };
        (base, base + size)
    });
    (from..to).contains(&at)
}

fn install() {
    use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, NTSTATUS};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    unsafe extern "system" fn on_fault(info: *mut EXCEPTION_POINTERS) -> i32 {
        // SAFETY: the system passes the exception being dispatched.
        let r = unsafe { &*(*info).ExceptionRecord };
        if r.ExceptionCode != EXCEPTION_ACCESS_VIOLATION as NTSTATUS || r.NumberParameters < 2 {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let page = r.ExceptionInformation[1] & !(PAGE - 1);
        let since = {
            let mut probes = PROBES.lock().unwrap_or_else(|e| e.into_inner());
            match probes.as_mut().and_then(|p| p.remove(&page)) {
                Some(t) => t,
                None => {
                    drop(probes);
                    // Another thread faulted on the same probe first and is
                    // opening it, or has: this access is tried again.
                    // Only when the page is open again: a page read-only for
                    // a guard is the next handler's (tried again here, that
                    // write faulted for ever: run 20261126-145158 hung).
                    if released(page) {
                        for _ in 0..1000 {
                            match protection(page) {
                                Some(PAGE_READWRITE) => return EXCEPTION_CONTINUE_EXECUTION,
                                Some(PAGE_NOACCESS) => std::hint::spin_loop(),
                                _ => break,
                            }
                        }
                    }
                    return EXCEPTION_CONTINUE_SEARCH;
                }
            }
        };
        release(page);
        if protection(page) != Some(PAGE_NOACCESS) {
            // Another protection took the page over (a guard): its fault.
            STATS[LOST].fetch_add(1, Relaxed);
            return EXCEPTION_CONTINUE_SEARCH;
        }
        protect(page, PAGE_READWRITE);
        let write = r.ExceptionInformation[0] == 1;
        let at = r.ExceptionAddress as usize;
        let which = if crate::safecopy::failing_exit(at).is_some() || ours(at) {
            // Ours first (the next refresh or landing). (Standing the probe
            // again for the title's later touches hung the title: run
            // 20261126-143039; not done.)
            // Who called: the stack through the system's dispatch, our own
            // frames after the copy's (callers of the copy, 3 of them).
            let mut frames = [std::ptr::null_mut(); 40];
            // SAFETY: a buffer of that many frames.
            let n = unsafe {
                windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace(0, 40, frames.as_mut_ptr(), std::ptr::null_mut())
            } as usize;
            let mut key = [0usize; 3];
            let mut k = 0;
            let mut past = false;
            for f in &frames[..n] {
                let f = *f as usize;
                if !ours(f) {
                    past = true;
                    continue;
                }
                // Our handler's own frames come before the system's.
                if past && k < 3 {
                    key[k] = f;
                    k += 1;
                }
            }
            let mut sites = SITES.lock().unwrap_or_else(|e| e.into_inner());
            *sites.get_or_insert_with(HashMap::new).entry(key).or_default() += 1;
            drop(sites);
            if write { OURS_WRITE } else { OUR_COPY }
        } else if ours(at) {
            if write { OURS_WRITE } else { OURS_READ }
        } else {
            let ms = since.elapsed().as_millis();
            STATS[AFTER + usize::from(ms >= 5) + usize::from(ms >= 33) + usize::from(ms >= 100)].fetch_add(1, Relaxed);
            if write { TITLE_WRITE } else { TITLE_READ }
        };
        STATS[which].fetch_add(1, Relaxed);
        EXCEPTION_CONTINUE_EXECUTION
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: the handler touches only the probes and their protections.
    ONCE.call_once(|| unsafe {
        AddVectoredExceptionHandler(1, Some(on_fault));
    });
}

/// For the frame-rate line: probes too old are taken back, and what was seen.
pub(crate) fn log() {
    if !on() {
        return;
    }
    let old: Vec<usize> = {
        let mut probes = PROBES.lock().unwrap_or_else(|e| e.into_inner());
        let Some(p) = probes.as_mut() else {
            return;
        };
        let now = Instant::now();
        let old: Vec<usize> = p.iter().filter(|(_, t)| now - **t > LIFE).map(|(k, _)| *k).collect();
        // Out of the table after the protection: a fault meanwhile finds it.
        old
    };
    for page in old {
        let still = protection(page) == Some(PAGE_NOACCESS);
        release(page);
        if still {
            protect(page, PAGE_READWRITE);
        }
        let was = PROBES.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|p| p.remove(&page));
        if was.is_some() {
            STATS[if still { UNTOUCHED } else { LOST }].fetch_add(1, Relaxed);
        }
    }
    let s: Vec<u64> = STATS.iter().map(|s| s.swap(0, Relaxed)).collect();
    let mut sites: Vec<(u64, [usize; 3])> =
        SITES.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default().into_iter().map(|(a, n)| (n, a)).collect();
    sites.sort_unstable_by(|a, b| b.cmp(a));
    let base = {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        // SAFETY: our own module.
        unsafe { GetModuleHandleW(std::ptr::null()) as usize }
    };
    let sites: Vec<String> = sites
        .iter()
        .take(4)
        .map(|(n, a)| {
            let at: Vec<String> = a.iter().map(|f| format!("victory.exe+{:#x}", f.wrapping_sub(base))).collect();
            format!("{n}x [{}]", at.join(" < "))
        })
        .collect();
    tracing::info!("read probe: our first touches at {}", sites.join(", "));
    tracing::info!(
        "read probe (VICTORY_READ_PROBE={}): {} pages probed after landings; touched by the title {} read {} written \
         (after <5 ms {}, <33 ms {}, <100 ms {}, later {}); by our own code first {} read {} [unused] {} written (made probes again); \
         untouched for 2 s {}; taken over by another protection {}; taken back before the kernel or a mapping change {}",
        stride(),
        s[PROBED],
        s[TITLE_READ],
        s[TITLE_WRITE],
        s[AFTER],
        s[AFTER + 1],
        s[AFTER + 2],
        s[AFTER + 3],
        s[OUR_COPY],
        s[OURS_READ],
        s[OURS_WRITE],
        s[UNTOUCHED],
        s[LOST],
        s[KERNEL],
    );
}
