//! Blocking fixture transport around the actual reusable Rust sessions. C++
//! handles C queue-shaped test plumbing; this module owns every codec operation.
use crate::{
    ColourFormat, CpuProfile, Decoder, DecoderConfig, EncodedFrame, EncoderSession,
    EncoderSessionConfig, Error, ImageLayout, PlanesMut, PlanesRef, QuantType, RateControl,
    SignHandling, VerticalPrediction,
};
use core::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};

static FRAME_CALLS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static PACKET_CALLS: AtomicU64 = AtomicU64::new(0);
static PACKET_SLICES: AtomicU64 = AtomicU64::new(0);
pub(super) fn packet_slice_called() {
    PACKET_SLICES.fetch_add(1, Ordering::Relaxed);
}
#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_packet_slices() -> u64 {
    PACKET_SLICES.load(Ordering::Relaxed)
}
#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_packet_calls() -> u64 {
    PACKET_CALLS.load(Ordering::Relaxed)
}
#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_frame_calls(kind: u32) -> u64 {
    FRAME_CALLS[kind as usize].load(Ordering::Relaxed)
}

fn format(code: u32) -> crate::error::Result<ColourFormat> {
    Ok(match code {
        1 | 6 => ColourFormat::Gray,
        2 => ColourFormat::Yuv420,
        3 => ColourFormat::Yuv422,
        4 => ColourFormat::Yuv444,
        5 => ColourFormat::FourComponents,
        7 => ColourFormat::Yuv422Alpha,
        8 => ColourFormat::Rgb,
        9 => ColourFormat::Rgba,
        21 => ColourFormat::PackedYuv444OrRgb,
        22 => ColourFormat::PackedV210,
        _ => return crate::error::located(Error::BadParameter),
    })
}
fn format_code(f: ColourFormat) -> u32 {
    match f {
        ColourFormat::Gray => 1,
        ColourFormat::Yuv420 => 2,
        ColourFormat::Yuv422 => 3,
        ColourFormat::Yuv444 => 4,
        ColourFormat::FourComponents => 5,
        ColourFormat::Yuv422Alpha => 7,
        ColourFormat::Rgb => 8,
        ColourFormat::Rgba => 9,
        ColourFormat::PackedYuv444OrRgb => 21,
        ColourFormat::PackedV210 => 22,
    }
}
fn config(p: &[u32]) -> crate::error::Result<EncoderSessionConfig> {
    for i in [12, 14, 15, 16, 17, 18, 21] {
        if p[i] > 1 {
            return crate::error::located(Error::BadParameter);
        }
    }
    Ok(EncoderSessionConfig {
        width: p[0],
        height: p[1],
        bit_depth: p[2].try_into().map_err(|_| Error::BadParameter)?,
        format: format(p[3])?,
        bpp_numerator: p[4],
        bpp_denominator: p[5],
        decom_v: p[6].try_into().map_err(|_| Error::BadParameter)?,
        decom_h: p[7].try_into().map_err(|_| Error::BadParameter)?,
        slice_height: p[8],
        quantization: match p[9] {
            0 => QuantType::Deadzone,
            1 => QuantType::Uniform,
            _ => return crate::error::located(Error::BadParameter),
        },
        rate_control: match p[10] {
            0 => RateControl::PerPrecinct,
            1 => RateControl::PerPrecinctMovePadding,
            2 => RateControl::PerSlice,
            3 => RateControl::PerSliceMaxRate,
            _ => return crate::error::located(Error::BadParameter),
        },
        signs: match p[11] {
            0 => SignHandling::Off,
            1 => SignHandling::Fast,
            2 => SignHandling::Full,
            _ => return crate::error::located(Error::BadParameter),
        },
        significance: p[12] != 0,
        vertical_prediction: match p[13] {
            0 => VerticalPrediction::Disabled,
            1 => VerticalPrediction::ZeroResidual,
            2 => VerticalPrediction::ZeroCoefficients,
            _ => return crate::error::located(Error::BadParameter),
        },
        raw_mode_disabled: p[14] != 0,
        cap_compat: p[15] != 0,
        lossless: p[16] != 0,
        msb_aligned: p[17] != 0,
        color_transform: p[18] != 0,
        cpu_profile: match p[19] {
            0 => CpuProfile::LowLatency,
            1 => CpuProfile::LowCpu,
            _ => return crate::error::located(Error::BadParameter),
        },
        threads: p[20].max(1) as usize,
        slice_packetization: p[21] != 0,
        profile_override: p[22].try_into().map_err(|_| Error::BadParameter)?,
        level_override: p[23].try_into().map_err(|_| Error::BadParameter)?,
    })
}
fn status(error: Error) -> i32 {
    match error {
        Error::ImpossibleCompression => 0x80001001u32 as i32,
        Error::EncodeFrame => 0x80002035u32 as i32,
        e => crate::decoder_error(e),
    }
}
fn status_at(error: whereat::At<Error>) -> i32 {
    let (error, _) = error.decompose();
    status(error)
}
fn layout_words(layout: ImageLayout) -> [u32; 13] {
    let mut result = [0; 13];
    result[..5].copy_from_slice(&[
        layout.width,
        layout.height,
        layout.bit_depth as u32,
        layout.plane_count as u32,
        format_code(layout.format),
    ]);
    for (i, p) in layout.planes.iter().enumerate() {
        result[5 + 2 * i] = p.width;
        result[6 + 2 * i] = p.height;
    }
    result
}
struct EncodeSession {
    encoder: EncoderSession,
    frame: EncodedFrame,
}
struct DecodeSession {
    decoder: Decoder,
    packet: Option<super::packet::PacketInput>,
}

fn handle<T>(value: T) -> crate::error::Result<*mut c_void> {
    let mut storage = Vec::new();
    storage
        .try_reserve_exact(1)
        .map_err(|_| Error::OutOfMemory)?;
    storage.push(value);
    // Exact reservation gives a one-element allocation. Retain its slice
    // ownership for the matching free function instead of infallible Box::new.
    Ok(Box::into_raw(storage.into_boxed_slice()).cast::<T>().cast())
}

/// # Safety
/// params has 25 initialized words in oracle_config::c_config order; status
/// and layout (13 words) are disjoint writable initialized outputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_encoder_new(
    params: *const u32,
    out_status: *mut i32,
    layout: *mut u32,
) -> *mut c_void {
    crate::called();
    // SAFETY: the fixture provides initialized descriptors and disjoint outputs.
    unsafe {
        let created = config(crate::input(params, 25))
            .and_then(EncoderSession::new)
            .and_then(|encoder| {
                crate::output(layout, 13).copy_from_slice(&layout_words(encoder.layout()));
                handle(EncodeSession {
                    encoder,
                    frame: EncodedFrame {
                        data: Vec::new(),
                        packets: Vec::new(),
                    },
                })
            });
        match created {
            Ok(session) => {
                *out_status = 0;
                session
            }
            Err(e) => {
                *out_status = status_at(e);
                core::ptr::null_mut()
            }
        }
    }
}

// Only initialized active input pixels are read. Padding in C allocations may
// be uninitialized, so create initialized views retaining the caller's stride.
unsafe fn gather<T: Copy + Default>(
    sources: &[*const c_void],
    strides: &[u32],
    allocations: &[u32],
    layout: ImageLayout,
) -> crate::error::Result<[Vec<T>; 4]> {
    let mut buffers: [Vec<T>; 4] = core::array::from_fn(|_| Vec::new());
    for c in 0..layout.plane_count as usize {
        let p = layout.planes[c];
        let width = p.width as usize
            * if layout.format == ColourFormat::PackedYuv444OrRgb {
                3
            } else {
                1
            };
        let stride = strides[c] as usize;
        if sources[c].is_null() {
            return crate::error::located(Error::BadParameter);
        }
        crate::types::check_rows(
            allocations[c] as usize / core::mem::size_of::<T>(),
            stride,
            width as u64,
            p.height,
        )?;
        let count = (p.height as usize - 1) * stride + width;
        buffers[c] = crate::unpack::zeros(count)?;
        for y in 0..p.height as usize {
            // SAFETY: bounds above establish each initialized active source row;
            // padding is never borrowed or read.
            let row = unsafe { crate::input(sources[c].cast::<T>().add(y * stride), width) };
            buffers[c][y * stride..y * stride + width].copy_from_slice(row);
        }
    }
    Ok(buffers)
}

/// # Safety
/// session is exclusive and live; sources, strides and allocations have four
/// initialized entries. Each active source pixel is initialized and aligned;
/// padding need not be. allocations counts bytes. No descriptor aliases session.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_encoder_encode(
    session: *mut c_void,
    sources: *const *const c_void,
    strides: *const u32,
    allocations: *const u32,
) -> i32 {
    crate::called();
    // SAFETY: caller owns the live session and described source allocations.
    let result = unsafe {
        (|| {
            let session = &mut *session.cast::<EncodeSession>();
            let layout = session.encoder.layout();
            let sources = crate::input(sources, 4);
            let strides = crate::input(strides, 4);
            let allocations = crate::input(allocations, 4);
            if layout.bit_depth <= 8 {
                let buffers = gather::<u8>(sources, strides, allocations, layout)?;
                let input = PlanesRef::U8(core::array::from_fn(|c| {
                    (buffers[c].as_slice(), strides[c] as usize)
                }));
                FRAME_CALLS[0].fetch_add(1, Ordering::Relaxed);
                session.encoder.encode_into(input, &mut session.frame)
            } else {
                let buffers = gather::<u16>(sources, strides, allocations, layout)?;
                let input = PlanesRef::U16(core::array::from_fn(|c| {
                    (buffers[c].as_slice(), strides[c] as usize)
                }));
                FRAME_CALLS[0].fetch_add(1, Ordering::Relaxed);
                session.encoder.encode_into(input, &mut session.frame)
            }
        })()
    };
    result.map_or_else(status_at, |()| 0)
}

/// # Safety
/// session is live and immutable; length is writable. Returned bytes are valid
/// only until the next encode/free, and must never be mutated or freed by C.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_encoder_data(
    session: *const c_void,
    length: *mut usize,
) -> *const u8 {
    // SAFETY: caller retains the session and supplies the writable length.
    unsafe {
        let s = &*session.cast::<EncodeSession>();
        *length = s.frame.data.len();
        s.frame.data.as_ptr()
    }
}

/// # Safety
/// session is live/immutable; start/end are disjoint writable usize outputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_encoder_packet(
    session: *const c_void,
    index: usize,
    start: *mut usize,
    end: *mut usize,
) -> u8 {
    // SAFETY: the caller retains the encoder and supplies valid scalar outputs.
    unsafe {
        let session = &*session.cast::<EncodeSession>();
        if let Some(range) = session.frame.packets.get(index) {
            *start = range.start;
            *end = range.end;
            1
        } else {
            0
        }
    }
}
/// # Safety
/// session is NULL or an exclusively owned encoder handle, released once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_encoder_free(session: *mut c_void) {
    if !session.is_null() {
        // SAFETY: the handle owns exactly one initialized EncodeSession.
        unsafe {
            drop(Box::from_raw(core::ptr::slice_from_raw_parts_mut(
                session.cast::<EncodeSession>(),
                1,
            )));
        }
    }
}

/// # Safety
/// bytes has length initialized bytes; status and layout are initialized,
/// writable and disjoint. Returned decoder is exclusively owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_decoder_new(
    bytes: *const u8,
    length: usize,
    threads: u32,
    proxy: u32,
    msb: u32,
    out_status: *mut i32,
    layout: *mut u32,
) -> *mut c_void {
    // SAFETY: this forwards the same caller-owned allocations with frame mode.
    unsafe { xs_rust_decoder_new_mode(bytes, length, threads, proxy, msb, 0, out_status, layout) }
}

/// # Safety
/// Same buffer/ownership contract as xs_rust_decoder_new. mode selects the
/// private C test transport (0 frame, 1 complete-frame packet reassembly).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_decoder_new_mode(
    bytes: *const u8,
    length: usize,
    threads: u32,
    proxy: u32,
    msb: u32,
    mode: u32,
    out_status: *mut i32,
    layout: *mut u32,
) -> *mut c_void {
    crate::called();
    // SAFETY: caller provides input and output allocations of the stated sizes.
    unsafe {
        if msb > 1 || mode > 1 {
            *out_status = status(Error::BadParameter);
            return core::ptr::null_mut();
        }
        let proxy = match proxy {
            0 => crate::ProxyMode::Full,
            1 => crate::ProxyMode::Half,
            2 => crate::ProxyMode::Quarter,
            _ => {
                *out_status = status(Error::BadParameter);
                return core::ptr::null_mut();
            }
        };
        let input = crate::input(bytes, length);
        let create = || {
            let packet = if mode == 1 {
                Some(super::packet::PacketInput::new(
                    input,
                    DecoderConfig {
                        threads: threads.max(1) as usize,
                        proxy,
                        msb_aligned: msb != 0,
                        output_format: crate::decoder::DecoderOutputFormat::Planar,
                    },
                )?)
            } else {
                None
            };
            let decoder = Decoder::new(
                input,
                DecoderConfig {
                    threads: threads.max(1) as usize,
                    proxy,
                    msb_aligned: msb != 0,
                    output_format: crate::decoder::DecoderOutputFormat::Planar,
                },
            )?;
            crate::output(layout, 13).copy_from_slice(&layout_words(decoder.layout()));
            handle(DecodeSession { decoder, packet })
        };
        match create() {
            Ok(session) => {
                *out_status = 0;
                session
            }
            Err(e) => {
                *out_status = status_at(e);
                core::ptr::null_mut()
            }
        }
    }
}

/// # Safety
/// session is live/exclusive; bytes is initialized. outputs/strides/allocations
/// have four initialized descriptors for disjoint writable allocations. Active
/// output memory may be uninitialized; only reconstructed active pixels are
/// copied back, preserving C padding. Strides count samples, allocations bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_decoder_decode(
    session: *mut c_void,
    bytes: *const u8,
    length: usize,
    outputs: *const *mut c_void,
    strides: *const u32,
    allocations: *const u32,
) -> i32 {
    crate::called();
    // SAFETY: pointers and allocation sizes obey the boundary contract.
    let result = unsafe {
        let state = &mut *session.cast::<DecodeSession>();
        decode_view(
            &mut state.decoder,
            crate::input(bytes, length),
            outputs,
            strides,
            allocations,
            false,
        )
    };
    result.map_or_else(status_at, |()| 0)
}

fn check_output(
    layout: ImageLayout,
    pointers: &[*mut c_void],
    strides: &[u32],
    allocations: &[u32],
) -> crate::error::Result<()> {
    let pixel_size = if layout.bit_depth <= 8 { 1 } else { 2 };
    for c in 0..layout.plane_count as usize {
        if pointers[c].is_null() {
            return crate::error::located(Error::BadParameter);
        }
        let p = layout.planes[c];
        crate::types::check_rows(
            allocations[c] as usize / pixel_size,
            strides[c] as usize,
            u64::from(p.width),
            p.height,
        )?;
    }
    Ok(())
}

unsafe fn decode_view(
    decoder: &mut Decoder,
    input: &[u8],
    outputs: *const *mut c_void,
    strides: *const u32,
    allocations: *const u32,
    packet: bool,
) -> crate::error::Result<()> {
    // SAFETY: all descriptors and exclusive output allocations obey the same
    // contract as xs_rust_decoder_decode. Input is disjoint from those outputs.
    unsafe {
        (|| {
            let layout = decoder.layout();
            let pointers = crate::input(outputs, 4);
            let strides = crate::input(strides, 4);
            let allocations = crate::input(allocations, 4);
            check_output(layout, pointers, strides, allocations)?;
            macro_rules! decode {
                ($ty:ty,$variant:ident) => {{
                    let mut buffers: [Vec<$ty>; 4] = core::array::from_fn(|_| Vec::new());
                    for c in 0..layout.plane_count as usize {
                        let p = layout.planes[c];
                        let stride = strides[c] as usize;
                        let count = (p.height as usize - 1) * stride + p.width as usize;
                        buffers[c] = crate::unpack::zeros(count)?;
                    }
                    let mut c = 0;
                    let output = buffers.each_mut().map(|b| {
                        let view = (b.as_mut_slice(), strides[c] as usize);
                        c += 1;
                        view
                    });
                    FRAME_CALLS[1].fetch_add(1, Ordering::Relaxed);
                    if packet {
                        PACKET_CALLS.fetch_add(1, Ordering::Relaxed);
                    }
                    decoder.decode_raw(input, PlanesMut::$variant(output))?;
                    for c in 0..layout.plane_count as usize {
                        let p = layout.planes[c];
                        let stride = strides[c] as usize;
                        for y in 0..p.height as usize {
                            core::ptr::copy_nonoverlapping(
                                buffers[c][y * stride..].as_ptr(),
                                pointers[c].cast::<$ty>().add(y * stride),
                                p.width as usize,
                            );
                        }
                    }
                }};
            }
            if layout.bit_depth <= 8 {
                decode!(u8, U8);
            } else {
                decode!(u16, U16);
            }
            Ok(())
        })()
    }
}

/// # Safety
/// session is live; four descriptors are initialized and disjoint. This checks
/// their metadata only and never borrows or dereferences output pixel storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_decoder_check_output(
    session: *const c_void,
    outputs: *const *mut c_void,
    strides: *const u32,
    allocations: *const u32,
) -> i32 {
    crate::called();
    // SAFETY: the caller retains the session and provides four descriptors.
    let result = unsafe {
        check_output(
            (&*session.cast::<DecodeSession>()).decoder.layout(),
            crate::input(outputs, 4),
            crate::input(strides, 4),
            crate::input(allocations, 4),
        )
    };
    result.map_or_else(status_at, |()| 0)
}

/// # Safety
/// session is an exclusive live packet-mode handle. bytes is initialized and
/// disjoint; consumed/ready are exclusive scalar outputs, disjoint from both.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_decoder_push(
    session: *mut c_void,
    bytes: *const u8,
    length: usize,
    consumed: *mut u32,
    ready: *mut u8,
) -> i32 {
    crate::called();
    // SAFETY: the caller owns the handle and supplies initialized input/output.
    unsafe {
        *consumed = 0;
        *ready = 0;
        let state = &mut *session.cast::<DecodeSession>();
        let result = state
            .packet
            .as_mut()
            .ok_or_else(|| whereat::at!(Error::BadParameter))
            .and_then(|p| p.push(crate::input(bytes, length)));
        match result {
            Ok((n, complete)) => {
                *consumed = n.try_into().expect("C input length fits u32");
                *ready = u8::from(complete);
                0
            }
            Err(e) => status_at(e),
        }
    }
}

/// # Safety
/// session and output descriptors obey xs_rust_decoder_decode. Packet input is
/// owned by this handle; no C input pointer is retained between calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_decoder_finish_packet(
    session: *mut c_void,
    outputs: *const *mut c_void,
    strides: *const u32,
    allocations: *const u32,
) -> i32 {
    crate::called();
    // SAFETY: the caller retains the session and exclusive output allocations.
    let result = unsafe {
        let state = &mut *session.cast::<DecodeSession>();
        match state.packet.as_mut() {
            Some(packet) => (|| {
                FRAME_CALLS[1].fetch_add(1, Ordering::Relaxed);
                PACKET_CALLS.fetch_add(1, Ordering::Relaxed);
                if packet.malformed_lcod {
                    return crate::error::located(Error::InvalidBitstream);
                }
                if !packet.complete {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                let layout = state.decoder.layout();
                let pointers = crate::input(outputs, 4);
                let strides = crate::input(strides, 4);
                let allocations = crate::input(allocations, 4);
                check_output(layout, pointers, strides, allocations)?;
                macro_rules! copy {
                    ($storage:ident,$ty:ty) => {{
                        for c in 0..layout.plane_count as usize {
                            let p = layout.planes[c];
                            let width = p.width as usize;
                            for y in 0..p.height as usize {
                                core::ptr::copy_nonoverlapping(
                                    packet.$storage[c][y * width..].as_ptr(),
                                    pointers[c].cast::<$ty>().add(y * strides[c] as usize),
                                    width,
                                );
                            }
                        }
                    }};
                }
                if layout.bit_depth <= 8 {
                    copy!(bytes, u8);
                } else {
                    copy!(words, u16);
                }
                packet.complete = false;
                Ok(())
            })(),
            None => crate::error::located(Error::BadParameter),
        }
    };
    result.map_or_else(status_at, |()| 0)
}
/// # Safety
/// session is NULL or an exclusively owned decoder handle, released once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_decoder_free(session: *mut c_void) {
    if !session.is_null() {
        // SAFETY: the handle owns exactly one initialized DecodeSession.
        unsafe {
            drop(Box::from_raw(core::ptr::slice_from_raw_parts_mut(
                session.cast::<DecodeSession>(),
                1,
            )));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_profile(code: u32, depth: u8, lossless: u32, _verbose: u32) -> u16 {
    crate::called();
    crate::profile::profile(
        format(code).expect("profile fixture format"),
        depth,
        lossless != 0,
    )
}
#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_level(w: u32, h: u32, num: u32, den: u32, lossless: u32) -> u16 {
    crate::called();
    crate::profile::level(w, h, num, den, lossless != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_alignment_defaults() -> u32 {
    crate::called();
    u32::from(EncoderSessionConfig::default().msb_aligned)
        | (u32::from(DecoderConfig::default().msb_aligned) << 1)
}

/// # Safety
/// sx and sy contain nc initialized values, with nc <=4.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_format(nc: u32, sx: *const u32, sy: *const u32) -> u32 {
    crate::called();
    if nc > 4 {
        return 0;
    }
    // SAFETY: the active sampling entries are initialized for the call.
    unsafe {
        crate::header::format_from_params(
            nc,
            crate::input(sx, nc as usize),
            crate::input(sy, nc as usize),
        )
        .map_or(0, format_code)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_rgb_format(code: u32, cpih: u8) -> u32 {
    crate::called();
    crate::header::rgb_format(format(code).ok(), cpih).map_or(0, format_code)
}

/// # Safety
/// bytes has length initialized bytes. frame_size is writable. layout is NULL
/// or has 13 initialized writable words; all outputs are disjoint from input.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_probe(
    bytes: *const u8,
    length: usize,
    fast: u32,
    proxy: u32,
    frame_size: *mut u32,
    layout: *mut u32,
) -> i32 {
    crate::called();
    let proxy = match proxy {
        0 => crate::ProxyMode::Full,
        1 => crate::ProxyMode::Half,
        2 => crate::ProxyMode::Quarter,
        _ => return status(Error::BadParameter),
    };
    // SAFETY: caller supplies the initialized input and writable output records.
    unsafe {
        match crate::probe_frame(crate::input(bytes, length), fast != 0, proxy) {
            Ok(info) => {
                *frame_size = info.frame_size;
                if !layout.is_null()
                    && let Some(info) = info.layout
                {
                    crate::output(layout, 13).copy_from_slice(&layout_words(info));
                }
                0
            }
            Err(e) => status_at(e),
        }
    }
}
