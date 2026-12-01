//! Texture and buffer copies the host's D3D12 runtime refuses, left out
//! instead of recorded (`VICTORY_COPY_CHECK=0`: recorded as before).
//!
//! The runtime checks a copy's arguments as it is recorded, debug layer or
//! not, and one it refuses fails its whole list at `Close` (`0x80070057`),
//! which ends the run (`host::fail`). Six of about fifteen runs between
//! 2026-11-30 and 2026-12-01 ended so on an RTX 5070. The last of them
//! (`run-20261201-001614`, a player's game) failed in a list that bound no
//! pipeline at all, so only copies, barriers and clears, a second after the
//! pause menu opened and a second after a `HERO LEAD` line: two title
//! textures over one memory (a 2048x2048 BC1 one and a 1024x1024 BC7 one)
//! that have one host texture between them, so a copy the title sized for
//! one of them lands in the other, of another size and format.
//!
//! What that runtime (driver 621.40, Windows build 26200) refuses at
//! `Close`, measured with a probe of some 80 cases on 2026-12-01: a
//! subresource index past the resource's subresources; a source box past
//! its subresource; a destination corner plus the copy's extent past the
//! destination; block-compressed boxes and corners off the 4-texel blocks
//! (a 2x2 level is copied as its 4x4 block); formats of two typeless
//! families, unless one is block-compressed and the other's texel is as big
//! as its block (BC1 with R32G32_UINT); a footprint past its buffer's end or
//! with a row pitch under its row; a buffer copy past either buffer's end.
//! It lets through empty and inverted boxes (nothing is copied), footprint
//! pitches and offsets off their documented alignments, `CopyResource`
//! between any two resources, and copies within one buffer.
//!
//! The checks are those, and only where they are sure: a format whose
//! texels are not known here lets its copy through, as before. Each copy
//! left out is counted and the first ones logged with what was wrong, so
//! the next failed list (if any) is known not to be one of these.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::Win32::Graphics::Direct3D12::*;

/// Whether copies are checked (`VICTORY_COPY_CHECK=0`: recorded unchecked).
fn on() -> bool {
    crate::toggled!("VICTORY_COPY_CHECK")
}

/// Copies left out since the start: texture copies, buffer copies.
pub(crate) static LEFT_OUT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

fn left_out(kind: usize, why: impl FnOnce() -> String) {
    let n = LEFT_OUT[kind].fetch_add(1, Relaxed) + 1;
    if n <= 32 || n.is_power_of_two() {
        let what = if kind == 0 { "texture" } else { "buffer" };
        tracing::warn!(
            left_out = n,
            "a {what} copy the host's runtime refuses (it would fail its whole list at Close) is left out: {}",
            why()
        );
    }
}

/// A format's texel block: (bytes, width and height in texels), where the
/// copy rules here know it. Packed 2x1 formats (`R8G8_B8G8`, `G8R8_G8B8`) and
/// planar video ones are not known.
fn block(format: u32) -> Option<(u64, u32)> {
    if matches!(format, 68 | 69) {
        return None;
    }
    crate::resource::element(format).map(|(bytes, side)| (bytes, side as u32))
}

/// Planes of a resource in `format`: depth with stencil has two.
fn planes(format: u32) -> u32 {
    if matches!(format, 19..=22 | 44..=47) { 2 } else { 1 }
}

/// The size of subresource `index` of a texture (width, height, depth), or
/// why it has none of that index.
fn subresource(desc: &D3D12_RESOURCE_DESC, index: u32) -> Result<(u32, u32, u32), String> {
    let mips = u32::from(desc.MipLevels.max(1));
    let three_d = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
    let layers = if three_d { 1 } else { u32::from(desc.DepthOrArraySize.max(1)) };
    let count = mips * layers * planes(desc.Format.0 as u32);
    if index >= count {
        return Err(format!(
            "subresource {index} of a texture of {count} ({}x{} f{} {mips} levels {layers} layers)",
            desc.Width, desc.Height, desc.Format.0
        ));
    }
    let level = index % mips;
    let side = |n: u64| (n >> level).max(1) as u32;
    let height = if desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE1D { 1 } else { side(u64::from(desc.Height)) };
    let depth = if three_d { side(u64::from(desc.DepthOrArraySize)) } else { 1 };
    Ok((side(desc.Width), height, depth))
}

/// One side of a texture copy: its format and size (a subresource's, or a
/// footprint's).
struct Side {
    format: u32,
    size: (u32, u32, u32),
}

/// # Safety
/// A location naming a live resource.
unsafe fn side(location: &D3D12_TEXTURE_COPY_LOCATION, name: &str) -> Result<Option<Side>, String> {
    let Some(resource) = location.pResource.as_ref() else {
        return Err(format!("no {name} resource"));
    };
    // SAFETY: a live resource (the caller's); a plain query.
    let desc = unsafe { resource.GetDesc() };
    let buffer = desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER;
    if location.Type == D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX {
        if buffer {
            return Err(format!("the {name} is a buffer named by subresource"));
        }
        // SAFETY: the variant its type names.
        let index = unsafe { location.Anonymous.SubresourceIndex };
        let size = subresource(&desc, index).map_err(|e| format!("{name}: {e}"))?;
        Ok(Some(Side { format: desc.Format.0 as u32, size }))
    } else if location.Type == D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT {
        if !buffer {
            return Err(format!("the {name} footprint lies in a texture"));
        }
        // SAFETY: the variant its type names.
        let placed = unsafe { location.Anonymous.PlacedFootprint };
        let f = placed.Footprint;
        let format = f.Format.0 as u32;
        let Some((bytes, side)) = block(format) else {
            return Ok(None);
        };
        let row = u64::from(f.Width.div_ceil(side)) * bytes;
        let rows = u64::from(f.Height.div_ceil(side));
        let pitch = u64::from(f.RowPitch);
        if pitch < row {
            return Err(format!("{name} footprint pitch {pitch} under its row of {row} bytes ({}x{} f{format})", f.Width, f.Height));
        }
        let depth = u64::from(f.Depth.max(1));
        let end = placed.Offset + pitch * rows * (depth - 1) + pitch * rows.saturating_sub(1) + row;
        if f.Width > 0 && f.Height > 0 && end > desc.Width {
            return Err(format!(
                "{name} footprint {}x{}x{} f{format} pitch {pitch} at {} ends at {end}, past its buffer of {}",
                f.Width, f.Height, f.Depth, placed.Offset, desc.Width
            ));
        }
        Ok(Some(Side { format, size: (f.Width, f.Height, f.Depth.max(1)) }))
    } else {
        Err(format!("{name} location of type {}", location.Type.0))
    }
}

/// Why the runtime would refuse `CopyTextureRegion(dst, x, y, z, src, box)`,
/// if it surely would.
///
/// # Safety
/// Both locations name live resources; the box, if any, is readable.
unsafe fn texture_fault(
    dst: &D3D12_TEXTURE_COPY_LOCATION,
    x: u32,
    y: u32,
    z: u32,
    src: &D3D12_TEXTURE_COPY_LOCATION,
    source_box: Option<&D3D12_BOX>,
) -> Option<String> {
    // SAFETY: the caller's.
    let (to, from) = match unsafe { (side(dst, "destination"), side(src, "source")) } {
        (Err(e), _) | (_, Err(e)) => return Some(e),
        (Ok(Some(to)), Ok(Some(from))) => (to, from),
        _ => return None,
    };
    // A plane of depth with stencil copies in a format of its own (the
    // stencil's as R8): past its index, nothing more is looked at.
    if planes(to.format) > 1 || planes(from.format) > 1 {
        return None;
    }
    let (Some((to_bytes, to_side)), Some((from_bytes, from_side))) = (block(to.format), block(from.format)) else {
        return None;
    };
    let family = crate::resource::family;
    let reinterpreted = (to_side == 1) != (from_side == 1) && to_bytes == from_bytes;
    if family(to.format) != family(from.format) && !reinterpreted {
        return Some(format!("formats f{} (destination) and f{} (source) do not copy into each other", to.format, from.format));
    }
    let padded = |n: u32, s: u32| n.div_ceil(s) * s;
    let (w, h, d) = from.size;
    let (left, top, front, right, bottom, back) = match source_box {
        Some(b) => (b.left, b.top, b.front, b.right, b.bottom, b.back),
        None => (0, 0, 0, padded(w, from_side), padded(h, from_side), d),
    };
    if right <= left || bottom <= top || back <= front {
        // Nothing is copied, and the runtime lets it be.
        return None;
    }
    let what = || {
        format!(
            "box {left},{top},{front}..{right},{bottom},{back} of a {w}x{h}x{d} f{} source into {}x{}x{} f{} at {x},{y},{z}",
            from.format, to.size.0, to.size.1, to.size.2, to.format
        )
    };
    if right > padded(w, from_side) || bottom > padded(h, from_side) || back > d {
        return Some(format!("the source box is past its subresource: {}", what()));
    }
    if from_side > 1 && [left, top, right, bottom].iter().any(|v| !v.is_multiple_of(from_side)) {
        return Some(format!("a block-compressed source box off its blocks: {}", what()));
    }
    if to_side > 1 && (!x.is_multiple_of(to_side) || !y.is_multiple_of(to_side)) {
        return Some(format!("a block-compressed destination corner off its blocks: {}", what()));
    }
    // The extent in the destination's texels: as many blocks of its own.
    let extent = |n: u32| n.div_ceil(from_side) * to_side;
    let (tw, th, td) = to.size;
    let end = |at: u32, n: u32| u64::from(at) + u64::from(n);
    if end(x, extent(right - left)) > u64::from(padded(tw, to_side))
        || end(y, extent(bottom - top)) > u64::from(padded(th, to_side))
        || end(z, back - front) > u64::from(td)
    {
        return Some(format!("the copy runs past its destination: {}", what()));
    }
    None
}

/// Copies the runtime would refuse are left out ([`texture_fault`],
/// [`buffer_fault`]); the rest are recorded as by the list's own methods.
pub(crate) trait CheckedCopies {
    /// `CopyTextureRegion`, unless the runtime would refuse it; whether it was
    /// recorded.
    ///
    /// # Safety
    /// As `ID3D12GraphicsCommandList::CopyTextureRegion`.
    unsafe fn checked_texture_region(
        &self,
        dst: *const D3D12_TEXTURE_COPY_LOCATION,
        x: u32,
        y: u32,
        z: u32,
        src: *const D3D12_TEXTURE_COPY_LOCATION,
        source_box: Option<*const D3D12_BOX>,
    ) -> bool;

    /// `CopyBufferRegion`, unless the runtime would refuse it; whether it was
    /// recorded.
    ///
    /// # Safety
    /// As `ID3D12GraphicsCommandList::CopyBufferRegion`.
    unsafe fn checked_buffer_region(&self, dst: &ID3D12Resource, dst_offset: u64, src: &ID3D12Resource, src_offset: u64, len: u64) -> bool;
}

/// Why the runtime would refuse `CopyBufferRegion(dst, dst_offset, src,
/// src_offset, len)`, if it would.
fn buffer_fault(dst: &ID3D12Resource, dst_offset: u64, src: &ID3D12Resource, src_offset: u64, len: u64) -> Option<String> {
    // SAFETY: live resources; plain queries.
    let (to, from) = unsafe { (dst.GetDesc(), src.GetDesc()) };
    for (desc, offset, name) in [(&to, dst_offset, "destination"), (&from, src_offset, "source")] {
        if desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER {
            return Some(format!("the {name} of a buffer copy is a texture"));
        }
        if offset.checked_add(len).is_none_or(|end| end > desc.Width) {
            return Some(format!("{len} bytes at {offset} of a {name} buffer of {}", desc.Width));
        }
    }
    None
}

impl CheckedCopies for ID3D12GraphicsCommandList {
    unsafe fn checked_texture_region(
        &self,
        dst: *const D3D12_TEXTURE_COPY_LOCATION,
        x: u32,
        y: u32,
        z: u32,
        src: *const D3D12_TEXTURE_COPY_LOCATION,
        source_box: Option<*const D3D12_BOX>,
    ) -> bool {
        if on() {
            // SAFETY: the caller's: readable locations naming live resources,
            // a readable box or none.
            let fault = unsafe {
                match (dst.as_ref(), src.as_ref()) {
                    (Some(to), Some(from)) => texture_fault(to, x, y, z, from, source_box.and_then(|b| b.as_ref())),
                    _ => Some("no location".to_owned()),
                }
            };
            if let Some(why) = fault {
                left_out(0, || why);
                return false;
            }
        }
        // SAFETY: the caller's.
        unsafe { self.CopyTextureRegion(dst, x, y, z, src, source_box) };
        true
    }

    unsafe fn checked_buffer_region(&self, dst: &ID3D12Resource, dst_offset: u64, src: &ID3D12Resource, src_offset: u64, len: u64) -> bool {
        if on()
            && let Some(why) = buffer_fault(dst, dst_offset, src, src_offset, len)
        {
            left_out(1, || why);
            return false;
        }
        // SAFETY: the caller's.
        unsafe { self.CopyBufferRegion(dst, dst_offset, src, src_offset, len) };
        true
    }
}

/// Whether legacy barriers are checked ([`barrier_fault`];
/// `VICTORY_BARRIER_CHECK=0`: recorded unchecked).
pub(crate) fn barriers_on() -> bool {
    crate::toggled!("VICTORY_BARRIER_CHECK")
}

/// Barriers left out since the start.
pub(crate) static BARRIERS_LEFT_OUT: AtomicU64 = AtomicU64::new(0);

/// Why the runtime would refuse a legacy barrier at `Close`, if it surely
/// would (the probe of 2026-12-01): a transition of no resource, between one
/// state and the same, into or out of a state that writes together with
/// another, into a state the resource was not made for (a render target, a
/// depth, unordered access), of a subresource it does not have, or out of
/// the one state of an upload heap; both halves of a split barrier at once;
/// unordered access of a resource made without it. An unknown type too.
///
/// # Safety
/// A barrier naming live resources or none.
pub(crate) unsafe fn barrier_fault(b: &D3D12_RESOURCE_BARRIER) -> Option<String> {
    // Render target, unordered access, depth write, stream out, copy and
    // resolve destinations: each a state alone.
    const WRITES: u32 = 0x4 | 0x8 | 0x10 | 0x100 | 0x400 | 0x1000;
    const ALL: u32 = 0xffff_ffff;
    if b.Flags.0 & 3 == 3 {
        return Some("a barrier that both begins and ends".to_owned());
    }
    match b.Type {
        D3D12_RESOURCE_BARRIER_TYPE_TRANSITION => {
            // SAFETY: the member its type names.
            let t = unsafe { &b.Anonymous.Transition };
            let Some(resource) = t.pResource.as_ref() else {
                return Some("a transition of no resource".to_owned());
            };
            let (before, after) = (t.StateBefore.0 as u32, t.StateAfter.0 as u32);
            if before == after {
                return Some(format!("a transition from state {before:#x} to the same"));
            }
            if let Some(state) = [before, after].into_iter().find(|s| s & WRITES != 0 && s.count_ones() > 1) {
                return Some(format!("a transition from {before:#x} to {after:#x}: state {state:#x} writes together with another"));
            }
            // SAFETY: a live resource (the caller's); plain queries.
            let desc = unsafe { resource.GetDesc() };
            let flags = desc.Flags.0 as u32;
            let either = before | after;
            for (state, flag, what) in [(0x4, 0x1, "render target"), (0x8, 0x4, "unordered access"), (0x10 | 0x20, 0x2, "depth")] {
                if either & state != 0 && flags & flag == 0 {
                    return Some(format!(
                        "a transition from {before:#x} to {after:#x} of a resource not made for {what} ({}x{} f{} flags {flags:#x})",
                        desc.Width, desc.Height, desc.Format.0
                    ));
                }
            }
            if t.Subresource != ALL {
                if desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
                    if t.Subresource != 0 {
                        return Some(format!("a transition of subresource {} of a buffer", t.Subresource));
                    }
                } else if block(desc.Format.0 as u32).is_some()
                    && let Err(e) = subresource(&desc, t.Subresource)
                {
                    return Some(format!("a transition of {e}"));
                }
            }
            let mut heap = D3D12_HEAP_PROPERTIES::default();
            // SAFETY: as above; reserved resources have no heap and answer an error.
            if unsafe { resource.GetHeapProperties(Some(&mut heap), None) }.is_ok() && heap.Type == D3D12_HEAP_TYPE_UPLOAD {
                return Some(format!("a transition from {before:#x} to {after:#x} of an upload buffer"));
            }
            None
        }
        D3D12_RESOURCE_BARRIER_TYPE_UAV => {
            // SAFETY: the member its type names.
            let resource = unsafe { &b.Anonymous.UAV }.pResource.as_ref()?;
            // SAFETY: as above.
            let desc = unsafe { resource.GetDesc() };
            (desc.Flags.0 as u32 & 0x4 == 0).then(|| {
                format!("unordered access waited for on a resource made without it ({}x{} f{})", desc.Width, desc.Height, desc.Format.0)
            })
        }
        D3D12_RESOURCE_BARRIER_TYPE_ALIASING => None,
        other => Some(format!("a barrier of type {}", other.0)),
    }
}

/// `barriers` less those the runtime would refuse ([`barrier_fault`]), each
/// logged; `None` when all of them stand.
///
/// # Safety
/// As [`barrier_fault`].
pub(crate) unsafe fn barriers_kept(barriers: &[D3D12_RESOURCE_BARRIER]) -> Option<Vec<D3D12_RESOURCE_BARRIER>> {
    if !barriers_on() {
        return None;
    }
    // SAFETY: the caller's.
    let faults: Vec<_> = barriers.iter().map(|b| unsafe { barrier_fault(b) }).collect();
    if faults.iter().all(Option::is_none) {
        return None;
    }
    let mut kept = Vec::with_capacity(barriers.len());
    for (b, fault) in barriers.iter().zip(faults) {
        match fault {
            // SAFETY: a bitwise copy whose resource pointers are borrowed, as
            // the caller's slice's are: never released through it.
            None => kept.push(unsafe { std::ptr::read(b) }),
            Some(why) => {
                let n = BARRIERS_LEFT_OUT.fetch_add(1, Relaxed) + 1;
                if n <= 32 || n.is_power_of_two() {
                    tracing::warn!(left_out = n, "a barrier the host's runtime refuses (it would fail its whole list at Close) is left out: {why}");
                }
            }
        }
    }
    Some(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;
    use windows::Win32::Graphics::Dxgi::Common::*;

    fn texture(desc: D3D12_RESOURCE_DESC) -> D3D12_RESOURCE_DESC {
        D3D12_RESOURCE_DESC {
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            DepthOrArraySize: 1,
            ..desc
        }
    }

    #[test]
    fn subresources_past_the_last_are_refused() {
        let desc = texture(D3D12_RESOURCE_DESC { Width: 256, Height: 128, MipLevels: 9, Format: DXGI_FORMAT_R8G8B8A8_UNORM, ..Default::default() });
        assert_eq!(subresource(&desc, 0), Ok((256, 128, 1)));
        assert_eq!(subresource(&desc, 8), Ok((1, 1, 1)));
        assert!(subresource(&desc, 9).is_err());
        let depth = texture(D3D12_RESOURCE_DESC { Width: 64, Height: 64, MipLevels: 1, Format: DXGI_FORMAT_R24G8_TYPELESS, ..Default::default() });
        assert!(subresource(&depth, 1).is_ok(), "the stencil plane");
        assert!(subresource(&depth, 2).is_err());
    }

    /// The probe's cases without a device: locations with no resource are
    /// refused before anything is read.
    #[test]
    fn a_location_without_a_resource_is_refused() {
        let empty = D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(None),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        // SAFETY: no resource is read.
        assert!(unsafe { texture_fault(&empty, 0, 0, 0, &empty, None) }.is_some());
    }

    /// Each case recorded into a list of its own on the software adapter:
    /// the check refuses exactly the copies whose list the runtime fails at
    /// `Close` (none it would take is left out).
    #[test]
    fn the_check_agrees_with_the_runtime() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Dxgi::*;
        // SAFETY: plain device setup and recording on the software adapter.
        unsafe {
            let Ok(factory) = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0)) else { return };
            let Ok(adapter) = factory.EnumWarpAdapter::<IDXGIAdapter>() else { return };
            let mut device: Option<ID3D12Device> = None;
            if D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).is_err() {
                return;
            }
            let device = device.unwrap();
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let made = |desc: D3D12_RESOURCE_DESC, heap: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES| {
                let mut r: Option<ID3D12Resource> = None;
                let props = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
                device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut r).unwrap();
                r.unwrap()
            };
            let tex = |w: u64, h: u32, mips: u16, f: DXGI_FORMAT| {
                made(
                    texture(D3D12_RESOURCE_DESC { Width: w, Height: h, MipLevels: mips, Format: f, ..Default::default() }),
                    D3D12_HEAP_TYPE_DEFAULT,
                    D3D12_RESOURCE_STATE_COMMON,
                )
            };
            let buf = |size: u64, heap: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES| {
                made(
                    D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                        Width: size,
                        Height: 1,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                        ..Default::default()
                    },
                    heap,
                    state,
                )
            };
            let sub = |r: &ID3D12Resource, i: u32| D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(r.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: i },
            };
            let upload = buf(65536, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
            let rows = |offset: u64, f: DXGI_FORMAT, w: u32, h: u32, pitch: u32| D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(upload.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: offset,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: f, Width: w, Height: h, Depth: 1, RowPitch: pitch },
                    },
                },
            };
            let rgba = |w| tex(w, w as u32, 1, DXGI_FORMAT_R8G8B8A8_UNORM);
            let (big, small, nine) = (rgba(256), rgba(64), tex(256, 256, 9, DXGI_FORMAT_R8G8B8A8_UNORM));
            let half = tex(256, 256, 1, DXGI_FORMAT_R16G16B16A16_FLOAT);
            let (bc1, bc1b, bc12) = (tex(8, 8, 3, DXGI_FORMAT_BC1_UNORM), tex(8, 8, 3, DXGI_FORMAT_BC1_UNORM), tex(12, 12, 1, DXGI_FORMAT_BC1_UNORM));
            let (bc7, bc3, bc4) = (tex(64, 64, 1, DXGI_FORMAT_BC7_UNORM), tex(64, 64, 1, DXGI_FORMAT_BC3_UNORM), tex(64, 64, 1, DXGI_FORMAT_BC4_UNORM));
            let (rg32, rgba32) = (tex(16, 16, 1, DXGI_FORMAT_R32G32_UINT), tex(16, 16, 1, DXGI_FORMAT_R32G32B32A32_UINT));
            let bc1_64 = tex(64, 64, 1, DXGI_FORMAT_BC1_UNORM);
            let (srgb, bgra) = (tex(64, 64, 1, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB), tex(64, 64, 1, DXGI_FORMAT_B8G8R8A8_UNORM));
            let bx = |l, t, r, b| D3D12_BOX { left: l, top: t, front: 0, right: r, bottom: b, back: 1 };
            let depth_stencil = made(
                texture(D3D12_RESOURCE_DESC {
                    Width: 64,
                    Height: 64,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_D24_UNORM_S8_UINT,
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
                    ..Default::default()
                }),
                D3D12_HEAP_TYPE_DEFAULT,
                D3D12_RESOURCE_STATE_COMMON,
            );
            let r8 = tex(64, 64, 1, DXGI_FORMAT_R8_UINT);
            let down = buf(65536, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON);
            let rows_down = |f: DXGI_FORMAT| D3D12_TEXTURE_COPY_LOCATION {
                pResource: ManuallyDrop::new(Some(down.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: f, Width: 64, Height: 64, Depth: 1, RowPitch: 256 },
                    },
                },
            };
            type Case<'a> = (&'a str, D3D12_TEXTURE_COPY_LOCATION, [u32; 3], D3D12_TEXTURE_COPY_LOCATION, Option<D3D12_BOX>);
            let cases: Vec<Case> = vec![
                ("whole, same size", sub(&small, 0), [0; 3], sub(&small, 0), None),
                ("small into big", sub(&big, 0), [0; 3], sub(&small, 0), None),
                ("big into small", sub(&small, 0), [0; 3], sub(&big, 0), None),
                ("destination subresource past the last", sub(&big, 3), [0; 3], sub(&small, 0), None),
                ("level 8 of 9", sub(&nine, 8), [0; 3], sub(&small, 0), Some(bx(0, 0, 1, 1))),
                ("box past the source", sub(&big, 0), [0; 3], sub(&small, 0), Some(bx(0, 0, 128, 128))),
                ("corner past the destination", sub(&small, 0), [32, 32, 0], sub(&big, 0), Some(bx(0, 0, 64, 64))),
                ("empty box", sub(&big, 0), [0; 3], sub(&small, 0), Some(bx(8, 0, 8, 8))),
                ("inverted box", sub(&big, 0), [0; 3], sub(&small, 0), Some(bx(16, 0, 8, 8))),
                ("RGBA8 from RGBA16F", sub(&big, 0), [0; 3], sub(&half, 0), None),
                ("RGBA8 from its sRGB twin", sub(&small, 0), [0; 3], sub(&srgb, 0), None),
                ("RGBA8 from BGRA8", sub(&small, 0), [0; 3], sub(&bgra, 0), None),
                ("BC1 2x2 level as its block", sub(&bc1, 2), [0; 3], sub(&bc1b, 2), None),
                ("BC1 2x2 level, box of 4", sub(&bc1, 2), [0; 3], sub(&bc1b, 2), Some(bx(0, 0, 4, 4))),
                ("BC1 2x2 level, box of 2", sub(&bc1, 2), [0; 3], sub(&bc1b, 2), Some(bx(0, 0, 2, 2))),
                ("BC1 box past its block", sub(&bc1, 2), [0; 3], sub(&bc1b, 2), Some(bx(0, 0, 8, 8))),
                ("BC1 at a block corner", sub(&bc1, 0), [4, 4, 0], sub(&bc12, 0), Some(bx(0, 0, 4, 4))),
                ("BC1 off its blocks", sub(&bc1, 0), [6, 6, 0], sub(&bc12, 0), Some(bx(0, 0, 4, 4))),
                ("R32G32_UINT from BC1", sub(&rg32, 0), [0; 3], sub(&bc1_64, 0), None),
                ("BC1 from R32G32_UINT", sub(&bc1_64, 0), [0; 3], sub(&rg32, 0), None),
                ("R32G32B32A32_UINT from BC7", sub(&rgba32, 0), [0; 3], sub(&bc7, 0), None),
                ("BC3 from BC7", sub(&bc3, 0), [0; 3], sub(&bc7, 0), None),
                ("BC1 from BC4", sub(&bc1_64, 0), [0; 3], sub(&bc4, 0), None),
                ("footprint, exact pitch", sub(&small, 0), [0; 3], rows(0, DXGI_FORMAT_R8G8B8A8_UNORM, 32, 32, 128), None),
                ("footprint at the buffer's end", sub(&small, 0), [0; 3], rows(65536 - 256 * 31 - 128, DXGI_FORMAT_R8G8B8A8_UNORM, 32, 32, 256), None),
                ("footprint a byte past it", sub(&small, 0), [0; 3], rows(65536 - 256 * 31 - 127, DXGI_FORMAT_R8G8B8A8_UNORM, 32, 32, 256), None),
                ("footprint pitch under its row", sub(&small, 0), [0; 3], rows(0, DXGI_FORMAT_R8G8B8A8_UNORM, 64, 64, 100), None),
                ("footprint of another family", sub(&small, 0), [0; 3], rows(0, DXGI_FORMAT_R32_UINT, 32, 32, 256), None),
                ("footprint of the sRGB twin", sub(&small, 0), [0; 3], rows(0, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, 32, 32, 256), None),
                ("stencil plane into R8", sub(&r8, 0), [0; 3], sub(&depth_stencil, 1), None),
                ("stencil plane into an R8 footprint", rows_down(DXGI_FORMAT_R8_TYPELESS), [0; 3], sub(&depth_stencil, 1), None),
                ("depth plane into an R32 footprint", rows_down(DXGI_FORMAT_R32_TYPELESS), [0; 3], sub(&depth_stencil, 0), None),
                ("a third plane", sub(&r8, 0), [0; 3], sub(&depth_stencil, 2), None),
            ];
            let mut wrong = Vec::new();
            for (name, dst, [x, y, z], src, source_box) in &cases {
                let fault = texture_fault(dst, *x, *y, *z, src, source_box.as_ref());
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
                list.CopyTextureRegion(dst, *x, *y, *z, src, source_box.as_ref().map(std::ptr::from_ref));
                let refused = list.Close().is_err();
                if refused != fault.is_some() {
                    wrong.push(format!("{name}: runtime refused {refused}, check {fault:?}"));
                }
            }
            let (a, b) = (buf(65536, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON), buf(4096, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON));
            for (name, dst, at, src, from, len) in [
                ("buffer copy inside both", &a, 0, &b, 0, 4096u64),
                ("buffer copy past the destination", &b, 4000, &a, 0, 1024),
                ("buffer copy past the source", &a, 0, &b, 4000, 1024),
                ("buffer copy within one buffer", &a, 0, &a, 512, 1024),
            ] {
                let fault = buffer_fault(dst, at, src, from, len);
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
                list.CopyBufferRegion(dst, at, src, from, len);
                let refused = list.Close().is_err();
                if refused != fault.is_some() {
                    wrong.push(format!("{name}: runtime refused {refused}, check {fault:?}"));
                }
            }
            assert!(wrong.is_empty(), "{wrong:#?}");
        }
    }

    /// As [`the_check_agrees_with_the_runtime`], for legacy barriers.
    #[test]
    fn the_barrier_check_agrees_with_the_runtime() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Dxgi::*;
        // SAFETY: plain device setup and recording on the software adapter.
        unsafe {
            let Ok(factory) = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0)) else { return };
            let Ok(adapter) = factory.EnumWarpAdapter::<IDXGIAdapter>() else { return };
            let mut device: Option<ID3D12Device> = None;
            if D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).is_err() {
                return;
            }
            let device = device.unwrap();
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let made = |desc: D3D12_RESOURCE_DESC, heap: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES| {
                let mut r: Option<ID3D12Resource> = None;
                let props = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
                device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut r).unwrap();
                r.unwrap()
            };
            let buffer = |flags: D3D12_RESOURCE_FLAGS, heap: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES| {
                made(
                    D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                        Width: 65536,
                        Height: 1,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                        Flags: flags,
                        ..Default::default()
                    },
                    heap,
                    state,
                )
            };
            let plain = buffer(D3D12_RESOURCE_FLAG_NONE, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON);
            let unordered = buffer(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON);
            let upload = buffer(D3D12_RESOURCE_FLAG_NONE, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
            let back = buffer(D3D12_RESOURCE_FLAG_NONE, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
            let tex = |flags: D3D12_RESOURCE_FLAGS, f: DXGI_FORMAT| {
                made(
                    texture(D3D12_RESOURCE_DESC { Width: 64, Height: 64, MipLevels: 3, Format: f, Flags: flags, ..Default::default() }),
                    D3D12_HEAP_TYPE_DEFAULT,
                    D3D12_RESOURCE_STATE_COMMON,
                )
            };
            let image = tex(D3D12_RESOURCE_FLAG_NONE, DXGI_FORMAT_R8G8B8A8_UNORM);
            let target = tex(D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, DXGI_FORMAT_R8G8B8A8_UNORM);
            let depth = tex(D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, DXGI_FORMAT_D24_UNORM_S8_UINT);
            let transition = |r: Option<&ID3D12Resource>, sub: u32, before: i32, after: i32, flags: i32| D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Flags: D3D12_RESOURCE_BARRIER_FLAGS(flags),
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: ManuallyDrop::new(r.cloned()),
                        Subresource: sub,
                        StateBefore: D3D12_RESOURCE_STATES(before),
                        StateAfter: D3D12_RESOURCE_STATES(after),
                    }),
                },
            };
            let wait = |r: Option<&ID3D12Resource>| D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 { UAV: ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: ManuallyDrop::new(r.cloned()) }) },
            };
            const ALL: u32 = 0xffff_ffff;
            let cases = [
                ("common to copy destination", transition(Some(&plain), ALL, 0, 0x400, 0)),
                ("to the same state", transition(Some(&plain), ALL, 0x400, 0x400, 0)),
                ("of no resource", transition(None, ALL, 0, 0x400, 0)),
                ("copy destination with shader reads", transition(Some(&plain), ALL, 0, 0x400 | 0xc0, 0)),
                ("render target with unordered access", transition(Some(&unordered), ALL, 0, 0x4 | 0x8, 0)),
                ("reads together", transition(Some(&image), ALL, 0, 0xc0 | 0x800, 0)),
                ("unordered access, made without", transition(Some(&plain), ALL, 0, 0x8, 0)),
                ("unordered access, made with", transition(Some(&unordered), ALL, 0, 0x8, 0)),
                ("render target, made without", transition(Some(&image), ALL, 0, 0x4, 0)),
                ("render target, made with", transition(Some(&target), 1, 0, 0x4, 0)),
                ("depth, made without", transition(Some(&image), ALL, 0, 0x10, 0)),
                ("depth write", transition(Some(&depth), ALL, 0, 0x10, 0)),
                ("depth read with shader reads", transition(Some(&depth), ALL, 0, 0x20 | 0xc0, 0)),
                ("stencil plane", transition(Some(&depth), 4, 0, 0x10, 0)),
                ("subresource past the last", transition(Some(&image), 3, 0, 0x400, 0)),
                ("subresource 1 of a buffer", transition(Some(&plain), 1, 0, 0x400, 0)),
                ("an upload buffer", transition(Some(&upload), ALL, 0xac3, 0x400, 0)),
                ("a read-back buffer", transition(Some(&back), ALL, 0x400, 0, 0)),
                ("begins and ends", transition(Some(&plain), ALL, 0, 0x400, 3)),
                ("only begins", transition(Some(&plain), ALL, 0, 0x400, 1)),
                ("unordered access waited for, made with", wait(Some(&unordered))),
                ("unordered access waited for, made without", wait(Some(&plain))),
                ("all unordered access waited for", wait(None)),
            ];
            let mut wrong = Vec::new();
            for (name, barrier) in &cases {
                let fault = barrier_fault(barrier);
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
                list.ResourceBarrier(std::slice::from_ref(barrier));
                let refused = list.Close().is_err();
                if refused != fault.is_some() {
                    wrong.push(format!("{name}: runtime refused {refused}, check {fault:?}"));
                }
            }
            assert!(wrong.is_empty(), "{wrong:#?}");
        }
    }

    #[test]
    fn block_compressed_texels_and_unknown_formats() {
        assert_eq!(block(71), Some((8, 4)));
        assert_eq!(block(98), Some((16, 4)));
        assert_eq!(block(28), Some((4, 1)));
        assert_eq!(block(68), None);
        assert_eq!(block(103), None);
    }
}
