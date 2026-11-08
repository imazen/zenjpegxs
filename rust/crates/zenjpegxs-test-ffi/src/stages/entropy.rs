use crate::writer::BitWriter;

/// # Safety
/// coeff contains four initialized samples.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_pack_all_planes(coeff: *const u16) -> u64 {
    crate::called();
    let mut bytes = [0; 8];
    // The real group packer writes sign plus all fifteen magnitude planes.
    // SAFETY: the fixture supplies four initialized coefficients.
    crate::pack::test_access::data(
        &mut BitWriter::new(&mut bytes),
        unsafe { crate::input(coeff, 4) },
        &[15],
        0,
        crate::SignHandling::Off,
    );
    u64::from_be_bytes(bytes)
}

/// # Safety
/// top and gcli contain width initialized entries; out has width initialized
/// writable entries. All buffers are disjoint; gtli and t are <=15.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_vpred_cost(
    width: u32,
    top: *const u8,
    gcli: *const u8,
    out: *mut u8,
    gtli: u8,
    t: u8,
) -> u32 {
    crate::called();
    // SAFETY: original fixtures supply initialized, disjoint line buffers.
    unsafe {
        crate::rc::vpred_cost(
            crate::input(top, width as usize),
            crate::input(gcli, width as usize),
            crate::output(out, width as usize),
            gtli,
            t,
        )
    }
}

/// # Safety
/// Line buffers obey xs_rust_vpred_cost; significance has ceil(width/8)
/// initialized writable entries. Cost outputs are initialized and disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_vpred_both(
    sw: u32,
    width: u32,
    mode: u8,
    group: u32,
    top: *const u8,
    gcli: *const u8,
    out: *mut u8,
    sig: *mut u8,
    gtli: u8,
    t: u8,
    reduction: *mut u32,
    cost: *mut u32,
) {
    crate::called();
    assert_eq!(group, 8);
    assert_eq!(sw, width.div_ceil(8));
    // SAFETY: original fixtures supply every allocation and scalar output.
    unsafe {
        let top = crate::input(top, width as usize);
        let gcli = crate::input(gcli, width as usize);
        let out = crate::output(out, width as usize);
        *cost = crate::rc::vpred_cost(top, gcli, out, gtli, t);
        *reduction = crate::rc::vpred_reduction(
            top,
            gcli,
            out,
            crate::output(sig, sw as usize),
            gtli,
            t,
            mode != 0,
        );
    }
}

/// # Safety
/// coeff contains four initialized samples, and 0 <= gtli < gcli <=15.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_pack_word(coeff: *const u16, gcli: u8, gtli: u8) -> u64 {
    crate::called();
    assert!(gtli < gcli && gcli <= 15);
    let mut bytes = [0; 8];
    // SAFETY: the fixture supplies four initialized coefficients.
    crate::pack::test_access::data(
        &mut BitWriter::new(&mut bytes),
        unsafe { crate::input(coeff, 4) },
        &[gcli],
        gtli,
        crate::SignHandling::Full,
    );
    u64::from_be_bytes(bytes) >> (64 - u32::from(gcli - gtli) * 4)
}

/// # Safety
/// gcli contains count initialized values <=15, count<=32 and gtli<=15.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_pack_nonempty(gcli: *const u8, count: u32, gtli: u8) -> u64 {
    crate::called();
    assert!(count <= 32 && gtli <= 15);
    let mut mask = 0;
    // Observe actual packer output length for every group, including empty
    // groups and partial chunks; do not substitute a test-only comparison.
    for (i, &g) in unsafe { crate::input(gcli, count as usize) }
        .iter()
        .enumerate()
    {
        let mut bytes = [0; 8];
        let mut writer = BitWriter::new(&mut bytes);
        crate::pack::test_access::data(&mut writer, &[0; 4], &[g], gtli, crate::SignHandling::Full);
        if writer.offset != 0 || writer.bits_used != 0 {
            mask |= 1u64 << i;
        }
    }
    mask
}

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
