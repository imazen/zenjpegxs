/// # Safety
/// coeff has width initialized u16s, dst has ceil(width/4) writable initialized
/// bytes. Buffers are disjoint; group must be four.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_gcli(dst: *mut u8, coeff: *const u16, group: u32, width: u32) {
    crate::called();
    assert_eq!(group, 4);
    // SAFETY: the fixture provides disjoint arrays of the documented sizes.
    unsafe {
        crate::dwt::count_gcli(
            crate::input(coeff, width as usize),
            crate::output(dst, width.div_ceil(4) as usize),
        );
    }
}

/// # Safety
/// coeff has groups*4 initialized u16s; dst has groups initialized bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_gcli_groups(groups: u32, coeff: *const u16, dst: *mut u8) {
    // SAFETY: the caller supplies precisely this whole-group layout.
    unsafe {
        xs_rust_gcli(dst, coeff, 4, groups * 4);
    }
}

/// # Safety
/// gcli has width initialized bytes; dst has ceil(width/8) initialized bytes.
/// The two arrays are disjoint and group must be eight.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_significance(
    dst: *mut u8,
    gcli: *const u8,
    group: u32,
    width: u32,
) {
    crate::called();
    assert_eq!(group, 8);
    // SAFETY: disjoint buffers have their declared element counts.
    unsafe {
        crate::dwt::significance_max(
            crate::input(gcli, width as usize),
            crate::output(dst, width.div_ceil(8) as usize),
        );
    }
}

/// # Safety
/// gcli contains width initialized values in 0..16; hist has 16 writable
/// initialized u16s. Buffers are disjoint and width <= u16::MAX.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_histogram(gcli: *const u8, width: u32, hist: *mut u16) {
    crate::called();
    assert!(width <= u16::MAX as u32);
    // SAFETY: caller supplies valid bounded values and disjoint arrays.
    unsafe {
        let counts = crate::rc::gcli_histogram(crate::input(gcli, width as usize));
        crate::output(hist, 16).copy_from_slice(&counts.map(|v| v as u16));
    }
}
