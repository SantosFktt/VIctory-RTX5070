//! Which of the PC's graphics adapters the host device is made on.
//!
//! `D3D12CreateDevice(None)` takes the system's first adapter. On a PC with
//! graphics in the processor as well (a Ryzen 7000/9000 such as the
//! 9800X3D has a small Radeon in it) that can be the processor's, and the
//! title then runs there, with the AMD-only ways switched on besides.
//!
//! Here the adapter is chosen:
//! - `VICTORY_ADAPTER=<n>`: the n-th adapter in high-performance order, or
//!   `VICTORY_ADAPTER=<text>`: the first whose name contains the text (any
//!   case), e.g. `VICTORY_ADAPTER=5070`;
//! - else the system's high-performance order (`IDXGIFactory6`), the first
//!   hardware adapter with the most dedicated memory (a card, not the
//!   processor's graphics, whatever order the system gives).

use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

/// An adapter and what it is.
pub(crate) struct Picked {
    pub adapter: IDXGIAdapter1,
    pub name: String,
    pub vendor: u32,
    pub dedicated: u64,
}

fn name_of(desc: &DXGI_ADAPTER_DESC1) -> String {
    let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
    String::from_utf16_lossy(&desc.Description[..end])
}

/// The hardware adapters, the high-performance one first.
fn hardware() -> Vec<Picked> {
    let mut all = Vec::new();
    // SAFETY: plain DXGI queries.
    unsafe {
        let Ok(factory) = CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)) else {
            return all;
        };
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(i, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)
            else {
                break;
            };
            let Ok(desc) = adapter.GetDesc1() else { continue };
            // The software adapter (and Microsoft's basic display driver).
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || desc.VendorId == 0x1414 {
                continue;
            }
            all.push(Picked { name: name_of(&desc), vendor: desc.VendorId, dedicated: desc.DedicatedVideoMemory as u64, adapter });
        }
    }
    all
}

/// The adapter to make the host device on ([module docs](self)); `None`:
/// the system's default.
pub(crate) fn pick() -> Option<Picked> {
    let mut all = hardware();
    for (i, a) in all.iter().enumerate() {
        tracing::info!(index = i, name = %a.name, vendor = format_args!("{:#x}", a.vendor), dedicated_mb = a.dedicated >> 20, "graphics adapter");
    }
    if let Ok(asked) = std::env::var("VICTORY_ADAPTER") {
        let asked = asked.trim();
        let at = match asked.parse::<usize>() {
            Ok(n) => (n < all.len()).then_some(n),
            Err(_) => {
                let low = asked.to_lowercase();
                all.iter().position(|a| a.name.to_lowercase().contains(&low))
            }
        };
        match at {
            Some(n) => return Some(all.swap_remove(n)),
            None => tracing::warn!(asked, "VICTORY_ADAPTER names no adapter here: the one with the most memory is used"),
        }
    }
    // The most dedicated memory; on a tie the earlier (higher performance).
    let best = all.iter().enumerate().max_by(|(i, a), (j, b)| a.dedicated.cmp(&b.dedicated).then(j.cmp(i)))?.0;
    Some(all.swap_remove(best))
}

/// `adapter` as the plain interface `D3D12CreateDevice` takes.
pub(crate) fn plain(p: &Picked) -> Option<IDXGIAdapter> {
    p.adapter.cast().ok()
}

#[cfg(test)]
mod tests {
    /// The card picked on this PC is a hardware adapter with memory of its own.
    #[test]
    fn the_picked_adapter_is_a_card() {
        let Some(p) = super::pick() else { return };
        eprintln!("picked: {} ({:#x}), {} MB", p.name, p.vendor, p.dedicated >> 20);
        assert!(p.dedicated > 0);
    }
}

#[cfg(test)]
mod heap_probe {
    /// The largest shader-visible view heap the picked card makes.
    #[test]
    fn largest_view_heap() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Direct3D12::*;
        let Some(p) = super::pick() else { return };
        let a = super::plain(&p).unwrap();
        let mut d: Option<ID3D12Device> = None;
        unsafe { D3D12CreateDevice(&a, D3D_FEATURE_LEVEL_12_0, &mut d).unwrap() };
        let d = d.unwrap();
        let fits = |n: u32| unsafe {
            d.CreateDescriptorHeap::<ID3D12DescriptorHeap>(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, NumDescriptors: n,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, NodeMask: 0 }).is_ok()
        };
        let (mut lo, mut hi) = (1u32, 1u32 << 24);
        while lo < hi { let m = lo + (hi - lo + 1) / 2; if fits(m) { lo = m } else { hi = m - 1 } }
        let mut o = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
        unsafe { d.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, (&raw mut o).cast(), size_of_val(&o) as u32).unwrap() };
        eprintln!("largest view heap: {lo}; binding tier {:?}", o.ResourceBindingTier);
    }
}
