//! Test-only FFI oracle. Codec operations call pinned SVT-JPEG-XS plus the explicit
//! final-Sd-precinct row-count patch in reference/patches; the pristine tree stays unchanged.
use std::sync::Mutex;
static ORACLE: Mutex<()> = Mutex::new(());
unsafe extern "C" {
    fn xs_encode(
        config: *const u32,
        planes: *const *const u8,
        lengths: *const u32,
        strides: *const u32,
        out: *mut u8,
        capacity: u32,
        used: *mut u32,
    ) -> i32;
    fn xs_probe(stream: *const u8, len: usize, proxy: u32, layout: *mut u32) -> i32;
    fn xs_decode(
        stream: *const u8,
        len: usize,
        threads: u32,
        all_cpu: u32,
        proxy: u32,
        msb: u32,
        planes: *const *mut u8,
        lengths: *const u32,
        strides: *const u32,
    ) -> i32;
}
/// Values are listed in shims/bridge.c in public C configuration order.
pub fn encode(
    config: &[u32; 25],
    planes: &[Vec<u8>; 4],
    strides: [u32; 4],
) -> Result<Vec<u8>, i32> {
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let capacity = (config[0] as usize)
        .checked_mul(config[1] as usize)
        .and_then(|n| n.checked_mul(64))
        .and_then(|n| n.checked_add(65536))
        .ok_or(0x80001000u32 as i32)?;
    let mut out = vec![0; capacity];
    let pointers = planes.each_ref().map(|p| p.as_ptr());
    let lengths = planes
        .each_ref()
        .map(|p| u32::try_from(p.len()).expect("oracle input exceeds 4GiB"));
    let mut used = 0;
    // SAFETY: the bridge validates plane allocation sizes through the real C API before reading;
    // output capacity and each input allocation remain alive until all C workers are joined.
    let e = unsafe {
        xs_encode(
            config.as_ptr(),
            pointers.as_ptr(),
            lengths.as_ptr(),
            strides.as_ptr(),
            out.as_mut_ptr(),
            u32::try_from(capacity).unwrap(),
            &mut used,
        )
    };
    if e != 0 {
        return Err(e);
    }
    assert!(used as usize <= out.len());
    out.truncate(used as usize);
    Ok(out)
}
#[derive(Debug)]
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub depth: u8,
    pub format: u32,
    pub count: usize,
    pub widths: [u32; 4],
    pub heights: [u32; 4],
    pub planes: [Vec<u8>; 4],
}
pub fn decode(
    stream: &[u8],
    threads: u32,
    all_cpu: bool,
    proxy: u32,
    msb: bool,
    pad: u32,
) -> Result<Decoded, i32> {
    let _guard = ORACLE.lock().unwrap_or_else(|e| e.into_inner());
    let mut layout = [0u32; 18];
    // SAFETY: read-only stream and fixed-size output are valid for the synchronous call.
    let e = unsafe { xs_probe(stream.as_ptr(), stream.len(), proxy, layout.as_mut_ptr()) };
    if e != 0 {
        return Err(e);
    }
    let widths = core::array::from_fn(|c| layout[6 + c * 3]);
    let heights = core::array::from_fn(|c| layout[7 + c * 3]);
    let bytes = if layout[2] <= 8 { 1 } else { 2 };
    let strides = widths.map(|w| w + pad);
    let mut planes: [Vec<u8>; 4] =
        core::array::from_fn(|c| vec![0xa5; ((strides[c] * heights[c]) * bytes) as usize]);
    let lengths = planes.each_ref().map(|p| p.len() as u32);
    let ptrs = planes.each_mut().map(|p| p.as_mut_ptr());
    // SAFETY: geometry and sizes come from the real C probe, the decoder revalidates allocations,
    // and C is closed/joined before any Vec can move or be read.
    let e = unsafe {
        xs_decode(
            stream.as_ptr(),
            stream.len(),
            threads,
            all_cpu as u32,
            proxy,
            msb as u32,
            ptrs.as_ptr(),
            lengths.as_ptr(),
            strides.as_ptr(),
        )
    };
    if e != 0 {
        return Err(e);
    }
    Ok(Decoded {
        width: layout[0],
        height: layout[1],
        depth: layout[2] as u8,
        format: layout[3],
        count: layout[4] as usize,
        widths,
        heights,
        planes,
    })
}

pub mod kernels;
