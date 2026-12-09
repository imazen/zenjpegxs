use crate::{reader::BitReader, writer::BitWriter};

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_vlc_bits(delta: i32, prediction: i32, gtli: i32) -> u8 {
    crate::called();
    crate::rc::test_access::vlc(delta, prediction, gtli)
}

/// # Safety
/// Initialized disjoint writer allocation and cursor scalars. The diagnostic
/// print grid includes lengths above the codec's legal 0..=31 range.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_vlc_write(
    mem: *mut u8,
    size: u32,
    offset: *mut u32,
    used: *mut u32,
    mut count: u8,
) {
    crate::called();
    // SAFETY: caller supplies initialized output and exclusive cursor storage.
    unsafe {
        let mut writer = BitWriter {
            mem: crate::output(mem, size as usize),
            offset: *offset,
            bits_used: *used,
        };
        let mut run = writer.run_writer();
        // Keep each real writer operation within its 32-bit contract. This
        // defines long diagnostic codes without C's oversized integer shifts.
        while count > 31 {
            run.put(u64::from(u32::MAX), 32);
            count -= 32;
        }
        run.unary(count);
        run.finish();
        *offset = writer.offset;
        *used = writer.bits_used;
    }
}

/// # Safety
/// mem contains size initialized bytes; cursor scalars are writable and
/// initialized, with used <8. limit is at most 32. Returns -1 on invalid code.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_unary(
    mem: *const u8,
    size: u32,
    offset: *mut u32,
    used: *mut u32,
    limit: u32,
) -> i32 {
    crate::called();
    // SAFETY: caller supplies input/cursor allocations with their declared sizes.
    unsafe {
        let mut reader = BitReader {
            mem: crate::input(mem, size as usize),
            offset: *offset,
            bits_used: *used,
        };
        let result = crate::unpack::test_access::unary(&mut reader, &mut (limit as i32));
        *offset = reader.offset;
        *used = reader.bits_used;
        result.map_or(-1, i32::from)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_prediction_delta(code: i32, prediction: i32, gtli: i32) -> i32 {
    crate::called();
    crate::unpack::test_access::delta(code, prediction, gtli)
}

/// # Safety
/// mem/cursor describe initialized stream data. dst has (y+1)*width writable
/// bytes; current output may be uninitialized. Its previous rows must be
/// initialized only when previous_initialized is nonzero. sig has (y+1)*sw
/// initialized bytes when mode&2. top has max_lines*width initialized bytes
/// only when mode&1 and y==0. Descriptors and allocations are all disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_gcli_decode(
    mem: *const u8,
    size: u32,
    offset: *mut u32,
    used: *mut u32,
    dst: *mut u8,
    width: u32,
    sw: u32,
    sig: *const u8,
    gtli: u8,
    top: *const u8,
    top_gtli: u8,
    y: u32,
    max_lines: u32,
    mode: u8,
    run: u8,
    left: *mut i32,
    previous_initialized: u8,
) -> i32 {
    crate::called();
    // SAFETY: caller supplies the declared initialized portions and writable
    // output rows. Uninitialized output is never borrowed as a Rust reference.
    unsafe {
        let mut reader = BitReader {
            mem: crate::input(mem, size as usize),
            offset: *offset,
            bits_used: *used,
        };
        let gw = width as usize;
        let sw = sw as usize;
        let row = y as usize;
        let mut gcli = vec![0u8; (row + 1) * gw];
        if previous_initialized != 0 && row != 0 && mode & 1 != 0 {
            gcli[..row * gw].copy_from_slice(crate::input(dst, row * gw));
        }
        let mut significance = if mode & 2 != 0 {
            crate::input(sig, (row + 1) * sw).to_vec()
        } else {
            Vec::new()
        };
        let top = if mode & 1 != 0 && y == 0 {
            Some((crate::input(top, max_lines as usize * gw), top_gtli))
        } else {
            None
        };
        let result = crate::unpack::test_access::gcli(
            &mut reader,
            &mut gcli,
            &mut significance,
            gtli,
            top,
            width,
            sw as u32,
            row,
            max_lines as usize,
            mode,
            run != 0,
            &mut *left,
        );
        core::ptr::copy_nonoverlapping(gcli[row * gw..].as_ptr(), dst.add(row * gw), gw);
        *offset = reader.offset;
        *used = reader.bits_used;
        result.map_or_else(
            |e| {
                let (error, _) = e.decompose();
                crate::decoder_error(error)
            },
            |()| 0,
        )
    }
}
