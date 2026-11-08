use crate::writer::BitWriter;

/// # Safety
/// mem/cursor obey the group writer contract; coeff has four initialized u16s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_pack_single(
    mem: *mut u8,
    size: u32,
    offset: *mut u32,
    used: *mut u32,
    coeff: *const u16,
    gcli: u8,
    gtli: u8,
) {
    crate::called();
    // SAFETY: all buffers and scalar cursor outputs obey the header contract.
    unsafe {
        let mut writer = BitWriter {
            mem: crate::output(mem, size as usize),
            offset: *offset,
            bits_used: *used,
        };
        crate::pack::test_access::single_group(&mut writer, crate::input(coeff, 4), gcli, gtli);
        *offset = writer.offset;
        *used = writer.bits_used;
    }
}

/// # Safety
/// mem has size initialized writable bytes. offset and used are distinct
/// initialized scalars. coeff has groups*4 initialized u16s; gcli has groups
/// initialized values <=15. All buffers are disjoint. used is 0 or 4.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_pack_groups(
    mem: *mut u8,
    size: u32,
    offset: *mut u32,
    used: *mut u32,
    coeff: *const u16,
    gcli: *const u8,
    groups: u32,
    gtli: u8,
    separate_signs: u8,
) {
    crate::called();
    // SAFETY: the initialized buffers and cursor obey the documented layout.
    unsafe {
        let mut writer = BitWriter {
            mem: crate::output(mem, size as usize),
            offset: *offset,
            bits_used: *used,
        };
        crate::pack::test_access::data(
            &mut writer,
            crate::input(coeff, groups as usize * 4),
            crate::input(gcli, groups as usize),
            gtli,
            if separate_signs == 0 {
                crate::SignHandling::Off
            } else {
                crate::SignHandling::Full
            },
        );
        *offset = writer.offset;
        *used = writer.bits_used;
    }
}

/// # Safety
/// Buffers/cursor are disjoint and initialized; lengths has count u32s, values
/// has count u64s. kind=0: 1..32 significant bits per entry; kind=1: single
/// nibbles; kind=2/3: 1..16 nibbles per entry; kind=4: unary counts 0..32.
/// Only low significant bits are set.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_accumulate(
    mem: *mut u8,
    size: u32,
    offset: *mut u32,
    used: *mut u32,
    values: *const u64,
    lengths: *const u32,
    count: u32,
    kind: u32,
) {
    crate::called();
    // SAFETY: caller owns the initialized buffers and their declared sizes.
    unsafe {
        let mut writer = BitWriter {
            mem: crate::output(mem, size as usize),
            offset: *offset,
            bits_used: *used,
        };
        let values = crate::input(values, count as usize);
        let lengths = crate::input(lengths, count as usize);
        if kind == 0 || kind == 4 {
            let mut run = writer.run_writer();
            for (&v, &n) in values.iter().zip(lengths) {
                if kind == 4 {
                    run.unary(v as u8);
                } else {
                    run.put(v, n);
                }
            }
            run.finish();
        } else {
            let mut nibbles = writer.nibble_writer();
            for (&v, &n) in values.iter().zip(lengths) {
                // Rust uses its actual single-nibble writer for C's batched
                // interface. This is transport expansion, not a new algorithm.
                for i in (0..n).rev() {
                    nibbles.put(((v >> (i * 4)) & 15) as u32);
                }
            }
            nibbles.finish();
        }
        *offset = writer.offset;
        *used = writer.bits_used;
    }
}
