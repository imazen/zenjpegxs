//! Test-only raw-pointer boundary. Compile the codec's actual private modules;
//! no copied kernel implementations and no public API added to the safe crate.
#![deny(unsafe_op_in_unsafe_fn)]
#![allow(clippy::too_many_arguments, clippy::needless_range_loop, dead_code)]

extern crate alloc;

whereat::define_at_crate_info!();

mod stages;

include!(concat!(env!("OUT_DIR"), "/codec_modules.rs"));

#[allow(unused_imports)]
pub(crate) use decoder::{
    DecodedInfo, Decoder, DecoderConfig, PacketDecoder, PacketFramer, PacketKind,
};
#[allow(unused_imports)]
pub(crate) use encode::{EncodeJob, Encoder, EncoderConfig};
#[allow(unused_imports)]
pub(crate) use encoder::{EncodedFrame, EncoderSession, EncoderSessionConfig, PacketEncoder};
#[allow(unused_imports)]
pub(crate) use encoding_options::{
    BitsPerPixel, ColorTransform, FrameRate, Level, LevelSelection, OutputBudget, Profile,
    ProfileSelection,
};
#[allow(unused_imports)]
pub(crate) use error::Error;
#[allow(unused_imports)]
pub(crate) use header::{FrameInfo, probe_frame};
#[allow(unused_imports)]
pub(crate) use image::ImageRef;
#[allow(unused_imports)]
pub(crate) use types::{
    ColourFormat, CpuProfile, ImageLayout, PlaneLayout, PlanesMut, PlanesRef, ProxyMode, QuantType,
    RateControl, SignHandling, VerticalPrediction,
};

use core::slice;
use std::sync::atomic::{AtomicU64, Ordering};

static CALLS: AtomicU64 = AtomicU64::new(0);
fn called() {
    CALLS.fetch_add(1, Ordering::Relaxed);
}

// The caller contracts are in tools/upstream-tests/rust-kernels.h. These are
// unsafe because a C pointer cannot establish allocation length or exclusivity.
// A panic aborts at the extern-C boundary, failing the test process.
unsafe fn input<'a, T>(p: *const T, n: usize) -> &'a [T] {
    if n == 0 {
        return &[];
    }
    assert!(!p.is_null());
    // SAFETY: caller supplies n initialized, aligned elements for this call.
    unsafe { slice::from_raw_parts(p, n) }
}
unsafe fn output<'a, T>(p: *mut T, n: usize) -> &'a mut [T] {
    if n == 0 {
        return &mut [];
    }
    assert!(!p.is_null());
    // SAFETY: caller supplies n initialized, aligned, exclusively writable elements.
    unsafe { slice::from_raw_parts_mut(p, n) }
}

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_calls() -> u64 {
    CALLS.load(Ordering::Relaxed)
}

/// # Safety
/// The callback/context pair is valid for the duration of this call, may be
/// invoked repeatedly, and must not unwind into Rust or retain stack pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_each_tier(
    callback: unsafe extern "C" fn(*mut core::ffi::c_void),
    context: *mut core::ffi::c_void,
) -> u32 {
    let report = archmage::testing::for_each_token_permutation(
        archmage::testing::CompileTimePolicy::Fail,
        |_| {
            // SAFETY: the C++ wrapper supplies a live stack closure and a
            // nonthrowing trampoline, and this function retains neither.
            unsafe {
                callback(context);
            }
        },
    );
    report.permutations_run as u32
}

/// # Safety
/// callback/context obey xs_rust_each_tier. Run once, with native (0) or
/// maximally disabled/scalar (1), or at-most-v3 (2) dispatch, including all
/// application threads. The v3 token is a stub on other architectures.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_with_dispatch(
    mode: u32,
    callback: unsafe extern "C" fn(*mut core::ffi::c_void),
    context: *mut core::ffi::c_void,
) -> u32 {
    assert!(mode <= 2);
    if mode == 0 {
        // A fresh application process already uses native runtime dispatch.
        // Avoid test-permutation thread bookkeeping before the C program can
        // handle allocation errors. Forced tiers retain their explicit guard.
        // SAFETY: the caller supplies one live stack closure for this call.
        unsafe { callback(context) };
        return 1;
    }
    let v3 = <archmage::X64V3Token as archmage::SimdToken>::NAME;
    let mut disabled = 0;
    if mode != 0 {
        let _ = archmage::testing::for_each_token_permutation(
            archmage::testing::CompileTimePolicy::Fail,
            |p| {
                if mode != 2 || !p.disabled.contains(&v3) {
                    disabled = disabled.max(p.disabled.len());
                }
            },
        );
    }
    let mut calls = 0;
    let _ = archmage::testing::for_each_token_permutation(
        archmage::testing::CompileTimePolicy::Fail,
        |p| {
            if calls == 0
                && p.disabled.len() == disabled
                && (mode != 2 || !p.disabled.contains(&v3))
            {
                std::eprintln!("Rust test dispatch: {}", p.label);
                // SAFETY: the C++ application supplies one live stack closure.
                unsafe {
                    callback(context);
                }
                calls += 1;
            }
        },
    );
    calls
}

macro_rules! quant_export {
    ($name:ident, $is_dequant:expr) => {
        /// # Safety
        /// Buffers obey rust-kernels.h; coefficient and GCLI arrays are disjoint.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(
            p: *mut u16,
            n: u32,
            g: *const u8,
            group: u32,
            gtli: u8,
            kind: i32,
        ) {
            called();
            assert_eq!(group, 4);
            assert!((0..=1).contains(&kind));
            // SAFETY: lengths and distinct allocations are provided by the fixture.
            let (p, g) = unsafe { (output(p, n as usize), input(g, n.div_ceil(4) as usize)) };
            if $is_dequant {
                quant::dequantize(p, g, gtli, kind == 1).expect("dequant fixture arguments");
            } else {
                let kind = if kind == 1 {
                    types::QuantType::Uniform
                } else {
                    types::QuantType::Deadzone
                };
                quant::quantize(p, g, gtli, kind).expect("quant fixture arguments");
            }
        }
    };
}
quant_export!(xs_rust_quant, false);
quant_export!(xs_rust_dequant, true);

/// # Safety
/// Three disjoint buffers, containing ceil(n/2), floor(n/2), n elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_dwt_h(lf: *mut i32, hf: *mut i32, src: *const i32, n: u32) {
    called();
    let n = n as usize;
    // SAFETY: buffers meet the documented sizes and are disjoint.
    unsafe {
        kernels::dwt_h(
            output(lf, n.div_ceil(2)),
            output(hf, n / 2),
            input(src, n),
            n,
        );
    }
}

macro_rules! idwt_export {
    ($name:ident, $ty:ty, $variant:ident) => {
        /// # Safety
        /// Buffers obey rust-kernels.h and do not overlap.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(
            lf: *const $ty,
            hf: *const u16,
            dst: *mut i32,
            n: u32,
            shift: u8,
        ) {
            called();
            let n = n as usize;
            // SAFETY: lengths and disjointness are the caller's contract.
            unsafe {
                kernels::idwt_h(
                    kernels::Lf::$variant(input(lf, n.div_ceil(2))),
                    input(hf, n / 2),
                    output(dst, n),
                    n,
                    shift as u32,
                );
            }
        }
    };
}
idwt_export!(xs_rust_idwt_h16, u16, S16);
idwt_export!(xs_rust_idwt_h32, i32, S32);

macro_rules! lift2 {
    ($name:ident, $kernel:ident) => {
        /// # Safety
        /// Three disjoint arrays of n elements.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(n: u32, dst: *mut i32, a: *const i32, b: *const i32) {
            called();
            // SAFETY: caller supplies the documented arrays.
            unsafe {
                kernels::$kernel(
                    output(dst, n as usize),
                    input(b, n as usize),
                    input(a, n as usize),
                );
            }
        }
    };
}
lift2!(xs_rust_hf0, enc_sub);
lift2!(xs_rust_lf0, enc_upd1);

/// # Safety
/// All arrays have n elements and are disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_lfhf0(
    n: u32,
    lf: *mut i32,
    hf: *mut i32,
    a: *const i32,
    b: *const i32,
    c: *const i32,
) {
    called();
    // SAFETY: caller provides five disjoint arrays.
    unsafe {
        let (lf, hf, a, b, c) = (
            output(lf, n as usize),
            output(hf, n as usize),
            input(a, n as usize),
            input(b, n as usize),
            input(c, n as usize),
        );
        kernels::enc_pred(hf, b, a, c);
        kernels::enc_upd1(lf, a, hf);
    }
}

/// # Safety
/// All arrays have n elements and are disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_lfhfx(
    n: u32,
    lf: *mut i32,
    hf: *mut i32,
    prev: *const i32,
    a: *const i32,
    b: *const i32,
    c: *const i32,
) {
    called();
    // SAFETY: caller provides six disjoint arrays.
    unsafe {
        let (lf, hf, prev, a, b, c) = (
            output(lf, n as usize),
            output(hf, n as usize),
            input(prev, n as usize),
            input(a, n as usize),
            input(b, n as usize),
            input(c, n as usize),
        );
        kernels::enc_pred(hf, b, a, c);
        kernels::enc_upd2(lf, a, prev, hf);
    }
}

/// # Safety
/// All arrays have n elements and are disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_lfhflast(
    n: u32,
    lf: *mut i32,
    hf: *mut i32,
    prev: *const i32,
    a: *const i32,
    b: *const i32,
) {
    called();
    // SAFETY: caller provides five disjoint arrays.
    unsafe {
        let (lf, hf, prev, a, b) = (
            output(lf, n as usize),
            output(hf, n as usize),
            input(prev, n as usize),
            input(a, n as usize),
            input(b, n as usize),
        );
        kernels::enc_sub(hf, b, a);
        kernels::enc_upd2(lf, a, prev, hf);
    }
}

/// # Safety
/// All arrays have n elements and are disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_lfhfprev(
    n: u32,
    lf: *mut i32,
    hf: *mut i32,
    a: *const i32,
    b: *const i32,
    c: *const i32,
    d: *const i32,
    e: *const i32,
) {
    called();
    // SAFETY: caller provides seven disjoint arrays.
    unsafe {
        kernels::enc_x_prev(
            output(lf, n as usize),
            output(hf, n as usize),
            input(a, n as usize),
            input(b, n as usize),
            input(c, n as usize),
            input(d, n as usize),
            input(e, n as usize),
        );
    }
}

/// # Safety
/// All arrays have n elements and are disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_recalc_hf(
    n: u32,
    dst: *mut i32,
    a: *const i32,
    b: *const i32,
    c: *const i32,
) {
    called();
    // SAFETY: caller provides four disjoint arrays.
    unsafe {
        kernels::enc_pred(
            output(dst, n as usize),
            input(b, n as usize),
            input(a, n as usize),
            input(c, n as usize),
        );
    }
}

/// # Safety
/// All input rows contain n elements. rows points to four initialized,
/// writable, mutually disjoint rows, disjoint from the inputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_idwt_v(
    lf: *const i32,
    h0: *const i32,
    h1: *const i32,
    rows: *const *mut i32,
    n: u32,
    first: i32,
    last: i32,
    height: i32,
) {
    called();
    let n = n as usize;
    // Gather/scatter adapts C's separate rows to the codec's single allocation.
    // SAFETY: all four row pointers and their initialized contents are valid.
    unsafe {
        let rows = input(rows, 4);
        let mut out = Vec::with_capacity(4 * n);
        for &row in rows {
            out.extend_from_slice(input(row, n));
        }
        idwt::vertical(
            input(lf, n),
            input(h0, n),
            input(h1, n),
            &mut out,
            &[0, n, 2 * n, 3 * n],
            n,
            first != 0,
            last != 0,
            height as u32,
        );
        for (i, &row) in rows.iter().enumerate() {
            output(row, n).copy_from_slice(&out[i * n..(i + 1) * n]);
        }
    }
}

/// # Safety
/// Same initialized, disjoint row contract as xs_rust_idwt_v.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_idwt_recalc(
    lf: *const i32,
    h0: *const i32,
    h1: *const i32,
    rows: *const *mut i32,
    n: u32,
    idx: u32,
) {
    called();
    // SAFETY: caller provides valid input rows and an exclusively writable row zero.
    unsafe {
        idwt::vertical_recalc(
            input(lf, n as usize),
            input(h0, n as usize),
            input(h1, n as usize),
            output(*rows, n as usize),
            0,
            n as usize,
            idx as usize,
        );
    }
}

/// # Safety
/// n input i32s and n output u16s. Unlike other exports, these MAY overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_image_shift(
    dst: *mut u16,
    src: *const i32,
    n: u32,
    shift: i32,
    offset: i32,
) {
    called();
    // SAFETY: copy before creating the output borrow: upstream tests use in-place narrowing.
    let src = unsafe { input(src, n as usize) }.to_vec();
    unsafe {
        kernels::image_shift(output(dst, n as usize), &src, shift as u32, offset);
    }
}

/// # Safety
/// p contains n initialized, exclusively writable u16s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_inv_sign(p: *mut u16, n: u32) {
    called();
    // SAFETY: caller supplies the documented writable array.
    unsafe {
        kernels::inv_sign(output(p, n as usize));
    }
}

/// # Safety
/// Source and destination contain n elements and do not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_scale8(
    src: *const u8,
    dst: *mut i32,
    n: u32,
    shift: u8,
    offset: i32,
) {
    called();
    // SAFETY: caller supplies disjoint arrays.
    unsafe {
        kernels::scale_in_8(
            input(src, n as usize),
            output(dst, n as usize),
            shift as u32,
            offset,
        );
    }
}

/// # Safety
/// Source and destination contain n elements and do not overlap; depth <= 16.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_scale16(
    src: *const u16,
    dst: *mut i32,
    n: u32,
    shift: u8,
    offset: i32,
    depth: u8,
) {
    called();
    let mask = (u16::MAX as u32 >> (16 - depth)) as u16;
    // SAFETY: caller supplies disjoint arrays.
    unsafe {
        kernels::scale_in_16(
            input(src, n as usize),
            output(dst, n as usize),
            shift as u32,
            offset,
            mask,
        );
    }
}

/// # Safety
/// Source and destination contain n elements and do not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_scale16_msb(
    src: *const u16,
    dst: *mut i32,
    n: u32,
    shift: u8,
    offset: i32,
    _depth: u8,
) {
    called();
    // SAFETY: caller supplies disjoint arrays.
    unsafe {
        kernels::scale_in_16_msb(
            input(src, n as usize),
            output(dst, n as usize),
            shift as u32,
            offset,
        );
    }
}

/// # Safety
/// src and dst contain n elements and do not overlap; 1 <= depth <= bw <= 30.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_scale_out16_msb(
    src: *const i32,
    bw: u32,
    depth: u32,
    dst: *mut u16,
    n: u32,
) {
    called();
    let shift = bw - depth;
    // SAFETY: caller supplies disjoint arrays and valid scaling parameters.
    unsafe {
        kernels::scale_out_16(
            input(src, n as usize),
            output(dst, n as usize),
            1 << (bw - 1),
            (1 << shift) >> 1,
            shift,
            (1 << depth) - 1,
            16 - depth,
        );
    }
}

/// # Safety
/// C reader fields describe a valid input allocation. All other buffers are
/// disjoint; dst has n writable (possibly uninitialized) elements, gcli
/// ceil(n/4) initialized elements, and initialized scalar pointers one each.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_unpack(
    mem: *const u8,
    size: u32,
    offset: *mut u32,
    bits: *mut u32,
    dst: *mut u16,
    n: u32,
    gcli: *const u8,
    gtli: u8,
    signs: u8,
    leftover: *mut u8,
    budget: *mut i32,
) -> i32 {
    called();
    // SAFETY: the C shim supplies these exact reader fields and valid arrays.
    unsafe {
        let mut r = reader::BitReader {
            mem: input(mem, size as usize),
            offset: *offset,
            bits_used: *bits,
        };
        let mut coefficients = unpack::zeros::<u16>(n as usize).expect("fixture allocation");
        let result = unpack::unpack_data(
            &mut r,
            &mut coefficients,
            input(gcli, n.div_ceil(4) as usize),
            gtli,
            signs != 0,
            &mut *budget,
        );
        if n != 0 {
            assert!(!dst.is_null());
            core::ptr::copy_nonoverlapping(coefficients.as_ptr(), dst, n as usize);
        }
        *offset = r.offset;
        *bits = r.bits_used;
        match result {
            Ok(v) => {
                if !n.is_multiple_of(4) && signs != 0 {
                    *leftover = v;
                }
                0
            }
            Err(_) => 0x80003001u32 as i32,
        }
    }
}

fn decoder_error(error: crate::Error) -> i32 {
    (match error {
        crate::Error::BitstreamTooShort => 0x80003003u32,
        crate::Error::ConfigChange => 0x80003004,
        crate::Error::OutOfMemory => 0x80001000,
        crate::Error::BadParameter => 0x80001005,
        _ => 0x80003001,
    }) as i32
}

fn decode_owned(decoder: &mut crate::Decoder, bytes: &[u8]) -> crate::error::Result<()> {
    let layout = decoder.layout();
    let sizes = layout
        .planes
        .map(|p| (p.width as usize) * (p.height as usize));
    if layout.bit_depth <= 8 {
        let mut buffers: [Vec<u8>; 4] = core::array::from_fn(|_| Vec::new());
        for (b, n) in buffers.iter_mut().zip(sizes) {
            b.try_reserve_exact(n)
                .map_err(|_| crate::Error::OutOfMemory)?;
            b.resize(n, 0);
        }
        let mut i = 0;
        let planes = buffers.each_mut().map(|b| {
            let stride = layout.planes[i].width as usize;
            i += 1;
            (b.as_mut_slice(), stride)
        });
        decoder.decode_raw(bytes, crate::PlanesMut::U8(planes))?;
    } else {
        let mut buffers: [Vec<u16>; 4] = core::array::from_fn(|_| Vec::new());
        for (b, n) in buffers.iter_mut().zip(sizes) {
            b.try_reserve_exact(n)
                .map_err(|_| crate::Error::OutOfMemory)?;
            b.resize(n, 0);
        }
        let mut i = 0;
        let planes = buffers.each_mut().map(|b| {
            let stride = layout.planes[i].width as usize;
            i += 1;
            (b.as_mut_slice(), stride)
        });
        decoder.decode_raw(bytes, crate::PlanesMut::U16(planes))?;
    }
    Ok(())
}

/// # Safety
/// Non-null streams contain the stated number of initialized bytes. NULL first
/// is accepted as an error fixture; NULL second requests just the first frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_decode_pair(
    a: *const u8,
    an: usize,
    b: *const u8,
    bn: usize,
    threads: u32,
) -> i32 {
    called();
    if a.is_null() || an == 0 {
        return 0x80003000u32 as i32;
    }
    // SAFETY: non-null input buffers obey the documented allocation lengths.
    let result = unsafe {
        (|| {
            let a = input(a, an);
            let mut decoder = crate::Decoder::new(
                a,
                crate::DecoderConfig {
                    threads: threads as usize,
                    ..Default::default()
                },
            )?;
            decode_owned(&mut decoder, a)?;
            if !b.is_null() {
                if bn == 0 {
                    return crate::error::located(crate::Error::BitstreamTooShort);
                }
                decode_owned(&mut decoder, input(b, bn))?;
            }
            Ok(())
        })()
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            let (error, _) = e.decompose();
            decoder_error(error)
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_search_new(
    beg: u32,
    end: u32,
    below: u8,
    step: u32,
) -> *mut core::ffi::c_void {
    called();
    Box::into_raw(Box::new(binary_search::BinarySearch::new(
        beg,
        end,
        below != 0,
        step,
    )))
    .cast()
}

/// # Safety
/// p is NULL or an unfreed pointer returned by xs_rust_search_new, exclusively owned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_search_free(p: *mut core::ffi::c_void) {
    if !p.is_null() {
        // SAFETY: ownership of the allocation is returned exactly once by C++ RAII.
        unsafe {
            drop(Box::from_raw(p.cast::<binary_search::BinarySearch>()));
        }
    }
}

/// # Safety
/// p is live and exclusively borrowed, index is a disjoint writable u32.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_search_next(
    p: *mut core::ffi::c_void,
    step: i32,
    index: *mut u32,
) -> i32 {
    called();
    let step = match step {
        0 => binary_search::Step::Begin,
        1 => binary_search::Step::TooSmall,
        2 => binary_search::Step::TooBig,
        3 => binary_search::Step::OutOfRange,
        _ => panic!("bad search step"),
    };
    assert!(!p.is_null() && !index.is_null());
    // SAFETY: caller owns this live search and the disjoint output scalar.
    unsafe {
        match (*p.cast::<binary_search::BinarySearch>()).next(step) {
            binary_search::SearchResult::Continue(i) => {
                *index = i;
                0
            }
            binary_search::SearchResult::Found(i) => {
                *index = i;
                1
            }
            binary_search::SearchResult::Error => 2,
        }
    }
}

/// # Safety
/// mem has size bytes; reader position scalars are initialized, writable and disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_read4(
    mem: *const u8,
    size: u32,
    offset: *mut u32,
    bits: *mut u32,
) -> u8 {
    called();
    // SAFETY: caller supplies valid reader state and input allocation.
    unsafe {
        let mut r = reader::BitReader {
            mem: input(mem, size as usize),
            offset: *offset,
            bits_used: *bits,
        };
        let value = r.nibble();
        *offset = r.offset;
        *bits = r.bits_used;
        value
    }
}

/// # Safety
/// mem has size exclusively writable, initialized bytes; the bit range fits.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_update_bits(mem: *mut u8, size: u32, at: u32, value: u32, n: u8) {
    called();
    // SAFETY: caller supplies the initialized writable bitstream allocation.
    unsafe {
        writer::BitWriter::new(output(mem, size as usize)).update_bits(at, value, n as u32);
    }
}
