use crate::reader::BitReader;

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_safe_starts(size: u32) -> u32 {
    crate::called();
    assert!(size <= 100);
    let bytes = [0; 100];
    let mut reader = BitReader::new(&bytes[..size as usize]);
    // Count successful uses of the exact bounded word view consumed by the
    // shipping reader, rather than duplicating the C window-count formula.
    (0..=size)
        .filter(|&offset| {
            reader.offset = offset;
            reader.plane_word().is_some()
        })
        .count() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_unpack_planes(acc: u64, gtli: u8) -> u64 {
    crate::called();
    assert!(gtli <= 15);
    let count = (16 - u32::from(gtli)).min(15);
    assert_eq!(acc >> (count * 4), 0);
    let bytes = (acc << (64 - count * 4)).to_be_bytes();
    let mut reader = BitReader::new(&bytes);
    let mut output = [0; 4];
    crate::unpack::unpack_data(
        &mut reader,
        &mut output,
        &[gtli + count as u8],
        gtli,
        true,
        &mut 64,
    )
    .expect("bounded plane fixture");
    u64::from(output[0])
        | (u64::from(output[1]) << 16)
        | (u64::from(output[2]) << 32)
        | (u64::from(output[3]) << 48)
}

/// # Safety
/// Input, initialized coefficients and cursor/budget obey rust-kernels.h and
/// are disjoint. Coefficients are read and updated in place.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_sign(
    mem: *const u8,
    size: u32,
    offset: *mut u32,
    bits: *mut u32,
    dst: *mut u16,
    n: u32,
    leftover: u8,
    budget: *mut i32,
) -> i32 {
    crate::called();
    // SAFETY: the fixture owns the initialized buffers and scalar state.
    unsafe {
        let mut r = BitReader {
            mem: crate::input(mem, size as usize),
            offset: *offset,
            bits_used: *bits,
        };
        let result = crate::unpack::unpack_sign(
            &mut r,
            crate::output(dst, n as usize),
            leftover,
            &mut *budget,
        );
        *offset = r.offset;
        *bits = r.bits_used;
        if result.is_ok() {
            0
        } else {
            0x80003001u32 as i32
        }
    }
}

/// # Safety
/// mem contains 64 initialized bytes; nibble/count select a valid range of
/// 1..15 nibbles within that allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_planes(mem: *const u8, nibble: u32, count: u32) -> u64 {
    crate::called();
    // SAFETY: the original nibble fixture supplies a 64-byte allocation.
    unsafe {
        let mut r = BitReader {
            mem: crate::input(mem, 64),
            offset: nibble / 2,
            bits_used: (nibble % 2) * 4,
        };
        r.planes(count * 4)
    }
}

// Exercise actual active-group selection, including both 32-group chunks. The
// first coefficient emitted identifies the first selected group; no separate
// test-only bit-scan algorithm stands in for the decoder.
#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_first_group(mask: u64) -> u32 {
    crate::called();
    assert_ne!(mask, 0);
    let gcli = core::array::from_fn::<_, 64, _>(|i| ((mask >> i) & 1) as u8);
    let mut coefficients = [0; 256];
    let bytes = [0xff; 32];
    let mut reader = BitReader::new(&bytes);
    crate::unpack::unpack_data(&mut reader, &mut coefficients, &gcli, 0, true, &mut 256)
        .expect("one plane per selected group");
    coefficients
        .iter()
        .position(|&v| v != 0)
        .expect("nonzero mask") as u32
        / 4
}

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_leading_run(value: u32) -> i8 {
    crate::called();
    assert_ne!(value, 0);
    let bytes = (!value).to_be_bytes();
    let mut reader = BitReader::new(&bytes);
    crate::unpack::test_access::unary(&mut reader, &mut 32).expect("terminated unary code") as i8
        + 1
}
