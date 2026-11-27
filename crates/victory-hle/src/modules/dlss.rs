//! `amd_fidelityfx_loader_xbox.dll` → NVIDIA DLSS 4 Super Resolution (`VICTORY_DLSS`).
//!
//! Intercepts the title's console FidelityFX Upscaler (renderer 7) API (`ffxCreateContext`,
//! `ffxDestroyContext`, `ffxConfigure`, `ffxQuery`, `ffxDispatch`) and routes temporal
//! upscaling to NVIDIA's host NGX D3D12 runtime (`_nvngx.dll` + `nvngx_dlss.dll`).
//!
//! Switches:
//! - `VICTORY_DLSS=dlaa|quality|balanced|performance|ultra-performance|0`
//! - `VICTORY_DLSS_DIR=<folder>` (folder containing `nvngx_dlss.dll`)
//! - `VICTORY_DLSS_SCALE=<0.33..=1.0>` (optional render-scale override)
//! - `VICTORY_DLSS_PRESET=K|J|E|D|C|default` (default `K`: DLSS 4 Transformer)
//! - `VICTORY_DLSS_SHARPNESS=<0.0..=1.0>` (optional sharpness override)
//! - `VICTORY_DLSS_JITTER_SIGN=1|-1`, `VICTORY_DLSS_MV_SIGN=1|-1`
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::core::Interface;

use crate::{HleModule, hle_export};

const DLSS_DLL: &str = "nvngx_dlss.dll";

// FFX API return codes.
const OK: u32 = 0;
const UNKNOWN_TYPE: u32 = 2;
const NO_PROVIDER: u32 = 4;
const PARAMETER: u32 = 6;

// FFX API descriptor type IDs.
const CREATE_UPSCALE: u64 = 0x1_0000;
const DISPATCH_UPSCALE: u64 = 0x1_0001;
const GET_UPSCALE_RATIO: u64 = 0x1_0002;
const GET_RENDER_RESOLUTION: u64 = 0x1_0003;
const GET_JITTER_PHASE_COUNT: u64 = 0x1_0004;
const GET_JITTER_OFFSET: u64 = 0x1_0005;
const MEMORY_USAGE: u64 = 0x1_0008;
const MEMORY_USAGE_WITH_DEVICE: u64 = 0x1_0009;
const GET_VERSIONS: u64 = 4;
const GET_PROVIDER_VERSION: u64 = 6;

const DISPLAY_RESOLUTION_MOTION_VECTORS: u32 = 1 << 1;

// NGX API constants.
const NGX_SUCCESS: u32 = 1;
const NGX_FEATURE_SUPERSAMPLING: u32 = 1;
const NGX_SDK_VERSION_15: u32 = 0x0000_0015;
const NGX_SDK_VERSION_14: u32 = 0x0000_0014;
const NGX_APP_ID: u64 = 0x2313_1313;

/// Preset for `VICTORY_DLSS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DlssPreset {
    Dlaa,
    Quality,
    Balanced,
    Performance,
    UltraPerformance,
}

impl DlssPreset {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "dlaa" | "native" => Some(Self::Dlaa),
            "quality" | "1" | "true" => Some(Self::Quality),
            "balanced" => Some(Self::Balanced),
            "performance" | "perf" => Some(Self::Performance),
            "ultra-performance" | "ultraperf" | "ultra_performance" => Some(Self::UltraPerformance),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dlaa => "dlaa",
            Self::Quality => "quality",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
            Self::UltraPerformance => "ultra-performance",
        }
    }

    /// FFX mode value stored by GTA VI at `[r14 + 0x90]` (1..=4, with 5 = DLAA).
    pub fn ffx_mode(self) -> u8 {
        match self {
            Self::Quality => 1,
            Self::Balanced => 2,
            Self::Performance => 3,
            Self::UltraPerformance => 4,
            Self::Dlaa => 5,
        }
    }

    /// NGX `NVSDK_NGX_PerfQuality_Value`.
    pub fn ngx_perf_quality(self) -> i32 {
        match self {
            Self::Performance => 0,
            Self::Balanced => 1,
            Self::Quality => 2,
            Self::UltraPerformance => 3,
            Self::Dlaa => 5,
        }
    }

    pub fn default_scale(self) -> f32 {
        match self {
            Self::Dlaa => 1.0,
            Self::Quality => 2.0 / 3.0,
            Self::Balanced => 1.0 / 1.7,
            Self::Performance => 0.5,
            Self::UltraPerformance => 1.0 / 3.0,
        }
    }

    /// Effective scale honoring optional `VICTORY_DLSS_SCALE` override (`0.33..=1.0`).
    pub fn effective_scale(self) -> f32 {
        if let Ok(raw) = std::env::var("VICTORY_DLSS_SCALE")
            && let Ok(v) = raw.trim().parse::<f32>()
            && (0.33..=1.0).contains(&v)
        {
            return v;
        }
        self.default_scale()
    }
}

/// Parses `VICTORY_DLSS`, returning `Ok(None)` when unset or `0`.
pub fn requested() -> Result<Option<DlssPreset>, String> {
    match std::env::var("VICTORY_DLSS") {
        Err(std::env::VarError::NotPresent) => Ok(None),
        Ok(val) => {
            let trimmed = val.trim();
            if trimmed.is_empty() || trimmed == "0" {
                return Ok(None);
            }
            DlssPreset::from_name(trimmed)
                .map(Some)
                .ok_or_else(|| {
                    format!(
                        "VICTORY_DLSS={trimmed}: expected dlaa, quality, balanced, performance, ultra-performance or 0"
                    )
                })
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Resolves the folder containing `nvngx_dlss.dll` from `VICTORY_DLSS_DIR` or
/// known local installations on this PC.
pub fn resolve_dlss_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("VICTORY_DLSS_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    let candidates = [
        r"C:\Games\mkw-recomp",
        r"C:\Program Files (x86)\Steam\steamapps\common\Poppy Playtime\WindowsNoEditor",
        r"C:\Program Files (x86)\Steam\steamapps\common\Overwatch",
    ];
    candidates
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.join(DLSS_DLL).is_file())
}

// ============================================================================
// FFX ABI types (matching retail Xbox Series binary layout)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    kind: u64,
    next: *mut Header,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render: [u32; 2],
    max_output: [u32; 2],
    message: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Resource {
    resource: *mut c_void,
    description: [u32; 8],
    state: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DispatchUpscale {
    header: Header,
    list: *mut c_void,
    resources: [Resource; 7],
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    render_size: [u32; 2],
    upscale_size: [u32; 2],
    settings: [u32; 10],
}

const _: () = assert!(size_of::<CreateUpscale>() == 0x30);
const _: () = assert!(size_of::<Resource>() == 0x30);
const _: () = assert!(size_of::<DispatchUpscale>() == 0x1b0);

#[repr(C)]
#[derive(Clone, Copy)]
struct GetVersions {
    header: Header,
    create_kind: u64,
    device: *mut c_void,
    count: *mut u64,
    ids: *mut u64,
    names: *mut *const c_char,
}

#[repr(C)]
struct ProviderVersion {
    header: Header,
    id: u64,
    name: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GetUpscaleRatio {
    header: Header,
    quality_mode: u32,
    out_ratio: *mut f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GetRenderResolution {
    header: Header,
    display_width: u32,
    display_height: u32,
    quality_mode: u32,
    out_render_width: *mut u32,
    out_render_height: *mut u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GetJitterPhaseCount {
    header: Header,
    render_width: u32,
    display_width: u32,
    out_phase_count: *mut i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GetJitterOffset {
    header: Header,
    index: i32,
    phase_count: i32,
    out_x: *mut f32,
    out_y: *mut f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MemoryUsageQuery {
    header: Header,
    usage: *mut [u64; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MemoryUsageWithDevice {
    header: Header,
    device: *mut c_void,
    max_render: [u32; 2],
    max_output: [u32; 2],
    flags: u32,
    usage: *mut [u64; 2],
}

// ============================================================================
// Pure-Rust NVIDIA NGX FFI & MSVC x64 Parameter Vtable
// ============================================================================

#[repr(C)]
struct NgxPathListInfo {
    path: *const *const u16,
    length: u32,
}

#[repr(C)]
struct NgxLoggingInfo {
    callback: Option<unsafe extern "C" fn(*const c_char, u32, u32)>,
    min_level: u32,
    disable_other_sinks: bool,
}

#[repr(C)]
struct NgxFeatureCommonInfo {
    path_list: NgxPathListInfo,
    internal_data: *const c_void,
    logging: NgxLoggingInfo,
}

/// MSVC x64 C++ virtual table layout for `NVSDK_NGX_Parameter`.
/// MSVC groups overloads by method name and places each group in reverse
/// source-declaration order.
#[repr(C)]
struct NgxParameterVtbl {
    set_void_ptr: unsafe extern "system" fn(*mut NgxParameter, *const c_char, *mut c_void),
    set_d3d12_resource: unsafe extern "system" fn(*mut NgxParameter, *const c_char, *mut c_void),
    set_d3d11_resource: unsafe extern "system" fn(*mut NgxParameter, *const c_char, *mut c_void),
    set_i: unsafe extern "system" fn(*mut NgxParameter, *const c_char, i32),
    set_ui: unsafe extern "system" fn(*mut NgxParameter, *const c_char, u32),
    set_d: unsafe extern "system" fn(*mut NgxParameter, *const c_char, f64),
    set_f: unsafe extern "system" fn(*mut NgxParameter, *const c_char, f32),
    set_ull: unsafe extern "system" fn(*mut NgxParameter, *const c_char, u64),
    get_void_ptr: unsafe extern "system" fn(*const NgxParameter, *const c_char, *mut *mut c_void) -> u32,
    get_d3d12_resource: unsafe extern "system" fn(*const NgxParameter, *const c_char, *mut *mut c_void) -> u32,
    get_d3d11_resource: unsafe extern "system" fn(*const NgxParameter, *const c_char, *mut *mut c_void) -> u32,
    get_i: unsafe extern "system" fn(*const NgxParameter, *const c_char, *mut i32) -> u32,
    get_ui: unsafe extern "system" fn(*const NgxParameter, *const c_char, *mut u32) -> u32,
    get_d: unsafe extern "system" fn(*const NgxParameter, *const c_char, *mut f64) -> u32,
    get_f: unsafe extern "system" fn(*const NgxParameter, *const c_char, *mut f32) -> u32,
    get_ull: unsafe extern "system" fn(*const NgxParameter, *const c_char, *mut u64) -> u32,
    reset: unsafe extern "system" fn(*mut NgxParameter),
}

#[repr(C)]
pub(crate) struct NgxParameter {
    vtbl: *const NgxParameterVtbl,
}

impl NgxParameter {
    unsafe fn set_ui(&mut self, name: &CStr, val: u32) {
        unsafe { ((*self.vtbl).set_ui)(self, name.as_ptr(), val) };
    }
    unsafe fn set_i(&mut self, name: &CStr, val: i32) {
        unsafe { ((*self.vtbl).set_i)(self, name.as_ptr(), val) };
    }
    unsafe fn set_f(&mut self, name: &CStr, val: f32) {
        unsafe { ((*self.vtbl).set_f)(self, name.as_ptr(), val) };
    }
    unsafe fn set_d3d12(&mut self, name: &CStr, res: *mut c_void) {
        unsafe { ((*self.vtbl).set_d3d12_resource)(self, name.as_ptr(), res) };
    }
    #[cfg(test)]
    unsafe fn set_ull(&mut self, name: &CStr, val: u64) {
        unsafe { ((*self.vtbl).set_ull)(self, name.as_ptr(), val) };
    }
    #[cfg(test)]
    unsafe fn set_d(&mut self, name: &CStr, val: f64) {
        unsafe { ((*self.vtbl).set_d)(self, name.as_ptr(), val) };
    }
    #[cfg(test)]
    unsafe fn set_void(&mut self, name: &CStr, val: *mut c_void) {
        unsafe { ((*self.vtbl).set_void_ptr)(self, name.as_ptr(), val) };
    }
    unsafe fn get_ui(&self, name: &CStr) -> Option<u32> {
        let mut out = 0u32;
        let code = unsafe { ((*self.vtbl).get_ui)(self, name.as_ptr(), &mut out) };
        (code == NGX_SUCCESS).then_some(out)
    }
    unsafe fn get_i(&self, name: &CStr) -> Option<i32> {
        let mut out = 0i32;
        let code = unsafe { ((*self.vtbl).get_i)(self, name.as_ptr(), &mut out) };
        (code == NGX_SUCCESS).then_some(out)
    }
    #[cfg(test)]
    unsafe fn get_f(&self, name: &CStr) -> Option<f32> {
        let mut out = 0.0f32;
        let code = unsafe { ((*self.vtbl).get_f)(self, name.as_ptr(), &mut out) };
        (code == NGX_SUCCESS).then_some(out)
    }
    #[cfg(test)]
    unsafe fn get_ull(&self, name: &CStr) -> Option<u64> {
        let mut out = 0u64;
        let code = unsafe { ((*self.vtbl).get_ull)(self, name.as_ptr(), &mut out) };
        (code == NGX_SUCCESS).then_some(out)
    }
    #[cfg(test)]
    unsafe fn get_d(&self, name: &CStr) -> Option<f64> {
        let mut out = 0.0f64;
        let code = unsafe { ((*self.vtbl).get_d)(self, name.as_ptr(), &mut out) };
        (code == NGX_SUCCESS).then_some(out)
    }
    #[cfg(test)]
    unsafe fn get_void(&self, name: &CStr) -> Option<*mut c_void> {
        let mut out = null_mut();
        let code = unsafe { ((*self.vtbl).get_void_ptr)(self, name.as_ptr(), &mut out) };
        (code == NGX_SUCCESS).then_some(out)
    }
    #[cfg(test)]
    unsafe fn get_d3d12(&self, name: &CStr) -> Option<*mut c_void> {
        let mut out = null_mut();
        let code = unsafe { ((*self.vtbl).get_d3d12_resource)(self, name.as_ptr(), &mut out) };
        (code == NGX_SUCCESS).then_some(out)
    }
    unsafe fn reset(&mut self) {
        unsafe { ((*self.vtbl).reset)(self) };
    }
}

type FnInitExt = unsafe extern "C" fn(
    u64,
    *const u16,
    *mut c_void,
    u32,
    *const NgxFeatureCommonInfo,
) -> u32;
type FnAllocateParameters = unsafe extern "C" fn(*mut *mut NgxParameter) -> u32;
type FnGetCapabilityParameters = unsafe extern "C" fn(*mut *mut NgxParameter) -> u32;
type FnDestroyParameters = unsafe extern "C" fn(*mut NgxParameter) -> u32;
type FnCreateFeature =
    unsafe extern "C" fn(*mut c_void, u32, *const NgxParameter, *mut *mut c_void) -> u32;
type FnReleaseFeature = unsafe extern "C" fn(*mut c_void) -> u32;
type FnEvaluateFeature =
    unsafe extern "C" fn(*mut c_void, *const c_void, *const NgxParameter, *const c_void) -> u32;

struct Library(windows_sys::Win32::Foundation::HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: owned HMODULE from LoadLibraryExW.
        unsafe { windows_sys::Win32::Foundation::FreeLibrary(self.0) };
    }
}

struct NgxHost {
    _library: Library,
    _dlss_dir_wide: Box<[u16]>,
    _path_ptrs: Box<[*const u16; 1]>,
    _data_dir_wide: Box<[u16]>,
    device: ID3D12Device,
    init_ext: FnInitExt,
    allocate_params: FnAllocateParameters,
    get_cap_params: FnGetCapabilityParameters,
    destroy_params: FnDestroyParameters,
    create_feature: FnCreateFeature,
    release_feature: FnReleaseFeature,
    evaluate_feature: FnEvaluateFeature,
    ngx_initialized: AtomicBool,
    preset: DlssPreset,
    render_preset: u32,
    sharpness_override: Option<f32>,
    jitter_sign: f32,
    mv_sign: f32,
}

unsafe impl Send for NgxHost {}
unsafe impl Sync for NgxHost {}

static HOST: OnceLock<NgxHost> = OnceLock::new();
static NEXT_HANDLE: AtomicUsize = AtomicUsize::new(0x1000_0000);

struct DlssContext {
    live: bool,
    flags: u32,
    max_render: [u32; 2],
    max_output: [u32; 2],
    ngx_params: *mut NgxParameter,
    ngx_handle: Option<*mut c_void>,
    created_render: [u32; 2],
    created_output: [u32; 2],
    first_dispatch: std::sync::Once,
}

unsafe impl Send for DlssContext {}
unsafe impl Sync for DlssContext {}

static CONTEXTS: Mutex<BTreeMap<usize, Arc<Mutex<DlssContext>>>> = Mutex::new(BTreeMap::new());

macro_rules! once {
    ($level:ident, $($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::$level!($($arg)*));
    }};
}

unsafe extern "C" fn ngx_log_callback(msg: *const c_char, _level: u32, _feature: u32) {
    if msg.is_null() {
        return;
    }
    let text = unsafe { CStr::from_ptr(msg) }.to_string_lossy();
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        tracing::debug!(ngx = trimmed, "NGX");
    }
}

fn to_wide_nul(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain([0]).collect()
}

fn find_ngx_core_dll() -> Result<PathBuf, String> {
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegGetValueW, RegOpenKeyExW,
    };
    let subkey: Vec<u16> = "SYSTEM\\CurrentControlSet\\Services\\nvlddmkm\\NGXCore\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "NGXPath\0".encode_utf16().collect();
    let mut hkey = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey.as_ptr(), 0, KEY_READ, &mut hkey) } == 0 {
        let mut buf = vec![0u16; 512];
        let mut bytes = (buf.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                hkey,
                null(),
                value_name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        unsafe { RegCloseKey(hkey) };
        if status == 0 && bytes >= 2 {
            let len = (bytes as usize / 2).saturating_sub(1);
            let dir = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
            let candidate = dir.join("_nvngx.dll");
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    let repo = Path::new(r"C:\Windows\System32\DriverStore\FileRepository");
    if let Ok(entries) = std::fs::read_dir(repo) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with("nv_dispi.inf_") {
                let candidate = entry.path().join("_nvngx.dll");
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }
    Err(String::from("NVIDIA NGX driver runtime (_nvngx.dll) not found"))
}

fn parse_render_preset() -> u32 {
    match std::env::var("VICTORY_DLSS_PRESET")
        .ok()
        .as_deref()
        .map(|s| s.trim().to_ascii_uppercase())
        .as_deref()
    {
        Some("K") | None => 11, // DLSS 4 Transformer Preset K
        Some("J") => 10,
        Some("F") => 6,
        Some("E") => 5,
        Some("D") => 4,
        Some("C") => 3,
        Some("DEFAULT") | Some("0") => 0,
        Some(other) => other.parse().unwrap_or(11),
    }
}

fn parse_sign(env: &str) -> f32 {
    match std::env::var(env).ok().as_deref().map(str::trim) {
        Some("-1") | Some("-1.0") => -1.0,
        _ => 1.0,
    }
}

fn parse_sharpness_override() -> Option<f32> {
    std::env::var("VICTORY_DLSS_SHARPNESS")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .map(|v| v.clamp(0.0, 1.0))
}

/// Initializes NVIDIA NGX host linkage and enables the `amd_fidelityfx_loader_xbox.dll`
/// DLSS HLE module before `HleResolver` builds its registry.
pub fn enable(dir: &Path, preset: DlssPreset, data_dir: &Path) -> Result<(), String> {
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        LoadLibraryExW,
    };

    let abs_dir = std::path::absolute(dir).map_err(|e| e.to_string())?;
    let dlss_path = abs_dir.join(DLSS_DLL);
    if !dlss_path.is_file() {
        return Err(format!("no {DLSS_DLL} in {}", abs_dir.display()));
    }
    let ngx_path = find_ngx_core_dll()?;
    let ngx_wide = to_wide_nul(&ngx_path);
    let search = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
    let module = unsafe { LoadLibraryExW(ngx_wide.as_ptr(), null_mut(), search) };
    if module.is_null() {
        return Err(format!(
            "{} failed to load ({})",
            ngx_path.display(),
            std::io::Error::last_os_error()
        ));
    }
    let library = Library(module);
    let find = |name: &CStr| -> Result<*const c_void, String> {
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }
            .map(|f| f as *const c_void)
            .ok_or_else(|| format!("_nvngx.dll missing export {}", name.to_string_lossy()))
    };

    let device = victory_gpu::external::host_device().ok_or("there is no host D3D12 GPU")?;
    std::fs::create_dir_all(data_dir).map_err(|e| format!("dlss data dir: {e}"))?;

    let dlss_dir_wide: Box<[u16]> = to_wide_nul(&abs_dir).into_boxed_slice();
    let path_ptrs = Box::new([dlss_dir_wide.as_ptr()]);
    let data_dir_wide: Box<[u16]> = to_wide_nul(data_dir).into_boxed_slice();

    let host = unsafe {
        NgxHost {
            _library: library,
            _dlss_dir_wide: dlss_dir_wide,
            _path_ptrs: path_ptrs,
            _data_dir_wide: data_dir_wide,
            device,
            init_ext: std::mem::transmute::<*const c_void, FnInitExt>(find(c"NVSDK_NGX_D3D12_Init_Ext")?),
            allocate_params: std::mem::transmute::<*const c_void, FnAllocateParameters>(
                find(c"NVSDK_NGX_D3D12_AllocateParameters")?,
            ),
            get_cap_params: std::mem::transmute::<*const c_void, FnGetCapabilityParameters>(
                find(c"NVSDK_NGX_D3D12_GetCapabilityParameters")?,
            ),
            destroy_params: std::mem::transmute::<*const c_void, FnDestroyParameters>(
                find(c"NVSDK_NGX_D3D12_DestroyParameters")?,
            ),
            create_feature: std::mem::transmute::<*const c_void, FnCreateFeature>(
                find(c"NVSDK_NGX_D3D12_CreateFeature")?,
            ),
            release_feature: std::mem::transmute::<*const c_void, FnReleaseFeature>(
                find(c"NVSDK_NGX_D3D12_ReleaseFeature")?,
            ),
            evaluate_feature: std::mem::transmute::<*const c_void, FnEvaluateFeature>(
                find(c"NVSDK_NGX_D3D12_EvaluateFeature")?,
            ),
            ngx_initialized: AtomicBool::new(false),
            preset,
            render_preset: parse_render_preset(),
            sharpness_override: parse_sharpness_override(),
            jitter_sign: parse_sign("VICTORY_DLSS_JITTER_SIGN"),
            mv_sign: parse_sign("VICTORY_DLSS_MV_SIGN"),
        }
    };

    ensure_ngx_init(&host)?;
    HOST.set(host).map_err(|_| String::from("DLSS host already initialized"))?;
    tracing::info!(
        dir = %abs_dir.display(),
        ngx = %ngx_path.display(),
        mode = preset.name(),
        scale = preset.effective_scale(),
        render_preset = HOST.get().unwrap().render_preset,
        "DLSS 4: NVIDIA NGX D3D12 upscaler ready"
    );
    Ok(())
}

fn ensure_ngx_init(host: &NgxHost) -> Result<(), String> {
    if host.ngx_initialized.load(Ordering::Acquire) {
        return Ok(());
    }
    let common = NgxFeatureCommonInfo {
        path_list: NgxPathListInfo {
            path: host._path_ptrs.as_ptr(),
            length: 1,
        },
        internal_data: null(),
        logging: NgxLoggingInfo {
            callback: Some(ngx_log_callback),
            min_level: 1,
            disable_other_sinks: false,
        },
    };
    let mut res = unsafe {
        (host.init_ext)(
            NGX_APP_ID,
            host._data_dir_wide.as_ptr(),
            host.device.as_raw(),
            NGX_SDK_VERSION_15,
            &common,
        )
    };
    if res != NGX_SUCCESS {
        tracing::warn!(code = format_args!("{res:#x}"), "NGX_D3D12_Init_Ext(0x15) failed; trying 0x14");
        res = unsafe {
            (host.init_ext)(
                NGX_APP_ID,
                host._data_dir_wide.as_ptr(),
                host.device.as_raw(),
                NGX_SDK_VERSION_14,
                &common,
            )
        };
    }
    if res != NGX_SUCCESS {
        return Err(format!("NVSDK_NGX_D3D12_Init_Ext failed ({res:#x})"));
    }
    let mut caps: *mut NgxParameter = null_mut();
    let cap_res = unsafe { (host.get_cap_params)(&mut caps) };
    if cap_res == NGX_SUCCESS && !caps.is_null() {
        let dlss_avail = unsafe { (*caps).get_ui(c"SuperSampling.Available") }
            .or_else(|| unsafe { (*caps).get_i(c"SuperSampling.Available") }.map(|v| v as u32));
        tracing::info!(
            cap_res = format_args!("{cap_res:#x}"),
            ?dlss_avail,
            "NGX D3D12 capabilities queried"
        );
    }
    host.ngx_initialized.store(true, Ordering::Release);
    Ok(())
}

/// Whether NVIDIA DLSS is registered to serve `amd_fidelityfx_loader_xbox.dll`.
pub fn serving() -> bool {
    HOST.get().is_some()
}

/// Translates FFX upscale create flags (`FFX_UPSCALE_ENABLE_*`) to `NVSDK_NGX_DLSS_Feature_Flags`.
pub fn translate_ffx_flags_to_dlss(ffx_flags: u32, has_exposure_tex: bool) -> i32 {
    let mut dlss = 0u32;
    if ffx_flags & (1 << 0) != 0 {
        dlss |= 1 << 0; // IsHDR
    }
    if ffx_flags & DISPLAY_RESOLUTION_MOTION_VECTORS == 0 {
        dlss |= 1 << 1; // MVLowRes (inverted vs FFX DISPLAY_RESOLUTION_MOTION_VECTORS)
    }
    if ffx_flags & (1 << 2) != 0 {
        dlss |= 1 << 2; // MVJittered
    }
    if ffx_flags & (1 << 3) != 0 {
        dlss |= 1 << 3; // DepthInverted
    }
    if (ffx_flags & (1 << 5) != 0) || !has_exposure_tex {
        dlss |= 1 << 6; // AutoExposure
    }
    dlss as i32
}

fn halton(mut index: u32, base: u32) -> f32 {
    let mut f = 1.0f32;
    let mut r = 0.0f32;
    while index > 0 {
        f /= base as f32;
        r += f * (index % base) as f32;
        index /= base;
    }
    r
}

pub fn jitter_phase_count(render_width: u32, display_width: u32) -> i32 {
    let ratio = display_width.max(1) as f32 / render_width.max(1) as f32;
    (8.0 * ratio * ratio).ceil().max(8.0) as i32
}

pub fn jitter_offset(index: i32, phase_count: i32) -> (f32, f32) {
    let phase = phase_count.max(1);
    let idx = (index.rem_euclid(phase) + 1) as u32;
    (halton(idx, 2) - 0.5, halton(idx, 3) - 0.5)
}

fn scale_for_ffx_mode(preset: DlssPreset, mode: u32) -> f32 {
    let custom = std::env::var("VICTORY_DLSS_SCALE")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| (0.33..=1.0).contains(v));
    if let Some(s) = custom {
        return s;
    }
    match mode {
        1 => 2.0 / 3.0,
        2 => 1.0 / 1.7,
        3 => 0.5,
        4 => 1.0 / 3.0,
        5 => 1.0,
        _ => preset.default_scale(),
    }
}

fn fits(extent: [u32; 2], maximum: [u32; 2]) -> bool {
    extent[0] != 0 && extent[1] != 0 && extent[0] <= maximum[0] && extent[1] <= maximum[1]
}

fn dispatch_output(
    render: [u32; 2],
    output: [u32; 2],
    max_render: [u32; 2],
    max_output: [u32; 2],
) -> Option<[u32; 2]> {
    let output = if output == [0, 0] { max_output } else { output };
    (fits(render, max_render) && fits(output, max_output) && fits(render, output)).then_some(output)
}

fn set_render_preset_hints(params: &mut NgxParameter, preset_id: u32) {
    if preset_id == 0 {
        return;
    }
    for key in [
        c"DLSS.Hint.Render.Preset.DLAA",
        c"DLSS.Hint.Render.Preset.Quality",
        c"DLSS.Hint.Render.Preset.Balanced",
        c"DLSS.Hint.Render.Preset.Performance",
        c"DLSS.Hint.Render.Preset.UltraPerformance",
    ] {
        unsafe { params.set_ui(key, preset_id) };
    }
}

extern "C" fn ffxCreateContext(
    context: *mut *mut c_void,
    desc: *mut Header,
    _memory: *const c_void,
) -> u32 {
    let Some(host) = HOST.get() else {
        return NO_PROVIDER;
    };
    if context.is_null() || desc.is_null() {
        return PARAMETER;
    }
    let kind = unsafe { (*desc).kind };
    if kind != CREATE_UPSCALE {
        once!(warn, kind = format_args!("{kind:#x}"), "DLSS: only upscale contexts are supported");
        return NO_PROVIDER;
    }
    let upscale = unsafe { desc.cast::<CreateUpscale>().read() };
    let mut params: *mut NgxParameter = null_mut();
    let res = unsafe { (host.allocate_params)(&mut params) };
    if res != NGX_SUCCESS || params.is_null() {
        tracing::error!(code = format_args!("{res:#x}"), "DLSS: NGX AllocateParameters failed");
        return NO_PROVIDER;
    }
    let handle_val = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    unsafe { *context = handle_val as *mut c_void };
    let ctx = Arc::new(Mutex::new(DlssContext {
        live: true,
        flags: upscale.flags,
        max_render: upscale.max_render,
        max_output: upscale.max_output,
        ngx_params: params,
        ngx_handle: None,
        created_render: [0, 0],
        created_output: [0, 0],
        first_dispatch: std::sync::Once::new(),
    }));
    CONTEXTS.lock().unwrap_or_else(|e| e.into_inner()).insert(handle_val, ctx);
    tracing::info!(
        handle = format_args!("{handle_val:#x}"),
        max_render = ?upscale.max_render,
        max_output = ?upscale.max_output,
        flags = format_args!("{:#x}", upscale.flags),
        "DLSS 4: created upscaler context"
    );
    OK
}

extern "C" fn ffxDestroyContext(context: *mut *mut c_void, _memory: *const c_void) -> u32 {
    let Some(host) = HOST.get() else {
        return NO_PROVIDER;
    };
    if context.is_null() {
        return PARAMETER;
    }
    let handle_val = unsafe { *context } as usize;
    let ctx = CONTEXTS.lock().unwrap_or_else(|e| e.into_inner()).remove(&handle_val);
    let Some(ctx) = ctx else { return PARAMETER };
    victory_gpu::external::finish_submitted();
    let mut guard = ctx.lock().unwrap_or_else(|e| e.into_inner());
    guard.live = false;
    if let Some(ngx_handle) = guard.ngx_handle.take() {
        unsafe { (host.release_feature)(ngx_handle) };
    }
    if !guard.ngx_params.is_null() {
        unsafe { (host.destroy_params)(guard.ngx_params) };
        guard.ngx_params = null_mut();
    }
    unsafe { *context = null_mut() };
    OK
}

extern "C" fn ffxConfigure(_context: *mut *mut c_void, desc: *mut Header) -> u32 {
    if !desc.is_null() {
        let kind = unsafe { (*desc).kind };
        once!(debug, kind = format_args!("{kind:#x}"), "DLSS: ffxConfigure ignored (no-op)");
    }
    OK
}

extern "C" fn ffxQuery(_context: *mut *mut c_void, desc: *mut Header) -> u32 {
    let Some(host) = HOST.get() else {
        return NO_PROVIDER;
    };
    if desc.is_null() {
        return PARAMETER;
    }
    let kind = unsafe { (*desc).kind };
    match kind {
        GET_VERSIONS => {
            let q = unsafe { &mut *desc.cast::<GetVersions>() };
            if !q.count.is_null() {
                unsafe { *q.count = 1 };
            }
            if !q.ids.is_null() {
                unsafe { *q.ids = 0x0003_0001_0005 };
            }
            if !q.names.is_null() {
                unsafe { *q.names = c"3.1.5".as_ptr() };
            }
            OK
        }
        GET_PROVIDER_VERSION => {
            let q = unsafe { &mut *desc.cast::<ProviderVersion>() };
            q.id = 0x0003_0001_0005;
            q.name = c"3.1.5".as_ptr();
            OK
        }
        GET_UPSCALE_RATIO => {
            let q = unsafe { &*desc.cast::<GetUpscaleRatio>() };
            if !q.out_ratio.is_null() {
                let scale = scale_for_ffx_mode(host.preset, q.quality_mode);
                unsafe { *q.out_ratio = 1.0 / scale };
            }
            OK
        }
        GET_RENDER_RESOLUTION => {
            let q = unsafe { &*desc.cast::<GetRenderResolution>() };
            let scale = scale_for_ffx_mode(host.preset, q.quality_mode);
            let rw = (((q.display_width as f32 * scale).round() as u32) & !1).max(2);
            let rh = (((q.display_height as f32 * scale).round() as u32) & !1).max(2);
            if !q.out_render_width.is_null() {
                unsafe { *q.out_render_width = rw };
            }
            if !q.out_render_height.is_null() {
                unsafe { *q.out_render_height = rh };
            }
            OK
        }
        GET_JITTER_PHASE_COUNT => {
            let q = unsafe { &*desc.cast::<GetJitterPhaseCount>() };
            if !q.out_phase_count.is_null() {
                unsafe { *q.out_phase_count = jitter_phase_count(q.render_width, q.display_width) };
            }
            OK
        }
        GET_JITTER_OFFSET => {
            let q = unsafe { &*desc.cast::<GetJitterOffset>() };
            let (jx, jy) = jitter_offset(q.index, q.phase_count);
            if !q.out_x.is_null() {
                unsafe { *q.out_x = jx };
            }
            if !q.out_y.is_null() {
                unsafe { *q.out_y = jy };
            }
            OK
        }
        MEMORY_USAGE => {
            let q = unsafe { &*desc.cast::<MemoryUsageQuery>() };
            if !q.usage.is_null() {
                unsafe { *q.usage = [64 << 20, 0] };
            }
            OK
        }
        MEMORY_USAGE_WITH_DEVICE => {
            let q = unsafe { &*desc.cast::<MemoryUsageWithDevice>() };
            if !q.usage.is_null() {
                unsafe { *q.usage = [64 << 20, 0] };
            }
            OK
        }
        _ => {
            once!(warn, kind = format_args!("{kind:#x}"), "DLSS: unhandled ffxQuery type");
            UNKNOWN_TYPE
        }
    }
}

extern "C" fn ffxDispatch(context: *mut *mut c_void, desc: *mut Header) -> u32 {
    let Some(host) = HOST.get() else {
        return NO_PROVIDER;
    };
    if context.is_null() || desc.is_null() {
        return PARAMETER;
    }
    let kind = unsafe { (*desc).kind };
    if kind != DISPATCH_UPSCALE {
        once!(warn, kind = format_args!("{kind:#x}"), "DLSS: only upscale dispatch is supported");
        return UNKNOWN_TYPE;
    }
    let dispatch = unsafe { desc.cast::<DispatchUpscale>().read() };
    if [0, 1, 2, 6].into_iter().any(|i| dispatch.resources[i].resource.is_null()) {
        once!(warn, "DLSS dispatch missing required color/depth/mv/output texture");
        return PARAMETER;
    }
    let handle_val = unsafe { *context } as usize;
    let ctx = CONTEXTS.lock().unwrap_or_else(|e| e.into_inner()).get(&handle_val).cloned();
    let Some(ctx) = ctx else { return PARAMETER };

    // Release an obsolete feature handle outside `external::record` if output grew.
    let mut old_to_release: Option<*mut c_void> = None;
    {
        let mut guard = ctx.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.live {
            return PARAMETER;
        }
        let Some(output_size) = dispatch_output(
            dispatch.render_size,
            dispatch.upscale_size,
            guard.max_render,
            guard.max_output,
        ) else {
            once!(
                warn,
                render = ?dispatch.render_size,
                output = ?dispatch.upscale_size,
                max_render = ?guard.max_render,
                max_output = ?guard.max_output,
                "DLSS rejected dispatch rectangle outside context bounds"
            );
            return PARAMETER;
        };
        if guard.ngx_handle.is_some()
            && (guard.created_output != output_size
                || dispatch.render_size[0] > guard.created_render[0]
                || dispatch.render_size[1] > guard.created_render[1])
        {
            old_to_release = guard.ngx_handle.take();
        }
    }
    if let Some(old) = old_to_release {
        victory_gpu::external::finish_submitted();
        unsafe { (host.release_feature)(old) };
    }

    let list = dispatch.list.cast::<victory_gpu::object::Object>().cast_const();
    victory_gpu::external::record(list, |rec| record_dlss(rec, host, &ctx, &dispatch))
        .unwrap_or_else(|| {
            once!(warn, "DLSS could not record onto title command list");
            PARAMETER
        })
}

fn record_dlss(
    rec: &victory_gpu::external::Recording<'_>,
    host: &NgxHost,
    ctx_arc: &Mutex<DlssContext>,
    dispatch: &DispatchUpscale,
) -> u32 {
    const COPY_SOURCE_UNUSED: u32 = 0;
    const NON_PIXEL_SRV: u32 = 0x40;
    const UNORDERED_ACCESS: u32 = 0x8;
    let _ = COPY_SOURCE_UNUSED;

    let mut textures: [Option<windows::Win32::Graphics::Direct3D12::ID3D12Resource>; 7] =
        [const { None }; 7];
    let mut formats = [0i32; 7];
    for (index, r) in dispatch.resources.iter().enumerate() {
        if r.resource.is_null() {
            continue;
        }
        if ![0usize, 1, 2, 3, 6].contains(&index) {
            continue;
        }
        let obj = r.resource.cast::<victory_gpu::object::Object>();
        if index < 6 && rec.prepare_input(obj).is_none() {
            once!(warn, index, "DLSS input could not be prepared");
            return PARAMETER;
        }
        let wanted = if index == 6 { UNORDERED_ACCESS } else { NON_PIXEL_SRV };
        let Some((tex, got_state)) = rec.texture(obj, wanted) else {
            once!(warn, index, "DLSS resource has no backing host texture");
            return PARAMETER;
        };
        if got_state != wanted {
            once!(
                warn,
                index,
                wanted = format_args!("{wanted:#x}"),
                got_state = format_args!("{got_state:#x}"),
                "DLSS resource denied required D3D12 state"
            );
            return PARAMETER;
        }
        formats[index] = unsafe { tex.GetDesc() }.Format.0;
        textures[index] = Some(tex);
    }

    let mut ctx = ctx_arc.lock().unwrap_or_else(|e| e.into_inner());
    let output_size = if dispatch.upscale_size == [0, 0] {
        ctx.max_output
    } else {
        dispatch.upscale_size
    };
    let params = unsafe { &mut *ctx.ngx_params };
    let has_exposure = textures[3].is_some();

    if ctx.ngx_handle.is_none() {
        let create_render = [
            ctx.max_render[0].max(dispatch.render_size[0]),
            ctx.max_render[1].max(dispatch.render_size[1]),
        ];
        let dlss_flags = translate_ffx_flags_to_dlss(ctx.flags, has_exposure);
        unsafe {
            params.reset();
            params.set_ui(c"CreationNodeMask", 1);
            params.set_ui(c"VisibilityNodeMask", 1);
            params.set_ui(c"Width", create_render[0]);
            params.set_ui(c"Height", create_render[1]);
            params.set_ui(c"OutWidth", output_size[0]);
            params.set_ui(c"OutHeight", output_size[1]);
            params.set_i(c"PerfQualityValue", host.preset.ngx_perf_quality());
            params.set_i(c"DLSS.Feature.Create.Flags", dlss_flags);
            set_render_preset_hints(params, host.render_preset);
        }
        let mut handle: *mut c_void = null_mut();
        let code = unsafe {
            (host.create_feature)(
                rec.commands().as_raw(),
                NGX_FEATURE_SUPERSAMPLING,
                ctx.ngx_params,
                &mut handle,
            )
        };
        if code != NGX_SUCCESS || handle.is_null() {
            once!(
                error,
                code = format_args!("{code:#x}"),
                render = ?create_render,
                output = ?output_size,
                dlss_flags = format_args!("{dlss_flags:#x}"),
                ?formats,
                "DLSS 4: NVSDK_NGX_D3D12_CreateFeature failed"
            );
            return NO_PROVIDER;
        }
        ctx.ngx_handle = Some(handle);
        ctx.created_render = create_render;
        ctx.created_output = output_size;
        tracing::info!(
            render = ?create_render,
            output = ?output_size,
            perf_quality = host.preset.name(),
            render_preset = host.render_preset,
            dlss_flags = format_args!("{dlss_flags:#x}"),
            ?formats,
            "DLSS 4: SuperResolution feature created"
        );
    }

    let handle = ctx.ngx_handle.unwrap();
    let enable_sharpening = (dispatch.settings[0] & 0xff) != 0;
    let ffx_sharpness = f32::from_bits(dispatch.settings[1]);
    let pre_exposure = f32::from_bits(dispatch.settings[3]);
    let reset = (dispatch.settings[4] & 0xff) != 0;

    let sharpness = host
        .sharpness_override
        .unwrap_or(if enable_sharpening { ffx_sharpness } else { 0.0 });
    let safe_pre_exposure = if pre_exposure > 0.0 && pre_exposure.is_finite() {
        pre_exposure
    } else {
        1.0
    };

    unsafe {
        params.set_d3d12(c"Color", textures[0].as_ref().unwrap().as_raw());
        params.set_d3d12(c"Depth", textures[1].as_ref().unwrap().as_raw());
        params.set_d3d12(c"MotionVectors", textures[2].as_ref().unwrap().as_raw());
        params.set_d3d12(c"Output", textures[6].as_ref().unwrap().as_raw());
        params.set_d3d12(
            c"ExposureTexture",
            textures[3].as_ref().map_or(null_mut(), |t| t.as_raw()),
        );
        params.set_f(c"DLSS.Pre.Exposure", safe_pre_exposure);
        params.set_f(c"Jitter.Offset.X", dispatch.jitter[0] * host.jitter_sign);
        params.set_f(c"Jitter.Offset.Y", dispatch.jitter[1] * host.jitter_sign);
        params.set_f(c"MV.Scale.X", dispatch.motion_scale[0] * host.mv_sign);
        params.set_f(c"MV.Scale.Y", dispatch.motion_scale[1] * host.mv_sign);
        params.set_i(c"Reset", i32::from(reset));
        params.set_f(c"Sharpness", sharpness);
        params.set_ui(c"DLSS.Render.Subrect.Dimensions.Width", dispatch.render_size[0]);
        params.set_ui(c"DLSS.Render.Subrect.Dimensions.Height", dispatch.render_size[1]);
    }

    let code = unsafe {
        (host.evaluate_feature)(rec.commands().as_raw(), handle, ctx.ngx_params, null())
    };
    if code == NGX_SUCCESS {
        let output_obj = dispatch.resources[6].resource.cast::<victory_gpu::object::Object>();
        victory_gpu::external::output_written(output_obj);
        ctx.first_dispatch.call_once(|| {
            tracing::info!(
                render = ?dispatch.render_size,
                output = ?output_size,
                jitter = ?dispatch.jitter,
                motion_scale = ?dispatch.motion_scale,
                pre_exposure = safe_pre_exposure,
                sharpness,
                ffx_flags = format_args!("{:#x}", ctx.flags),
                ?formats,
                "DLSS 4: first temporal upscale dispatch succeeded"
            );
        });
        OK
    } else {
        once!(
            error,
            code = format_args!("{code:#x}"),
            render = ?dispatch.render_size,
            output = ?output_size,
            "DLSS 4: NVSDK_NGX_D3D12_EvaluateFeature failed"
        );
        PARAMETER
    }
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "dlss",
        dlls: &["amd_fidelityfx_loader_xbox.dll"],
        exports: vec![
            hle_export!(ffxConfigure),
            hle_export!(ffxCreateContext),
            hle_export!(ffxDestroyContext),
            hle_export!(ffxDispatch),
            hle_export!(ffxQuery),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halton_jitter_and_phase_count_are_valid() {
        let p = jitter_phase_count(1280, 1920);
        assert_eq!(p, 18);
        for i in 0..p {
            let (x, y) = jitter_offset(i, p);
            assert!((-0.5..=0.5).contains(&x), "x={x}");
            assert!((-0.5..=0.5).contains(&y), "y={y}");
        }
    }

    #[test]
    fn ffx_flags_translate_to_dlss_flags() {
        // HDR + display-res MV off (low-res MV) + jittered + depth inverted + exposure tex present
        let flags = translate_ffx_flags_to_dlss((1 << 0) | (1 << 2) | (1 << 3), true);
        assert_eq!(flags, (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3));
        // HDR + display-res MV ON + no exposure texture -> AutoExposure set, MVLowRes clear
        let flags2 = translate_ffx_flags_to_dlss((1 << 0) | (1 << 1), false);
        assert_eq!(flags2, (1 << 0) | (1 << 6));
    }

    #[test]
    fn ngx_d3d12_parameter_vtable_and_dlss_lifecycle() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::*;
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory4};
        use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

        let Some(dlss_dir) = resolve_dlss_dir() else {
            return;
        };
        if !dlss_dir.join(DLSS_DLL).is_file() {
            return;
        }
        let Ok(ngx_path) = find_ngx_core_dll() else {
            return;
        };

        // Pick NVIDIA hardware adapter cleanly.
        let factory: IDXGIFactory4 = unsafe { CreateDXGIFactory1() }.unwrap();
        let mut device: Option<ID3D12Device> = None;
        for i in 0..8 {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else { break };
            let desc = unsafe { adapter.GetDesc1() }.unwrap();
            if desc.VendorId == 0x10DE {
                unsafe { D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device) }.unwrap();
                break;
            }
        }
        let Some(device) = device else { return };

        use windows_sys::Win32::System::LibraryLoader::{
            GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
            LoadLibraryExW,
        };
        let ngx_wide = to_wide_nul(&ngx_path);
        let module = unsafe {
            LoadLibraryExW(
                ngx_wide.as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        assert!(!module.is_null(), "failed to load _nvngx.dll");
        let _lib = Library(module);

        let sym = |name: &CStr| unsafe { GetProcAddress(module, name.as_ptr().cast()) }.unwrap() as *const c_void;
        let init_ext: FnInitExt = unsafe { std::mem::transmute(sym(c"NVSDK_NGX_D3D12_Init_Ext")) };
        let shutdown: unsafe extern "C" fn() -> u32 = unsafe { std::mem::transmute(sym(c"NVSDK_NGX_D3D12_Shutdown")) };
        let alloc_params: FnAllocateParameters =
            unsafe { std::mem::transmute(sym(c"NVSDK_NGX_D3D12_AllocateParameters")) };
        let destroy_params: FnDestroyParameters =
            unsafe { std::mem::transmute(sym(c"NVSDK_NGX_D3D12_DestroyParameters")) };
        let create_feat: FnCreateFeature =
            unsafe { std::mem::transmute(sym(c"NVSDK_NGX_D3D12_CreateFeature")) };
        let release_feat: FnReleaseFeature =
            unsafe { std::mem::transmute(sym(c"NVSDK_NGX_D3D12_ReleaseFeature")) };
        let eval_feat: FnEvaluateFeature =
            unsafe { std::mem::transmute(sym(c"NVSDK_NGX_D3D12_EvaluateFeature")) };

        let temp = tempfile::tempdir().unwrap();
        let dir_wide = to_wide_nul(&std::path::absolute(&dlss_dir).unwrap());
        let ptrs = [dir_wide.as_ptr()];
        let data_wide = to_wide_nul(temp.path());
        let common = NgxFeatureCommonInfo {
            path_list: NgxPathListInfo { path: ptrs.as_ptr(), length: 1 },
            internal_data: null(),
            logging: NgxLoggingInfo { callback: None, min_level: 0, disable_other_sinks: false },
        };
        let res = unsafe { init_ext(NGX_APP_ID, data_wide.as_ptr(), device.as_raw(), NGX_SDK_VERSION_15, &common) };
        assert_eq!(res, NGX_SUCCESS, "NGX Init_Ext failed with {res:#x}");

        let mut params: *mut NgxParameter = null_mut();
        assert_eq!(unsafe { alloc_params(&mut params) }, NGX_SUCCESS);
        assert!(!params.is_null());

        // Verify every MSVC vtable slot round-trips cleanly!
        unsafe {
            let p = &mut *params;
            p.set_ull(c"t.ull", 0x1122_3344_5566_7788);
            assert_eq!(p.get_ull(c"t.ull"), Some(0x1122_3344_5566_7788));
            p.set_f(c"t.f32", 1.25);
            assert_eq!(p.get_f(c"t.f32"), Some(1.25));
            p.set_d(c"t.f64", 3.5);
            assert_eq!(p.get_d(c"t.f64"), Some(3.5));
            p.set_ui(c"t.u32", 1920);
            assert_eq!(p.get_ui(c"t.u32"), Some(1920));
            p.set_i(c"t.i32", -42);
            assert_eq!(p.get_i(c"t.i32"), Some(-42));
            let sentinel = 0xDEAD_BEEFusize as *mut c_void;
            p.set_void(c"t.ptr", sentinel);
            assert_eq!(p.get_void(c"t.ptr"), Some(sentinel));
            p.reset();
            assert_eq!(p.get_ui(c"t.u32"), None);
        }

        // Create real D3D12 textures + command queue/list and run CreateFeature + EvaluateFeature.
        let queue: ID3D12CommandQueue = unsafe {
            device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })
        }
        .unwrap();
        let alloc: ID3D12CommandAllocator =
            unsafe { device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT) }.unwrap();
        let cmd: ID3D12GraphicsCommandList =
            unsafe { device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None) }.unwrap();

        let make_tex = |w: u32, h: u32, fmt: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES| {
            let mut r: Option<ID3D12Resource> = None;
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(w),
                Height: h,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: fmt,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: flags,
                ..Default::default()
            };
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut r) }.unwrap();
            r.unwrap()
        };

        let color = make_tex(1280, 720, DXGI_FORMAT_R16G16B16A16_FLOAT, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        let depth = make_tex(1280, 720, DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        let mv = make_tex(1280, 720, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        let output = make_tex(1920, 1080, DXGI_FORMAT_R16G16B16A16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);

        unsafe {
            let p = &mut *params;
            p.set_d3d12(c"Color", color.as_raw());
            assert_eq!(p.get_d3d12(c"Color"), Some(color.as_raw()));
            p.reset();

            p.set_ui(c"CreationNodeMask", 1);
            p.set_ui(c"VisibilityNodeMask", 1);
            p.set_ui(c"Width", 1280);
            p.set_ui(c"Height", 720);
            p.set_ui(c"OutWidth", 1920);
            p.set_ui(c"OutHeight", 1080);
            p.set_i(c"PerfQualityValue", 2);
            p.set_i(c"DLSS.Feature.Create.Flags", (1 << 0) | (1 << 1) | (1 << 3) | (1 << 6));
            set_render_preset_hints(p, 11);
        }

        let mut handle: *mut c_void = null_mut();
        let create_res = unsafe { create_feat(cmd.as_raw(), NGX_FEATURE_SUPERSAMPLING, params, &mut handle) };
        assert_eq!(create_res, NGX_SUCCESS, "CreateFeature failed: {create_res:#x}");
        assert!(!handle.is_null());

        unsafe {
            let p = &mut *params;
            p.set_d3d12(c"Color", color.as_raw());
            p.set_d3d12(c"Depth", depth.as_raw());
            p.set_d3d12(c"MotionVectors", mv.as_raw());
            p.set_d3d12(c"Output", output.as_raw());
            p.set_f(c"DLSS.Pre.Exposure", 1.0);
            p.set_f(c"Jitter.Offset.X", 0.0);
            p.set_f(c"Jitter.Offset.Y", 0.0);
            p.set_f(c"MV.Scale.X", 1.0);
            p.set_f(c"MV.Scale.Y", 1.0);
            p.set_i(c"Reset", 1);
            p.set_ui(c"DLSS.Render.Subrect.Dimensions.Width", 1280);
            p.set_ui(c"DLSS.Render.Subrect.Dimensions.Height", 720);
        }
        let eval_res = unsafe { eval_feat(cmd.as_raw(), handle, params, null()) };
        assert_eq!(eval_res, NGX_SUCCESS, "EvaluateFeature failed: {eval_res:#x}");

        unsafe {
            cmd.Close().unwrap();
            let list: ID3D12CommandList = cmd.cast().unwrap();
            queue.ExecuteCommandLists(&[Some(list)]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let event = CreateEventW(null(), 0, 0, null());
            queue.Signal(&fence, 1).unwrap();
            if fence.GetCompletedValue() < 1 {
                fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE(event)).unwrap();
                WaitForSingleObject(event, 10_000);
            }
            windows_sys::Win32::Foundation::CloseHandle(event);

            assert_eq!(release_feat(handle), NGX_SUCCESS);
            assert_eq!(destroy_params(params), NGX_SUCCESS);
            let _ = shutdown();
        }
    }
}
