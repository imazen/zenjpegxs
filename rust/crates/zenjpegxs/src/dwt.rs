//! Dwt.c and GcStageProcess.c. Safe indices retain the C temporary layout and swaps.
use crate::{
    aligned::Aligned, encoder::EncoderSessionConfig, error::Result, kernels, pi::*, pi_enc::PiEnc,
    rc::Precinct, types::*,
};

#[cfg(zenjpegxs_internal_tests)]
pub(crate) mod test_access {
    use super::*;
    use crate::unpack::zeros;
    use alloc::vec::Vec;

    pub(crate) fn packed_row(
        input: PlanesRef<'_>,
        width: u32,
        depth: u8,
        bw: u8,
    ) -> Result<[Vec<i32>; 3]> {
        let pi = Pi::compute(false, 3, 4, 8, width, 1, 0, 0, 0, &[1; 4], &[1; 4], 0, 1)?;
        let cfg = EncoderSessionConfig {
            width,
            height: 1,
            bit_depth: depth,
            msb_aligned: depth > 8,
            format: ColourFormat::PackedYuv444OrRgb,
            ..Default::default()
        };
        let mut dwt = DwtContext::new(&pi, false, false)?;
        let mut result = core::array::from_fn(|_| Vec::new());
        for (c, out) in result.iter_mut().enumerate() {
            dwt.load(0, c, 0, &pi, &cfg, &input, bw);
            *out = zeros(width as usize)?;
            out.copy_from_slice(&dwt.mem[..width as usize]);
        }
        Ok(result)
    }
}
#[derive(Clone, Copy, Default)]
struct ComponentState {
    first: usize,
    hf: usize,
    line2: usize,
    prev: usize,
    on_place: usize,
}
pub(crate) struct DwtContext {
    mem: Aligned<i32>,
    state: [ComponentState; 4],
    lines: [usize; 7],
    next: usize,
    hf_next: usize,
    tmp: usize,
    row: Aligned<i32>,
    rct: Aligned<i32>,
    rct_rows: [usize; 13],
    rct_frames: [u64; 13],
    frame: u64,
    typed_msb_shift: u8,
    interleaved_channels: u8,
}
impl DwtContext {
    pub(crate) fn new(pi: &Pi, rct: bool, low_cpu: bool) -> Result<Self> {
        let w = pi.width as usize;
        let mut at = 0usize;
        let mut allocate = |n| {
            at = at.div_ceil(16) * 16;
            let pos = at;
            at += n;
            pos
        };
        let tmp = allocate(8 * w + 8);
        let lines = core::array::from_fn(|_| allocate(w));
        let next = allocate(w + 1);
        let hf_next = allocate(w);
        let state = core::array::from_fn(|_| ComponentState {
            first: allocate(w),
            hf: allocate(w),
            line2: allocate(w),
            prev: allocate(w + 1),
            on_place: allocate(3 * w / 2 + 1),
        });
        Ok(Self {
            mem: Aligned::zeroed(if low_cpu { w * 27 / 2 + 3 } else { at })?,
            state,
            lines,
            next,
            hf_next,
            tmp,
            row: Aligned::zeroed(w)?,
            rct: if rct {
                Aligned::zeroed(39 * w)?
            } else {
                Aligned::default()
            },
            rct_rows: [usize::MAX; 13],
            rct_frames: [u64::MAX; 13],
            frame: 0,
            typed_msb_shift: 0,
            interleaved_channels: 0,
        })
    }
    pub(crate) fn begin_frame(
        &mut self,
        frame: u64,
        typed_msb_shift: u8,
        interleaved_channels: u8,
    ) {
        self.frame = frame;
        self.typed_msb_shift = typed_msb_shift;
        self.interleaved_channels = interleaved_channels;
    }
    fn horizontal(&mut self, lf: usize, hf: usize, input: usize, w: usize) {
        // Split borrows only once at the kernel boundary; avoid copying into `self.row`
        // whenever input, lf, and hf are disjoint (the common case for horizontal_bands/down).
        if input == lf && hf >= lf + w {
            let (low, high) = self.mem.split_at_mut(hf);
            kernels::dwt_h_inplace(&mut low[lf..lf + w], &mut high[..w / 2], w);
            return;
        }
        let lf_len = w.div_ceil(2);
        let hf_len = w / 2;
        let dst_end = (lf + lf_len).max(hf + hf_len);
        if input >= dst_end {
            let (dsts, rest) = self.mem.split_at_mut(input);
            let src = &rest[..w];
            let (a, b) = dsts.split_at_mut(hf.max(lf));
            if lf < hf {
                kernels::dwt_h(&mut a[lf..lf + lf_len], &mut b[..hf_len], src, w);
            } else {
                kernels::dwt_h(&mut b[..lf_len], &mut a[hf..hf + hf_len], src, w);
            }
            return;
        }
        let dst_start = lf.min(hf);
        if input + w <= dst_start {
            let (head, dsts) = self.mem.split_at_mut(dst_start);
            let src = &head[input..input + w];
            let lf_off = lf - dst_start;
            let hf_off = hf - dst_start;
            let (a, b) = dsts.split_at_mut(hf_off.max(lf_off));
            if lf_off < hf_off {
                kernels::dwt_h(&mut a[lf_off..lf_off + lf_len], &mut b[..hf_len], src, w);
            } else {
                kernels::dwt_h(&mut b[..lf_len], &mut a[hf_off..hf_off + hf_len], src, w);
            }
            return;
        }
        self.row[..w].copy_from_slice(&self.mem[input..input + w]);
        let src = &self.row[..w];
        let (a, b) = self.mem.split_at_mut(hf.max(lf));
        if lf < hf {
            kernels::dwt_h(&mut a[lf..lf + lf_len], &mut b[..hf_len], src, w);
        } else {
            kernels::dwt_h(&mut b[..lf_len], &mut a[hf..hf + hf_len], src, w);
        }
    }
    fn convert(&self, out: &mut [u16], at: usize, n: usize, fq: u8) {
        kernels::image_shift(
            &mut out[..n],
            &self.mem[at..at + n],
            fq as u32,
            if fq == 0 { 0 } else { 1 << (fq - 1) },
        );
    }
    fn horizontal_bands(
        &mut self,
        comp: &Component,
        pe: &PiEnc,
        c: usize,
        input: usize,
        out: &mut [u16],
        h: usize,
        w: usize,
        tmp: usize,
        fq: u8,
    ) {
        let high = tmp + w;
        self.horizontal(tmp, high, input, w);
        let n = comp.bands[h].width as usize;
        let at = pe.bands[c][h].coeff;
        self.convert(&mut out[at..], high, n, fq);
        let mut width = w - n;
        for b in (1..h).rev() {
            self.horizontal(tmp, high, tmp, width);
            let n = comp.bands[b].width as usize;
            let at = pe.bands[c][b].coeff;
            self.convert(&mut out[at..], high, n, fq);
            width -= n;
        }
        self.convert(out, tmp, comp.bands[0].width as usize, fq);
    }
    fn down(
        &mut self,
        comp: &Component,
        pe: &PiEnc,
        c: usize,
        input: usize,
        out: &mut [u16],
        start: usize,
        row: usize,
        w: usize,
        tmp: usize,
        fq: u8,
    ) {
        self.horizontal(tmp, tmp + w, input, w);
        let low = comp.bands[start].width as usize;
        let high = comp.bands[start + 1].width as usize;
        self.convert(
            &mut out[pe.bands[c][start].coeff + row * low..],
            tmp,
            low,
            fq,
        );
        self.convert(
            &mut out[pe.bands[c][start + 1].coeff + row * high..],
            tmp + w,
            high,
            fq,
        );
    }
    // Predict and update one vertical pair. C's line_0 and last-even kernels differ only in the HF predictor.
    fn pair(
        &mut self,
        lf: usize,
        hf: usize,
        prev: usize,
        l0: usize,
        l1: usize,
        l2: usize,
        w: usize,
        first: bool,
        last_even: bool,
    ) {
        if last_even {
            let [out, a, b] = self
                .mem
                .get_disjoint_mut([hf..hf + w, l1..l1 + w, l0..l0 + w])
                .expect("DWT disjoint predictor rows");
            kernels::enc_sub(out, a, b);
        } else {
            self.predict(hf, l0, l1, l2, w);
        }
        if first {
            self.update_edge(lf, hf, l0, w);
        } else {
            let [out, a, b, c] = self
                .mem
                .get_disjoint_mut([lf..lf + w, l0..l0 + w, prev..prev + w, hf..hf + w])
                .expect("DWT disjoint update rows");
            kernels::enc_upd2(out, a, b, c);
        }
    }
    fn update_edge(&mut self, lf: usize, hf: usize, l0: usize, w: usize) {
        let [out, a, b] = self
            .mem
            .get_disjoint_mut([lf..lf + w, l0..l0 + w, hf..hf + w])
            .expect("DWT disjoint edge rows");
        kernels::enc_upd1(out, a, b);
    }
    fn predict(&mut self, hf: usize, l0: usize, l1: usize, l2: usize, w: usize) {
        let [out, a, b, c] = self
            .mem
            .get_disjoint_mut([hf..hf + w, l1..l1 + w, l0..l0 + w, l2..l2 + w])
            .expect("DWT disjoint prediction rows");
        kernels::enc_pred(out, a, b, c);
    }
    fn v1(
        &mut self,
        comp: &Component,
        pe: &PiEnc,
        c: usize,
        idx: usize,
        w: usize,
        height: usize,
        l0: usize,
        l1: usize,
        l2: usize,
        out: &mut [u16],
        h: usize,
        prev: usize,
        next: usize,
        tmp: usize,
        fq: u8,
    ) {
        if idx == 0 {
            self.pair(tmp, next, prev, l0, l1, l2, w, true, height == 2);
            self.down(comp, pe, c, next, out, h + 1, 0, w, tmp + w, fq);
        } else if idx + 2 < height {
            self.pair(tmp, next, prev, l0, l1, l2, w, false, false);
            self.down(comp, pe, c, next, out, h + 1, 0, w, tmp + w, fq);
        } else if height.is_multiple_of(2) {
            self.pair(tmp, next, prev, l0, l1, l2, w, false, true);
            self.down(comp, pe, c, next, out, h + 1, 0, w, tmp + w, fq);
        } else {
            self.update_edge(tmp, prev, l0, w);
        }
        self.horizontal_bands(comp, pe, c, tmp, out, h, w, tmp + w, fq);
    }
    fn v2_recalc_zero(
        &mut self,
        w: usize,
        l0: usize,
        l1: usize,
        l2: usize,
        next: usize,
        on: usize,
        tmp: usize,
    ) {
        self.pair(tmp, on, 0, l0, l1, l2, w, true, false);
        self.horizontal(next + w.div_ceil(2), on + w, tmp, w);
    }
    fn v2_recalc_prev(&mut self, w: usize, lines: [usize; 5], next: usize, on: usize, tmp: usize) {
        let [p6, p5, p4, p3, p2] = lines;
        let [lf, hf, p6, p5, p4, p3, p2] = self
            .mem
            .get_disjoint_mut([
                tmp..tmp + w,
                on..on + w,
                p6..p6 + w,
                p5..p5 + w,
                p4..p4 + w,
                p3..p3 + w,
                p2..p2 + w,
            ])
            .expect("DWT recalc disjoint rows");
        kernels::enc_x_prev(lf, hf, p6, p5, p4, p3, p2);
        self.horizontal(next + w.div_ceil(2), on + w, tmp, w);
    }
    fn v2_recalc_next(
        &mut self,
        comp: &Component,
        idx: usize,
        w: usize,
        height: usize,
        lines: [usize; 5],
        prev: usize,
        next: usize,
        on: usize,
        tmp: usize,
    ) {
        let [l2, l3, l4, l5, l6] = lines;
        let lf = tmp;
        let hf = tmp + w;
        let mid = tmp + 2 * w;
        let half = w.div_ceil(2);
        if idx < 4 * ((height - 3) / 4) || height > idx + 4 {
            self.pair(lf, hf, on, l2, l3, l4, w, false, false);
            self.horizontal(mid, on + w, lf, w);
            if idx < 4 * ((height - 3) / 4) {
                self.pair(lf, on, hf, l4, l5, l6, w, false, false);
            } else if height.is_multiple_of(2) {
                self.pair(lf, on, hf, l4, l5, l6, w, false, true);
            } else {
                self.update_edge(lf, hf, l4, w);
            }
            self.horizontal(next + half, on + w, lf, w);
        }
        self.predict(
            next,
            prev + half,
            mid,
            next + half,
            comp.bands[comp.bands_num as usize - 2].width as usize,
        );
    }
    fn v2_recalc(
        &mut self,
        comp: &Component,
        idx: usize,
        w: usize,
        height: usize,
        lines: [usize; 9],
        next: usize,
        on: usize,
        tmp: usize,
    ) {
        let [p6, p5, p4, p3, p2, p1, l0, l1, l2] = lines;
        let prev = tmp;
        let temp = tmp + w + 1;
        if idx == 0 {
            self.v2_recalc_zero(w, l0, l1, l2, next, on, temp);
        } else {
            if idx == 4 {
                self.v2_recalc_zero(w, p4, p3, p2, prev, on, temp);
            } else {
                self.v2_recalc_prev(w, [p6, p5, p4, p3, p2], prev, on, temp);
            }
            self.v2_recalc_next(
                comp,
                idx - 4,
                w,
                height,
                [p2, p1, l0, l1, l2],
                prev,
                next,
                on,
                temp,
            );
        }
    }
    fn v2(
        &mut self,
        comp: &Component,
        pe: &PiEnc,
        c: usize,
        idx: usize,
        w: usize,
        height: usize,
        lines: [usize; 5],
        out: &mut [u16],
        prev: usize,
        next: usize,
        on: usize,
        tmp: usize,
        fq: u8,
    ) {
        let [l2, l3, l4, l5, l6] = lines;
        let n = comp.bands_num as usize;
        let down = n - 2;
        let right = n - 3;
        let half = comp.bands[down].width as usize;
        let rightw = comp.bands[right].width as usize;
        let right_at = pe.bands[c][right].coeff;
        let lf = tmp;
        let hf = tmp + w;
        let v1tmp = tmp + 2 * w;
        let mid = tmp + 2 * w + 5 * w / 2;
        self.down(comp, pe, c, on, out, down, 0, w, v1tmp, fq);
        self.convert(&mut out[right_at..], on + w, rightw, fq);
        if idx < 4 * ((height - 3) / 4) {
            self.pair(lf, hf, on, l2, l3, l4, w, false, false);
            self.down(comp, pe, c, hf, out, down, 1, w, v1tmp, fq);
            self.horizontal(mid, on + w, lf, w);
            self.convert(&mut out[right_at + rightw..], on + w, rightw, fq);
            self.pair(lf, on, hf, l4, l5, l6, w, false, false);
            self.horizontal(next + w.div_ceil(2), on + w, lf, w);
        } else {
            let two = height - 4 * ((height - 3) / 4) > 4;
            if height > idx + 4 {
                self.pair(lf, hf, on, l2, l3, l4, w, false, false);
                self.down(comp, pe, c, hf, out, down, 1, w, v1tmp, fq);
                self.horizontal(mid, on + w, lf, w);
                self.convert(&mut out[right_at + rightw..], on + w, rightw, fq);
                if height.is_multiple_of(2) {
                    self.pair(lf, on, hf, l4, l5, l6, w, false, true);
                } else {
                    self.update_edge(lf, hf, l4, w);
                }
                self.horizontal(next + w.div_ceil(2), on + w, lf, w);
            } else if !two {
                if height.is_multiple_of(2) {
                    self.pair(lf, hf, on, l2, l3, l4, w, false, true);
                    self.down(comp, pe, c, hf, out, down, 1, w, v1tmp, fq);
                } else {
                    self.update_edge(lf, on, l2, w);
                }
                self.horizontal(mid, on + w, lf, w);
                self.convert(&mut out[right_at + rightw..], on + w, rightw, fq);
            }
        }
        self.v1(
            comp,
            pe,
            c,
            idx / 2,
            half,
            comp.bands[right].height as usize,
            prev + w.div_ceil(2),
            mid,
            next + w.div_ceil(2),
            out,
            comp.decom_h as usize - 1,
            prev,
            next,
            v1tmp,
            fq,
        );
    }
    fn load(
        &mut self,
        at: usize,
        c: usize,
        y: usize,
        pi: &Pi,
        cfg: &EncoderSessionConfig,
        input: &PlanesRef<'_>,
        bw: u8,
    ) {
        let w = pi.components[c].width as usize;
        if y >= pi.components[c].height as usize {
            return;
        }
        let channels = self.interleaved_channels;
        let typed_msb_shift = self.typed_msb_shift;
        let load_row = |component, dst: &mut [i32]| match channels {
            0 => Self::load_planar(input, component, y, cfg, bw, pi.width, typed_msb_shift, dst),
            3 => Self::load_interleaved::<3>(input, component, y, cfg, bw, typed_msb_shift, dst),
            4 => Self::load_interleaved::<4>(input, component, y, cfg, bw, typed_msb_shift, dst),
            _ => unreachable!("encoder admission validates the input storage"),
        };

        if cfg.color_transform && c < 3 {
            let slot = y % 13;
            if self.rct_rows[slot] != y || self.rct_frames[slot] != self.frame {
                let row = &mut self.rct[slot * 3 * w..(slot + 1) * 3 * w];
                for (plane, dst) in row.chunks_exact_mut(w).enumerate() {
                    load_row(plane, dst);
                }
                let (r, gb) = row.split_at_mut(w);
                let (g, b) = gb.split_at_mut(w);
                kernels::forward_rct(r, g, b);
                self.rct_rows[slot] = y;
                self.rct_frames[slot] = self.frame;
            }
            self.mem[at..at + w]
                .copy_from_slice(&self.rct[(slot * 3 + c) * w..(slot * 3 + c + 1) * w]);
        } else {
            load_row(c, &mut self.mem[at..at + w]);
        }
    }

    fn load_interleaved<const CHANNELS: usize>(
        input: &PlanesRef<'_>,
        component: usize,
        y: usize,
        cfg: &EncoderSessionConfig,
        bw: u8,
        typed_msb_shift: u8,
        dst: &mut [i32],
    ) {
        let span = dst.len() * CHANNELS;
        let midpoint = 1 << (bw - 1);
        let shift = bw - cfg.bit_depth;
        assert!(component < CHANNELS);
        match input {
            PlanesRef::U8(planes) => {
                let (data, stride) = planes[0];
                let row = &data[y * stride..y * stride + span];
                for (pixel, dst) in row.as_chunks::<CHANNELS>().0.iter().zip(dst) {
                    *dst = (i32::from(pixel[component]) << shift) - midpoint;
                }
            }
            PlanesRef::U16(planes) => {
                let (data, stride) = planes[0];
                let row = &data[y * stride..y * stride + span];
                let (mask, right_shift, left_shift) = if cfg.msb_aligned {
                    (u16::MAX << typed_msb_shift, 0, bw - 16)
                } else if typed_msb_shift != 0 {
                    (u16::MAX, typed_msb_shift, shift)
                } else {
                    ((1 << cfg.bit_depth) - 1, 0, shift)
                };
                for (pixel, dst) in row.as_chunks::<CHANNELS>().0.iter().zip(dst) {
                    let code = (pixel[component] & mask) >> right_shift;
                    *dst = (i32::from(code) << left_shift) - midpoint;
                }
            }
            PlanesRef::V210(_) => unreachable!("V210 uses grouped storage"),
        }
    }

    fn load_planar(
        input: &PlanesRef<'_>,
        c: usize,
        y: usize,
        cfg: &EncoderSessionConfig,
        bw: u8,
        frame_width: u32,
        typed_msb_shift: u8,
        dst: &mut [i32],
    ) {
        let w = dst.len();
        match input {
            PlanesRef::U8(p) => kernels::scale_in_8(
                &p[c].0[y * p[c].1..y * p[c].1 + w],
                dst,
                (bw - cfg.bit_depth) as u32,
                1 << (bw - 1),
            ),
            PlanesRef::U16(p) => {
                let src = &p[c].0[y * p[c].1..y * p[c].1 + w];
                if cfg.msb_aligned {
                    if typed_msb_shift == 0 {
                        kernels::scale_in_16_msb(src, dst, (bw - 16) as u32, 1 << (bw - 1));
                    } else {
                        kernels::scale_in_16(
                            src,
                            dst,
                            (bw - 16) as u32,
                            1 << (bw - 1),
                            u16::MAX << typed_msb_shift,
                        );
                    }
                } else if typed_msb_shift != 0 {
                    let shift = (bw - cfg.bit_depth) as u32;
                    let offset = 1 << (bw - 1);
                    for (src, dst) in src.iter().zip(dst) {
                        *dst = (i32::from(src >> typed_msb_shift) << shift) - offset;
                    }
                } else {
                    kernels::scale_in_16(
                        src,
                        dst,
                        (bw - cfg.bit_depth) as u32,
                        1 << (bw - 1),
                        (1 << cfg.bit_depth) - 1,
                    );
                }
            }
            PlanesRef::V210((data, stride)) => {
                let row = &data[y * stride..y * stride + crate::v210::line_bytes(frame_width)];
                for (x, dst) in dst.iter_mut().enumerate() {
                    let v = match c {
                        0 => crate::v210::sample_y(row, x),
                        1 => crate::v210::sample_cb(row, x),
                        _ => crate::v210::sample_cr(row, x),
                    };
                    *dst = ((v as i32) << (bw - cfg.bit_depth)) - (1 << (bw - 1));
                }
            }
        }
    }

    pub(crate) fn calculate(
        &mut self,
        pi: &Pi,
        pe: &PiEnc,
        cfg: &EncoderSessionConfig,
        input: &PlanesRef<'_>,
        idx: usize,
        first: bool,
        bw: u8,
        fq: u8,
        p: &mut Precinct,
    ) -> Result<()> {
        for c in 0..pi.comps_num as usize {
            let comp = &pi.components[c];
            let w = comp.width as usize;
            let height = comp.height as usize;
            let y = idx * comp.precinct_height as usize;
            let out = p.component_mut(c);
            out.fill(0);
            let s = self.state[c];
            match comp.decom_v {
                0 => {
                    self.load(self.lines[0], c, y, pi, cfg, input, bw);
                    self.horizontal_bands(
                        comp,
                        pe,
                        c,
                        self.lines[0],
                        out,
                        comp.decom_h as usize,
                        w,
                        self.tmp,
                        fq,
                    );
                }
                1 => {
                    if first {
                        self.load(s.first, c, y, pi, cfg, input, bw);
                        if y > 0 {
                            self.load(self.lines[1], c, y - 2, pi, cfg, input, bw);
                            self.load(self.lines[2], c, y - 1, pi, cfg, input, bw);
                            self.predict(s.hf, self.lines[1], self.lines[2], s.first, w);
                        }
                    }
                    self.load(self.lines[1], c, y + 1, pi, cfg, input, bw);
                    self.load(self.lines[2], c, y + 2, pi, cfg, input, bw);
                    self.v1(
                        comp,
                        pe,
                        c,
                        y,
                        w,
                        height,
                        s.first,
                        self.lines[1],
                        self.lines[2],
                        out,
                        comp.decom_h as usize,
                        s.hf,
                        self.hf_next,
                        self.tmp,
                        fq,
                    );
                    core::mem::swap(&mut self.state[c].first, &mut self.lines[2]);
                    core::mem::swap(&mut self.state[c].hf, &mut self.hf_next);
                }
                _ => {
                    if first {
                        let p6 = self.tmp + 7 * w / 2 + 2;
                        let p5 = p6 + w;
                        let p4 = p5 + w;
                        let p3 = p4 + w;
                        for (distance, at) in [
                            (6, p6),
                            (5, p5),
                            (4, p4),
                            (3, p3),
                            (2, self.lines[3]),
                            (1, self.lines[4]),
                        ] {
                            if y >= distance {
                                self.load(at, c, y - distance, pi, cfg, input, bw);
                            }
                        }
                        self.load(self.lines[5], c, y, pi, cfg, input, bw);
                        self.load(self.lines[6], c, y + 1, pi, cfg, input, bw);
                        self.load(s.line2, c, y + 2, pi, cfg, input, bw);
                        self.v2_recalc(
                            comp,
                            y,
                            w,
                            height,
                            [
                                p6,
                                p5,
                                p4,
                                p3,
                                self.lines[3],
                                self.lines[4],
                                self.lines[5],
                                self.lines[6],
                                s.line2,
                            ],
                            s.prev,
                            s.on_place,
                            self.tmp,
                        );
                    }
                    for i in 3..=6 {
                        self.load(self.lines[i], c, y + i, pi, cfg, input, bw);
                    }
                    self.v2(
                        comp,
                        pe,
                        c,
                        y,
                        w,
                        height,
                        [
                            s.line2,
                            self.lines[3],
                            self.lines[4],
                            self.lines[5],
                            self.lines[6],
                        ],
                        out,
                        s.prev,
                        self.next,
                        s.on_place,
                        self.tmp,
                        fq,
                    );
                    core::mem::swap(&mut self.state[c].line2, &mut self.lines[6]);
                    core::mem::swap(&mut self.state[c].prev, &mut self.next);
                }
            }
            Self::counts(pi, c, p);
        }
        Ok(())
    }
    pub(crate) fn store(pi: &Pi, c: usize, out: &[u16], p: &mut Precinct) -> Result<()> {
        p.component_mut(c).copy_from_slice(out);
        Self::counts(pi, c, p);
        Ok(())
    }
    fn counts(pi: &Pi, c: usize, p: &mut Precinct) {
        for b in 0..pi.components[c].bands_num as usize {
            let bi = pi.p_info[p.info].b_info[c][b];
            for y in 0..bi.height as usize {
                let line = &p.bands[c][b].lines[y];
                let coeff = &p.coeff[line.coeff.clone()];
                let gcli = &mut p.gcli[line.gcli.clone()];
                let sig = &mut p.sig[line.sig.clone()];
                count_gcli(coeff, gcli);
                significance_max(gcli, sig);
            }
        }
    }
}

/// DwtStageProcess.c: a persistent worker arena, separate from slice-worker state.
pub(crate) struct LowCpuContext {
    dwt: DwtContext,
}
impl LowCpuContext {
    pub(crate) fn new(pi: &Pi) -> Result<Self> {
        Ok(Self {
            dwt: DwtContext::new(pi, false, true)?,
        })
    }
    pub(crate) fn begin_frame(
        &mut self,
        frame: u64,
        typed_msb_shift: u8,
        interleaved_channels: u8,
    ) {
        self.dwt
            .begin_frame(frame, typed_msb_shift, interleaved_channels);
    }
    pub(crate) fn calculate(
        &mut self,
        pi: &Pi,
        pe: &PiEnc,
        cfg: &EncoderSessionConfig,
        input: &PlanesRef<'_>,
        c: usize,
        idx: usize,
        bw: u8,
        fq: u8,
        out: &mut [u16],
    ) -> Result<()> {
        let d = &mut self.dwt;
        let comp = &pi.components[c];
        let w = comp.width as usize;
        let height = comp.height as usize;
        let y = idx * comp.precinct_height as usize;
        out.fill(0);
        match comp.decom_v {
            0 => {
                d.load(0, c, y, pi, cfg, input, bw);
                d.horizontal_bands(comp, pe, c, 0, out, comp.decom_h as usize, w, w, fq);
            }
            1 => {
                // C line_begin starts at 2, then advances by 2 modulo 3.
                let begin = (2 + idx * 2) % 3;
                let l0 = begin * w;
                let l1 = ((begin + 1) % 3) * w;
                let l2 = ((begin + 2) % 3) * w;
                if idx == 0 {
                    d.load(l0, c, 0, pi, cfg, input, bw);
                }
                d.load(l1, c, y + 1, pi, cfg, input, bw);
                d.load(l2, c, y + 2, pi, cfg, input, bw);
                let prev = (3 + idx % 2) * w;
                let next = (4 - idx % 2) * w;
                d.v1(
                    comp,
                    pe,
                    c,
                    y,
                    w,
                    height,
                    l0,
                    l1,
                    l2,
                    out,
                    comp.decom_h as usize,
                    prev,
                    next,
                    5 * w,
                    fq,
                );
            }
            _ => {
                let tmp = 5 * w;
                let on = tmp + 5 * w + 1;
                let prev_base = on + 3 * w / 2;
                let next_base = prev_base + w + 1;
                let (prev, next) = if idx.is_multiple_of(2) {
                    (prev_base, next_base)
                } else {
                    (next_base, prev_base)
                };
                // C swaps line_2 and line_6 at the start of every precinct.
                let (line2, line6) = if idx.is_multiple_of(2) {
                    (4 * w, 0)
                } else {
                    (0, 4 * w)
                };
                if idx == 0 {
                    d.load(2 * w, c, 0, pi, cfg, input, bw);
                    d.load(3 * w, c, 1, pi, cfg, input, bw);
                    d.load(4 * w, c, 2, pi, cfg, input, bw);
                    d.v2_recalc_zero(w, 2 * w, 3 * w, 4 * w, prev, on, tmp);
                }
                for (at, distance) in [(w, 3), (2 * w, 4), (3 * w, 5), (line6, 6)] {
                    d.load(at, c, y + distance, pi, cfg, input, bw);
                }
                d.v2(
                    comp,
                    pe,
                    c,
                    y,
                    w,
                    height,
                    [line2, w, 2 * w, 3 * w, line6],
                    out,
                    prev,
                    next,
                    on,
                    tmp,
                    fq,
                );
            }
        }
        Ok(())
    }
}

/// Shared by precinct preparation and the unpublished upstream test adapter.
pub(crate) fn count_gcli(coeff: &[u16], gcli: &mut [u8]) {
    if coeff.len() >= 64 {
        let (blocks, tail) = coeff.as_chunks::<32>();
        let (bulk, rest) = gcli.split_at_mut(blocks.len() * 8);
        crate::kernels::gcli_groups(blocks, bulk.as_chunks_mut::<8>().0);
        count_gcli(tail, rest);
        return;
    }
    for (group, data) in coeff.chunks(4).enumerate() {
        let merged = data.iter().fold(0u16, |a, &b| a | b).wrapping_shl(1);
        gcli[group] = if merged == 0 {
            0
        } else {
            (15 - merged.leading_zeros()) as u8
        };
    }
}
pub(crate) fn significance_max(gcli: &[u8], sig: &mut [u8]) {
    for (sig, group) in sig.iter_mut().zip(gcli.chunks(8)) {
        *sig = group.iter().copied().max().unwrap_or(0);
    }
}
