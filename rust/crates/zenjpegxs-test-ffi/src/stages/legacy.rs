//! Layout adapters for upstream's deprecated full-i32 transform tests. The
//! lifting operations are the real product kernels, including full-i32 HF.
use crate::{idwt, kernels};

unsafe fn gather(p: *const i32, w: usize, h: usize, stride: usize) -> Vec<i32> {
    assert!(stride >= w);
    let mut values = vec![0; w * h];
    if w == 0 {
        return values;
    }
    for (y, row) in values.chunks_exact_mut(w).enumerate() {
        // SAFETY: only initialized active pixels are borrowed, never C padding.
        unsafe {
            row.copy_from_slice(crate::input(p.add(y * stride), w));
        }
    }
    values
}
unsafe fn scatter(values: &[i32], p: *mut i32, w: usize, stride: usize) {
    assert!(stride >= w);
    if w == 0 {
        return;
    }
    for (y, row) in values.chunks_exact(w).enumerate() {
        // SAFETY: fixture supplies writable active rows; padding is untouched.
        // No reference to uninitialized destination storage is created.
        unsafe {
            core::ptr::copy_nonoverlapping(row.as_ptr(), p.add(y * stride), w);
        }
    }
}

fn inverse(lf: &[i32], hf: &[i32], out: &mut [i32], width: usize, height: usize) {
    if height == 1 {
        out.copy_from_slice(lf);
        return;
    }
    for row in 0..height.div_ceil(2) {
        let at = 2 * row * width;
        let previous = if row > 0 {
            &hf[(row - 1) * width..row * width]
        } else {
            &[]
        };
        let next = if row < height / 2 {
            &hf[row * width..(row + 1) * width]
        } else {
            &[]
        };
        idwt::vertical(
            &lf[row * width..(row + 1) * width],
            previous,
            next,
            out,
            &[
                at.wrapping_sub(2 * width),
                at.wrapping_sub(width),
                at,
                at + width,
            ],
            width,
            row == 0,
            row + 1 == height.div_ceil(2),
            height as u32,
        );
    }
}

/// # Safety
/// Active source pixels are initialized; row capacities match the strides.
/// Output active rows are writable and LF/HF output allocations are disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_legacy_dwt_v(
    lf: *mut i32,
    hf: *mut i32,
    src: *const i32,
    w: u32,
    h: u32,
    ls: u32,
    hs: u32,
    stride: u32,
) -> i32 {
    crate::called();
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 {
        return 0;
    }
    // SAFETY: gather/scatter borrow only active pixels under the stated contract.
    unsafe {
        let src = gather(src, w, h, stride as usize);
        let mut low = vec![0; w * h.div_ceil(2)];
        let mut high = vec![0; w * (h / 2)];
        for (i, dst) in high.chunks_exact_mut(w).enumerate() {
            let even = &src[2 * i * w..(2 * i + 1) * w];
            let odd = &src[(2 * i + 1) * w..(2 * i + 2) * w];
            if 2 * i + 2 == h {
                kernels::enc_sub(dst, odd, even);
            } else {
                kernels::enc_pred(dst, odd, even, &src[(2 * i + 2) * w..(2 * i + 3) * w]);
            }
        }
        for (i, dst) in low.chunks_exact_mut(w).enumerate() {
            let even = &src[2 * i * w..(2 * i + 1) * w];
            if h == 1 {
                dst.copy_from_slice(even);
            } else if i == 0 {
                kernels::enc_upd1(dst, even, &high[..w]);
            } else if i == h / 2 {
                kernels::enc_upd1(dst, even, &high[(i - 1) * w..i * w]);
            } else {
                kernels::enc_upd2(
                    dst,
                    even,
                    &high[(i - 1) * w..i * w],
                    &high[i * w..(i + 1) * w],
                );
            }
        }
        scatter(&low, lf, w, ls as usize);
        scatter(&high, hf, w, hs as usize);
    }
    0
}

/// # Safety
/// Same active-row contract as xs_rust_legacy_dwt_v; horizontal bands have
/// ceil(width/2) and floor(width/2) samples per row, respectively.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_legacy_dwt_h(
    lf: *mut i32,
    hf: *mut i32,
    src: *const i32,
    w: u32,
    h: u32,
    ls: u32,
    hs: u32,
    stride: u32,
) -> i32 {
    crate::called();
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 {
        return 0;
    }
    // SAFETY: gather/scatter handle valid active rows without reading padding.
    unsafe {
        let src = gather(src, w, h, stride as usize);
        let mut low = vec![0; w.div_ceil(2) * h];
        let mut high = vec![0; (w / 2) * h];
        for y in 0..h {
            if w == 1 {
                low[y] = src[y];
                continue;
            }
            kernels::dwt_h(
                &mut low[y * w.div_ceil(2)..(y + 1) * w.div_ceil(2)],
                &mut high[y * (w / 2)..(y + 1) * (w / 2)],
                &src[y * w..(y + 1) * w],
                w,
            );
        }
        scatter(&low, lf, w.div_ceil(2), ls as usize);
        scatter(&high, hf, w / 2, hs as usize);
    }
    0
}

/// # Safety
/// Active LF/HF rows are initialized. Destination active rows are writable;
/// padding and initially uninitialized output storage are never read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_legacy_idwt_v(
    lf: *const i32,
    hf: *const i32,
    dst: *mut i32,
    w: u32,
    h: u32,
    ls: u32,
    hs: u32,
    stride: u32,
) {
    crate::called();
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 {
        return;
    }
    // SAFETY: only active row extents are read/written.
    unsafe {
        let low = gather(lf, w, h.div_ceil(2), ls as usize);
        let high = gather(hf, w, h / 2, hs as usize);
        let mut out = vec![0; w * h];
        inverse(&low, &high, &mut out, w, h);
        scatter(&out, dst, w, stride as usize);
    }
}

/// # Safety
/// Same active-row contract as xs_rust_legacy_idwt_v, with horizontal bands.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_legacy_idwt_h(
    lf: *const i32,
    hf: *const i32,
    dst: *mut i32,
    w: u32,
    h: u32,
    ls: u32,
    hs: u32,
    stride: u32,
) {
    crate::called();
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 {
        return;
    }
    // SAFETY: only initialized input pixels and writable output pixels are used.
    unsafe {
        let low = gather(lf, w.div_ceil(2), h, ls as usize);
        let high = gather(hf, w / 2, h, hs as usize);
        let mut out = vec![0; w * h];
        for y in 0..h {
            inverse(
                &low[y * w.div_ceil(2)..(y + 1) * w.div_ceil(2)],
                &high[y * (w / 2)..(y + 1) * (w / 2)],
                &mut out[y * w..(y + 1) * w],
                1,
                w,
            );
        }
        scatter(&out, dst, w, stride as usize);
    }
}
