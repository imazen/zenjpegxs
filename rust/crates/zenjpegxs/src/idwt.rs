//! Idwt.c and DwtDecoder.c. Precinct lifting, including slice-boundary recalc.
use crate::{
    kernels::{self, Lf},
    pi::Component,
};
pub(crate) type Bands<'a> = [&'a [u16]; 10];

#[inline(always)]
fn band_nz(mask: u64, band: usize, line: usize) -> bool {
    mask & (1u64 << (4 * band + line)) != 0
}

#[inline(always)]
fn horizontal_any(lf: Lf<'_>, hf: &[u16], active: bool, out: &mut [i32], len: usize, shift: u32) {
    if active {
        kernels::idwt_h(lf, hf, out, len, shift);
    } else {
        kernels::idwt_h_zero(lf, out, len, shift);
    }
}

fn h0(
    comp: &Component,
    input: &Bands<'_>,
    h: usize,
    out: &mut [i32],
    tmp: &mut [i32],
    shift: u32,
    nz: u64,
) {
    if h == 0 {
        for (d, &s) in out.iter_mut().zip(input[0]) {
            *d = (s as i16 as i32).wrapping_shl(shift);
        }
        return;
    }
    let mut len = (comp.bands[0].width + comp.bands[1].width) as usize;
    if h % 2 == 1 {
        horizontal_any(
            Lf::S16(input[0]),
            input[1],
            band_nz(nz, 1, 0),
            out,
            len,
            shift,
        );
    } else {
        horizontal_any(
            Lf::S16(input[0]),
            input[1],
            band_nz(nz, 1, 0),
            tmp,
            len,
            shift,
        );
    }
    for b in 2..=h {
        len += comp.bands[b].width as usize;
        if (h - b).is_multiple_of(2) {
            horizontal_any(Lf::S32(tmp), input[b], band_nz(nz, b, 0), out, len, shift);
        } else {
            horizontal_any(Lf::S32(out), input[b], band_nz(nz, b, 0), tmp, len, shift);
        }
    }
}
fn horizontal16(
    input: &Bands<'_>,
    a: usize,
    row: usize,
    comp: &Component,
    out: &mut [i32],
    w: usize,
    shift: u32,
    active: bool,
) {
    let oa = row * comp.bands[a].width as usize;
    let ob = row * comp.bands[a + 1].width as usize;
    horizontal_any(
        Lf::S16(&input[a][oa..]),
        &input[a + 1][ob..],
        active,
        out,
        w,
        shift,
    );
}
// Indices that precede the frame are sentinels, used only in branches that never dereference them.
pub(crate) fn vertical(
    lf: &[i32],
    hf0: &[i32],
    hf1: &[i32],
    out: &mut [i32],
    offsets: &[usize],
    w: usize,
    first: bool,
    last: bool,
    height: u32,
) {
    if height == 2 || first {
        kernels::dec_even_edge(&mut out[offsets[2]..offsets[2] + w], lf, hf1);
    } else if last && height % 2 == 1 {
        kernels::dec_even_edge(&mut out[offsets[2]..offsets[2] + w], lf, hf0);
    } else {
        kernels::dec_even(&mut out[offsets[2]..offsets[2] + w], lf, hf0, hf1);
    }
    if height == 2 {
        let [dst, even] = out
            .get_disjoint_mut([offsets[3]..offsets[3] + w, offsets[2]..offsets[2] + w])
            .expect("IDWT distinct height-two rows");
        kernels::dec_add(dst, hf1, even);
    } else if !first {
        let [dst, prev, even] = out
            .get_disjoint_mut([
                offsets[1]..offsets[1] + w,
                offsets[0]..offsets[0] + w,
                offsets[2]..offsets[2] + w,
            ])
            .expect("IDWT distinct odd rows");
        kernels::dec_odd(dst, hf0, prev, even);
        if last && height.is_multiple_of(2) {
            let [dst, even] = out
                .get_disjoint_mut([offsets[3]..offsets[3] + w, offsets[2]..offsets[2] + w])
                .expect("IDWT distinct last rows");
            kernels::dec_add(dst, hf1, even);
        }
    }
}
pub(crate) fn vertical_zero(lf: &[i32], out: &mut [i32], offsets: &[usize], w: usize) {
    out[offsets[2]..offsets[2] + w].copy_from_slice(&lf[..w]);
    let [dst, prev, even] = out
        .get_disjoint_mut([
            offsets[1]..offsets[1] + w,
            offsets[0]..offsets[0] + w,
            offsets[2]..offsets[2] + w,
        ])
        .expect("IDWT distinct zero-HF rows");
    kernels::dec_avg(dst, prev, even);
}

pub(crate) fn vertical_recalc(
    lf: &[i32],
    hf0: &[i32],
    hf1: &[i32],
    out: &mut [i32],
    offset: usize,
    w: usize,
    idx: usize,
) {
    if idx > 1 {
        kernels::dec_even(&mut out[offset..offset + w], lf, hf0, hf1);
    } else {
        kernels::dec_even_edge(&mut out[offset..offset + w], lf, hf1);
    }
}

fn v1(
    comp: &Component,
    input: &Bands<'_>,
    out: &mut [i32],
    offsets: &[usize],
    idx: usize,
    tmp: &mut [i32],
    num: usize,
    h: usize,
    w: usize,
    shift: u32,
    nz_cur: u64,
    nz_prev: u64,
) {
    let (hf, lf) = tmp.split_at_mut(2 * w);
    let (first, second) = hf.split_at_mut(w);
    let (hf0, hf1) = if idx.is_multiple_of(2) {
        (first, second)
    } else {
        (second, first)
    };
    h0(comp, input, h, lf, hf1, shift, nz_cur);
    let height = comp.bands[0].height + comp.bands[h + 1].height;
    let first = idx == 0;
    let last = idx == num - 1;
    let need_hf1 = !(height % 2 == 1 && last);
    let hf0_active = first || band_nz(nz_prev, h + 1, 0) || band_nz(nz_prev, h + 2, 0);
    let hf1_active = band_nz(nz_cur, h + 1, 0) || band_nz(nz_cur, h + 2, 0);
    if need_hf1 && hf1_active {
        horizontal16(
            input,
            h + 1,
            0,
            comp,
            hf1,
            w,
            shift,
            band_nz(nz_cur, h + 2, 0),
        );
    }
    if !first && !last && height != 2 && !hf0_active && !hf1_active {
        vertical_zero(lf, out, offsets, w);
    } else {
        if !first && height != 2 && !hf0_active {
            hf0[..w].fill(0);
        }
        if need_hf1 && !hf1_active {
            hf1[..w].fill(0);
        }
        vertical(lf, hf0, hf1, out, offsets, w, first, last, height);
    }
}
fn v1_recalc(
    comp: &Component,
    prev2: &Bands<'_>,
    prev1: &Bands<'_>,
    out: &mut [i32],
    offset: usize,
    idx: usize,
    tmp: &mut [i32],
    h: usize,
    w: usize,
    shift: u32,
    nz_prev2: u64,
    nz_prev1: u64,
) {
    let (hf, lf) = tmp.split_at_mut(2 * w);
    // h0's scratch aliases the second HF line regardless of index in C.
    h0(comp, prev1, h, lf, &mut hf[w..], shift, nz_prev1);
    let (a, b) = hf.split_at_mut(w);
    let (hf0, hf1) = if idx.is_multiple_of(2) {
        (b, a)
    } else {
        (a, b)
    };
    let hf0_active = idx > 1 && (band_nz(nz_prev2, h + 1, 0) || band_nz(nz_prev2, h + 2, 0));
    let hf1_active = band_nz(nz_prev1, h + 1, 0) || band_nz(nz_prev1, h + 2, 0);
    if !hf0_active && !hf1_active {
        out[offset..offset + w].copy_from_slice(&lf[..w]);
        return;
    }
    if idx > 1 {
        if hf0_active {
            horizontal16(
                prev2,
                h + 1,
                0,
                comp,
                hf0,
                w,
                shift,
                band_nz(nz_prev2, h + 2, 0),
            );
        } else {
            hf0[..w].fill(0);
        }
    }
    if hf1_active {
        horizontal16(
            prev1,
            h + 1,
            0,
            comp,
            hf1,
            w,
            shift,
            band_nz(nz_prev1, h + 2, 0),
        );
    } else {
        hf1[..w].fill(0);
    }
    vertical_recalc(lf, hf0, hf1, out, offset, w, idx);
}
fn v2(
    comp: &Component,
    input: &Bands<'_>,
    prev: &Bands<'_>,
    out: &mut [i32],
    offsets: &[usize],
    idx: usize,
    tmp: &mut [i32],
    num: usize,
    h: usize,
    shift: u32,
    nz_cur: u64,
    nz_prev: u64,
) {
    let w = comp.width as usize;
    let half = w.div_ceil(2);
    let n = comp.bands_num as usize;
    let (stage1, rest) = tmp.split_at_mut(3 * half);
    let (middle, stage3) = rest.split_at_mut(4 * half);
    let mid: [usize; 4] = core::array::from_fn(|i| ((2 * idx + i) % 4) * half);
    v1(
        comp, input, middle, &mid, idx, stage1, num, h, half, shift, nz_cur, nz_prev,
    );
    let (lf, hf) = stage3.split_at_mut(w);
    if comp.height <= 4 || idx == 0 {
        horizontal_any(
            Lf::S32(&middle[mid[2]..]),
            input[n - 3],
            band_nz(nz_cur, n - 3, 0),
            lf,
            w,
            shift,
        );
        if band_nz(nz_cur, n - 2, 0) || band_nz(nz_cur, n - 1, 0) {
            horizontal16(
                input,
                n - 2,
                0,
                comp,
                &mut hf[..w],
                w,
                shift,
                band_nz(nz_cur, n - 1, 0),
            );
        } else {
            hf[..w].fill(0);
        }
        if comp.height >= 4 && (band_nz(nz_cur, n - 2, 1) || band_nz(nz_cur, n - 1, 1)) {
            horizontal16(
                input,
                n - 2,
                1,
                comp,
                &mut hf[w..],
                w,
                shift,
                band_nz(nz_cur, n - 1, 1),
            );
        } else if comp.height <= 4 {
            hf[w..].fill(0);
        }
        vertical(
            lf,
            &[],
            &hf[..w],
            out,
            &offsets[2..],
            w,
            true,
            false,
            comp.height,
        );
        if comp.height <= 4 {
            horizontal_any(
                Lf::S32(&middle[mid[3]..]),
                &input[n - 3][comp.bands[n - 3].width as usize..],
                band_nz(nz_cur, n - 3, 1),
                lf,
                w,
                shift,
            );
            vertical(
                lf,
                &hf[..w],
                &hf[w..],
                out,
                &offsets[4..],
                w,
                false,
                true,
                comp.height,
            );
        }
        return;
    }
    let last = idx == num - 1;
    if last {
        if !(band_nz(nz_prev, n - 2, 0) || band_nz(nz_prev, n - 1, 0)) {
            hf[..w].fill(0);
        }
        if !(band_nz(nz_prev, n - 2, 1) || band_nz(nz_prev, n - 1, 1)) {
            hf[w..].fill(0);
        }
    }
    let early = comp.height % 4 == 1 || comp.height % 4 == 2;
    for i in 0..2 {
        let high = if i == 0 {
            &prev[n - 3][comp.bands[n - 3].width as usize..]
        } else {
            input[n - 3]
        };
        horizontal_any(
            Lf::S32(&middle[mid[i + 1]..]),
            high,
            band_nz(
                if i == 0 { nz_prev } else { nz_cur },
                n - 3,
                usize::from(i == 0),
            ),
            lf,
            w,
            shift,
        );
        let (a, b) = hf.split_at_mut(w);
        let (hf0, hf1) = if i == 0 { (a, b) } else { (b, a) };
        let hf0_active = band_nz(nz_prev, n - 2, i) || band_nz(nz_prev, n - 1, i);
        let hf1_active = if i == 0 {
            band_nz(nz_prev, n - 2, 1) || band_nz(nz_prev, n - 1, 1)
        } else {
            band_nz(nz_cur, n - 2, 0) || band_nz(nz_cur, n - 1, 0)
        };
        let sparse_vertical = !last && !hf0_active && !hf1_active;
        if sparse_vertical {
            vertical_zero(lf, out, &offsets[2 * i..], w);
        } else {
            if !hf0_active {
                hf0[..w].fill(0);
            }
            if !hf1_active {
                hf1[..w].fill(0);
            }
            vertical(
                lf,
                hf0,
                hf1,
                out,
                &offsets[2 * i..],
                w,
                false,
                last && i == 1 && early,
                comp.height,
            );
        }
        if last && i == 1 && early {
            return;
        }
        if last && (comp.height % 4 == 1 || (i == 1 && comp.height % 4 == 3)) {
            continue;
        }
        if last || band_nz(nz_cur, n - 2, i) || band_nz(nz_cur, n - 1, i) {
            horizontal16(
                input,
                n - 2,
                i,
                comp,
                hf0,
                w,
                shift,
                band_nz(nz_cur, n - 1, i),
            );
        }
    }
    if last {
        horizontal_any(
            Lf::S32(&middle[mid[3]..]),
            &input[n - 3][comp.bands[n - 3].width as usize..],
            band_nz(nz_cur, n - 3, 1),
            lf,
            w,
            shift,
        );
        vertical(
            lf,
            &hf[..w],
            &hf[w..],
            out,
            &offsets[4..],
            w,
            false,
            true,
            comp.height,
        );
    }
}
fn v2_recalc(
    comp: &Component,
    prev2: &Bands<'_>,
    prev1: &Bands<'_>,
    out: &mut [i32],
    offset: usize,
    idx: usize,
    tmp: &mut [i32],
    h: usize,
    shift: u32,
    nz_prev2: u64,
    nz_prev1: u64,
) {
    let w = comp.width as usize;
    let half = w.div_ceil(2);
    let n = comp.bands_num as usize;
    let (stage1, rest) = tmp.split_at_mut(3 * half);
    let (middle, stage3) = rest.split_at_mut(4 * half);
    let mid0 = ((2 * idx) % 4) * half;
    v1_recalc(
        comp, prev2, prev1, middle, mid0, idx, stage1, h, half, shift, nz_prev2, nz_prev1,
    );
    let (lf, hf) = stage3.split_at_mut(w);
    let (hf0, hf1) = hf.split_at_mut(w);
    let p2_hf1_active = idx > 1 && (band_nz(nz_prev2, n - 2, 1) || band_nz(nz_prev2, n - 1, 1));
    let p1_hf0_active = band_nz(nz_prev1, n - 2, 0) || band_nz(nz_prev1, n - 1, 0);
    let p1_hf1_active = band_nz(nz_prev1, n - 2, 1) || band_nz(nz_prev1, n - 1, 1);
    horizontal_any(
        Lf::S32(&middle[mid0..]),
        prev1[n - 3],
        band_nz(nz_prev1, n - 3, 0),
        lf,
        w,
        shift,
    );
    if !p2_hf1_active && !p1_hf0_active {
        out[offset..offset + w].copy_from_slice(&lf[..w]);
    } else {
        if idx > 1 {
            if p2_hf1_active {
                horizontal16(
                    prev2,
                    n - 2,
                    1,
                    comp,
                    hf1,
                    w,
                    shift,
                    band_nz(nz_prev2, n - 1, 1),
                );
            } else {
                hf1[..w].fill(0);
            }
        }
        if p1_hf0_active {
            horizontal16(
                prev1,
                n - 2,
                0,
                comp,
                hf0,
                w,
                shift,
                band_nz(nz_prev1, n - 1, 0),
            );
        } else {
            hf0[..w].fill(0);
        }
        vertical_recalc(lf, hf1, hf0, out, offset, w, idx);
    }
    if p1_hf1_active {
        horizontal16(
            prev1,
            n - 2,
            1,
            comp,
            hf1,
            w,
            shift,
            band_nz(nz_prev1, n - 1, 1),
        );
    }
}

pub(crate) struct Lines {
    pub offsets: [usize; 8],
    pub start: usize,
    pub stop: usize,
    pub delta: i32,
}
pub(crate) fn transform(
    comp: &Component,
    input: &Bands<'_>,
    prev: &Bands<'_>,
    out: &mut [i32],
    offsets: [usize; 8],
    idx: usize,
    tmp: &mut [i32],
    num: usize,
    shift: u32,
    nz_cur: u64,
    nz_prev: u64,
) -> Lines {
    let mut lines = Lines {
        offsets,
        start: 0,
        stop: 0,
        delta: 0,
    };
    let w = comp.width as usize;
    match comp.decom_v {
        0 => h0(
            comp,
            input,
            comp.decom_h as usize,
            &mut out[offsets[0]..],
            tmp,
            shift,
            nz_cur,
        ),
        1 => {
            v1(
                comp,
                input,
                out,
                &offsets,
                idx,
                tmp,
                num,
                comp.decom_h as usize,
                w,
                shift,
                nz_cur,
                nz_prev,
            );
            if idx == 0 {
                lines.start = 2;
                lines.stop = if comp.height == 2 { 3 } else { 2 };
            } else {
                lines.start = 1;
                lines.delta = -1;
                lines.stop = if idx == num - 1 {
                    [3, 2][comp.height as usize % 2].min(comp.height as usize)
                } else {
                    2
                };
            }
        }
        2 => {
            v2(
                comp,
                input,
                prev,
                out,
                &offsets,
                idx,
                tmp,
                num,
                comp.decom_h as usize - 1,
                shift,
                nz_cur,
                nz_prev,
            );
            if idx == 0 {
                lines.start = 4;
                lines.stop = if comp.height <= 4 {
                    3 + comp.height as usize
                } else {
                    4
                };
            } else {
                lines.start = 1;
                lines.delta = -3;
                lines.stop = if idx == num - 1 {
                    [7, 4, 5, 6][comp.height as usize % 4].min(comp.height as usize)
                } else {
                    4
                };
            }
        }
        _ => unreachable!(),
    }
    lines
}
pub(crate) fn initialize(
    comp: &Component,
    prev2: &Bands<'_>,
    prev1: &Bands<'_>,
    out: &mut [i32],
    offset: usize,
    idx: usize,
    tmp: &mut [i32],
    shift: u32,
    nz_prev2: u64,
    nz_prev1: u64,
) {
    if idx == 0 {
        return;
    }
    match comp.decom_v {
        1 => v1_recalc(
            comp,
            prev2,
            prev1,
            out,
            offset,
            idx,
            tmp,
            comp.decom_h as usize,
            comp.width as usize,
            shift,
            nz_prev2,
            nz_prev1,
        ),
        2 => v2_recalc(
            comp,
            prev2,
            prev1,
            out,
            offset,
            idx,
            tmp,
            comp.decom_h as usize - 1,
            shift,
            nz_prev2,
            nz_prev1,
        ),
        _ => {}
    }
}
