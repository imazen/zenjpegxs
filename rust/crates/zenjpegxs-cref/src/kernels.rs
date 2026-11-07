//! Slice-checked wrappers around actual scalar C exports; no transcribed oracle arithmetic.
unsafe extern "C" {
    fn xs_unpack_groups(
        input: *const u8,
        input_len: usize,
        out: *mut u16,
        width: u32,
        gcli: *const u8,
        gtli: u8,
        signs: u8,
        start: u32,
        left: *mut i32,
        used: *mut u32,
        leftover: *mut u8,
    ) -> i32;
    fn dwt_horizontal_line_c(lf: *mut i32, hf: *mut i32, input: *const i32, len: u32);
    fn idwt_horizontal_line_lf16_hf16_c(
        lf: *const u16,
        hf: *const u16,
        out: *mut i32,
        len: u32,
        shift: u8,
    );
    fn idwt_horizontal_line_lf32_hf16_c(
        lf: *const i32,
        hf: *const u16,
        out: *mut i32,
        len: u32,
        shift: u8,
    );
    fn image_shift_c(out: *mut u16, input: *const i32, len: u32, shift: i32, offset: i32);
    fn inv_sign_c(data: *mut u16, len: u32);
    fn forward_rct_line(a: *mut i32, b: *mut i32, c: *mut i32, len: u32);
    fn inverse_rct_c(p: *const *mut i32, w: i32, h: i32);
    fn quantization_c(data: *mut u16, len: u32, gcli: *const u8, group: u32, gtli: u8, kind: i32);
    fn dequant_c(data: *mut u16, len: u32, gcli: *const u8, group: u32, gtli: u8, kind: i32);
    fn xs_vertical(
        out: *mut i32,
        lf: *const i32,
        hf0: *const i32,
        hf1: *const i32,
        n: u32,
        first: i32,
        last: i32,
        height: i32,
    );
}
/// Direct scalar-C coefficient group reader with a fully padded source window.
pub fn unpack_groups(
    input: &[u8],
    width: usize,
    gcli: &[u8],
    gtli: u8,
    signs: bool,
    start: u32,
    mut budget: i32,
) -> (i32, Vec<u16>, u32, i32, u8) {
    assert!(width <= u32::MAX as usize && input.len() <= u32::MAX as usize);
    assert!(gcli.len() >= width.div_ceil(4) && input.len() > width.div_ceil(4) * 8);
    assert!(gtli <= 15 && (start == 0 || start == 4) && budget >= 0);
    let mut out = vec![0xa55a; width];
    let (mut used, mut leftover) = (0, 0);
    // SAFETY: each group reads at most sixteen nibbles including signs, even
    // for corrupt GCLI bytes. The asserted padding covers all of those reads.
    // Output/group extents and all shifts are bounded; input remains read-only.
    let error = unsafe {
        xs_unpack_groups(
            input.as_ptr(),
            input.len(),
            out.as_mut_ptr(),
            width as u32,
            gcli.as_ptr(),
            gtli,
            signs as u8,
            start,
            &mut budget,
            &mut used,
            &mut leftover,
        )
    };
    (error, out, used, budget, leftover)
}
pub fn dwt(input: &[i32]) -> (Vec<i32>, Vec<i32>) {
    assert!(input.len() >= 2 && input.len() <= u32::MAX as usize);
    let mut lf = vec![0; input.len().div_ceil(2)];
    let mut hf = vec![0; input.len() / 2];
    // SAFETY: output lengths match 5/3 decomposition; input remains live and disjoint.
    unsafe {
        dwt_horizontal_line_c(
            lf.as_mut_ptr(),
            hf.as_mut_ptr(),
            input.as_ptr(),
            input.len() as u32,
        )
    };
    (lf, hf)
}
pub fn idwt16(lf: &[u16], hf: &[u16], len: usize, shift: u8) -> Vec<i32> {
    assert!(
        len >= 2
            && len <= u32::MAX as usize
            && lf.len() >= len.div_ceil(2)
            && hf.len() >= len / 2
            && shift <= 8
    );
    let mut out = vec![0; len];
    // SAFETY: checked coefficient and output extents, bounded shift, no aliases.
    unsafe {
        idwt_horizontal_line_lf16_hf16_c(
            lf.as_ptr(),
            hf.as_ptr(),
            out.as_mut_ptr(),
            len as u32,
            shift,
        )
    };
    out
}
pub fn idwt32(lf: &[i32], hf: &[u16], len: usize, shift: u8) -> Vec<i32> {
    assert!(
        len >= 2
            && len <= u32::MAX as usize
            && lf.len() >= len.div_ceil(2)
            && hf.len() >= len / 2
            && shift <= 8
    );
    let mut out = vec![0; len];
    // SAFETY: checked coefficient and output extents, bounded shift, no aliases.
    unsafe {
        idwt_horizontal_line_lf32_hf16_c(
            lf.as_ptr(),
            hf.as_ptr(),
            out.as_mut_ptr(),
            len as u32,
            shift,
        )
    };
    out
}
pub fn image_shift(input: &[i32], shift: u8) -> Vec<u16> {
    assert!(shift <= 8 && input.len() <= u32::MAX as usize);
    let mut out = vec![0; input.len()];
    // SAFETY: equal-length disjoint buffers and shift within the C kernel's domain.
    unsafe {
        image_shift_c(
            out.as_mut_ptr(),
            input.as_ptr(),
            input.len() as u32,
            shift as i32,
            if shift == 0 { 0 } else { 1 << (shift - 1) },
        )
    };
    out
}
pub fn inv_sign(data: &mut [u16]) {
    assert!(data.len() <= u32::MAX as usize);
    // SAFETY: the C kernel writes exactly the supplied element count in place.
    unsafe { inv_sign_c(data.as_mut_ptr(), data.len() as u32) }
}
pub fn rct(planes: &mut [Vec<i32>; 3], forward: bool) {
    let n = planes[0].len();
    assert!(n <= i32::MAX as usize && planes.iter().all(|p| p.len() == n));
    let p = planes.each_mut().map(|p| p.as_mut_ptr());
    // SAFETY: three independently allocated equal-size planes, no pointer retained by C.
    unsafe {
        if forward {
            forward_rct_line(p[0], p[1], p[2], n as u32)
        } else {
            inverse_rct_c(p.as_ptr(), n as i32, 1)
        }
    }
}
pub fn quant(data: &mut [u16], gcli: &[u8], gtli: u8, uniform: bool, inverse: bool) {
    assert!(
        gtli <= 15
            && gcli.len() >= data.len().div_ceil(4)
            && gcli.iter().all(|&g| g <= 15)
            && data.len() <= u32::MAX as usize
    );
    // SAFETY: checked group extent and legal shifts; GCLI is read only by both C functions.
    unsafe {
        if inverse {
            dequant_c(
                data.as_mut_ptr(),
                data.len() as u32,
                gcli.as_ptr(),
                4,
                gtli,
                uniform as i32,
            )
        } else {
            quantization_c(
                data.as_mut_ptr(),
                data.len() as u32,
                gcli.as_ptr(),
                4,
                gtli,
                uniform as i32,
            )
        }
    }
}
/// Scalar C deadzone inverse quantizer, including all signed GCLI byte values.
/// Unlike the uniform quantizer, this routine never shifts by a GCLI value.
pub fn dequant_deadzone(data: &mut [u16], gcli: &[u8], gtli: u8) {
    assert!(gtli <= 15 && gcli.len() >= data.len().div_ceil(4) && data.len() <= u32::MAX as usize);
    // SAFETY: group/output extents and the GTLI shift are bounded. All GCLI byte
    // values are defined for this C path: it casts to int8_t before comparison.
    unsafe {
        dequant_c(
            data.as_mut_ptr(),
            data.len() as u32,
            gcli.as_ptr(),
            4,
            gtli,
            0,
        )
    }
}
pub fn vertical(
    lf: &[i32],
    hf0: &[i32],
    hf1: &[i32],
    out: &mut [i32],
    first: bool,
    last: bool,
    height: u32,
) {
    let n = lf.len();
    assert!(hf0.len() >= n && hf1.len() >= n && out.len() == 4 * n && n <= u32::MAX as usize);
    // SAFETY: the bridge creates four disjoint rows within the checked output allocation.
    unsafe {
        xs_vertical(
            out.as_mut_ptr(),
            lf.as_ptr(),
            hf0.as_ptr(),
            hf1.as_ptr(),
            n as u32,
            first as i32,
            last as i32,
            height as i32,
        )
    }
}

unsafe extern "C" {
    fn linear_input_scaling_line_8bit_c(
        src: *const u8,
        dst: *mut i32,
        n: u32,
        shift: u8,
        offset: i32,
    );
    fn linear_input_scaling_line_16bit_c(
        src: *const u16,
        dst: *mut i32,
        n: u32,
        shift: u8,
        offset: i32,
        depth: u8,
    );
    fn linear_input_scaling_line_16bit_msb_c(
        src: *const u16,
        dst: *mut i32,
        n: u32,
        shift: u8,
        offset: i32,
        depth: u8,
    );
    fn linear_output_scaling_8bit_line_c(
        src: *const i32,
        bw: u32,
        depth: u32,
        out: *mut u8,
        n: u32,
    );
    fn linear_output_scaling_16bit_line_c(
        src: *const i32,
        bw: u32,
        depth: u32,
        out: *mut u16,
        n: u32,
    );
    fn linear_output_scaling_16bit_line_msb_c(
        src: *const i32,
        bw: u32,
        depth: u32,
        out: *mut u16,
        n: u32,
    );
    fn transform_vertical_loop_lf_hf_line_x_prev_c(
        n: u32,
        lf: *mut i32,
        hf: *mut i32,
        p6: *const i32,
        p5: *const i32,
        p4: *const i32,
        p3: *const i32,
        p2: *const i32,
    );
}
pub fn scale_in8(src: &[u8], bw: u8) -> Vec<i32> {
    assert!((8..=20).contains(&bw) && src.len() <= u32::MAX as usize);
    let mut out = vec![0; src.len()];
    // SAFETY: equal-size disjoint buffers and validated shift.
    unsafe {
        linear_input_scaling_line_8bit_c(
            src.as_ptr(),
            out.as_mut_ptr(),
            src.len() as u32,
            bw - 8,
            1 << (bw - 1),
        )
    };
    out
}
pub fn scale_in16(src: &[u16], depth: u8, bw: u8, msb: bool) -> Vec<i32> {
    assert!(
        (9..=16).contains(&depth)
            && bw >= depth
            && bw <= 20
            && (!msb || bw >= 16)
            && src.len() <= u32::MAX as usize
    );
    let mut out = vec![0; src.len()];
    // SAFETY: equal-size disjoint buffers and validated shift/domain.
    unsafe {
        if msb {
            linear_input_scaling_line_16bit_msb_c(
                src.as_ptr(),
                out.as_mut_ptr(),
                src.len() as u32,
                bw - 16,
                1 << (bw - 1),
                depth,
            )
        } else {
            linear_input_scaling_line_16bit_c(
                src.as_ptr(),
                out.as_mut_ptr(),
                src.len() as u32,
                bw - depth,
                1 << (bw - 1),
                depth,
            )
        }
    };
    out
}
pub fn scale_out8(src: &[i32], bw: u8) -> Vec<u8> {
    assert!((8..=20).contains(&bw) && src.len() <= u32::MAX as usize);
    let mut out = vec![0; src.len()];
    // SAFETY: equal-size disjoint buffers and validated output precision.
    unsafe {
        linear_output_scaling_8bit_line_c(
            src.as_ptr(),
            bw as u32,
            8,
            out.as_mut_ptr(),
            src.len() as u32,
        )
    };
    out
}
pub fn scale_out16(src: &[i32], depth: u8, bw: u8, msb: bool) -> Vec<u16> {
    assert!((9..=16).contains(&depth) && bw >= depth && bw <= 20 && src.len() <= u32::MAX as usize);
    let mut out = vec![0; src.len()];
    // SAFETY: equal-size disjoint buffers and validated output precision.
    unsafe {
        if msb {
            linear_output_scaling_16bit_line_msb_c(
                src.as_ptr(),
                bw as u32,
                depth as u32,
                out.as_mut_ptr(),
                src.len() as u32,
            )
        } else {
            linear_output_scaling_16bit_line_c(
                src.as_ptr(),
                bw as u32,
                depth as u32,
                out.as_mut_ptr(),
                src.len() as u32,
            )
        }
    };
    out
}
pub fn enc_prev(p: [&[i32]; 5]) -> (Vec<i32>, Vec<i32>) {
    let n = p[0].len();
    assert!(p.iter().all(|p| p.len() == n) && n <= u32::MAX as usize);
    let mut lf = vec![0; n];
    let mut hf = vec![0; n];
    // SAFETY: each input covers n elements; outputs are independent allocations of that length.
    unsafe {
        transform_vertical_loop_lf_hf_line_x_prev_c(
            n as u32,
            lf.as_mut_ptr(),
            hf.as_mut_ptr(),
            p[0].as_ptr(),
            p[1].as_ptr(),
            p[2].as_ptr(),
            p[3].as_ptr(),
            p[4].as_ptr(),
        )
    };
    (lf, hf)
}

unsafe extern "C" {
    fn transform_vertical_loop_hf_line_0_c(n: u32, out: *mut i32, a: *const i32, b: *const i32);
    fn transform_vertical_loop_lf_line_0_c(n: u32, out: *mut i32, hf: *const i32, lf: *const i32);
    fn transform_vertical_loop_lf_hf_line_0_c(
        n: u32,
        lf: *mut i32,
        hf: *mut i32,
        a: *const i32,
        b: *const i32,
        c: *const i32,
    );
    fn transform_vertical_loop_lf_hf_hf_line_x_c(
        n: u32,
        lf: *mut i32,
        hf: *mut i32,
        prev: *const i32,
        a: *const i32,
        b: *const i32,
        c: *const i32,
    );
}
pub fn enc_pair(
    a: &[i32],
    b: &[i32],
    c: &[i32],
    prev: &[i32],
    first: bool,
    height2: bool,
) -> (Vec<i32>, Vec<i32>) {
    let n = a.len();
    assert!(n <= u32::MAX as usize && [b, c, prev].iter().all(|p| p.len() >= n));
    let mut lf = vec![0; n];
    let mut hf = vec![0; n];
    // SAFETY: all rows have checked extents and no output aliases any input.
    unsafe {
        if first && height2 {
            transform_vertical_loop_hf_line_0_c(n as u32, hf.as_mut_ptr(), a.as_ptr(), b.as_ptr());
            transform_vertical_loop_lf_line_0_c(n as u32, lf.as_mut_ptr(), hf.as_ptr(), a.as_ptr());
        } else if first {
            transform_vertical_loop_lf_hf_line_0_c(
                n as u32,
                lf.as_mut_ptr(),
                hf.as_mut_ptr(),
                a.as_ptr(),
                b.as_ptr(),
                c.as_ptr(),
            );
        } else {
            transform_vertical_loop_lf_hf_hf_line_x_c(
                n as u32,
                lf.as_mut_ptr(),
                hf.as_mut_ptr(),
                prev.as_ptr(),
                a.as_ptr(),
                b.as_ptr(),
                c.as_ptr(),
            );
        }
    }
    (lf, hf)
}
