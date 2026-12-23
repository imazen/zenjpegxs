//! Decoder-only differential gates for codestream features the C encoder never
//! emits: NLT markers (quadratic/extended), Star-Tetrix (Cpih=3 + CTS/CRG),
//! Sd non-decomposed components (CWD marker), and multi-column precincts (Cw>0).
//!
//! Streams are either hand-built from source (packet/precinct writer below) or
//! patched from real C-encoder output (marker edits only). The pinned C
//! decoder (Release/NDEBUG, `zenjpegxs-cref`) is the oracle: every stream must
//! first decode under C scalar/1-thread, then C all-CPU/8-thread must agree,
//! then the Rust decoder must match every plane byte including strided padding.
// Index loops mirror the C reference loops; clippy 1.100 flags them.
#![allow(clippy::needless_range_loop)]

use jpeg_xs::raw::*;
use jpeg_xs::*;

// ============================== bit writer ==================================
// MSB-first writer matching BitstreamWriter.c / read_*_bits() conventions.
struct W {
    out: Vec<u8>,
    used: u8,
}
impl W {
    fn new() -> Self {
        W {
            out: Vec::new(),
            used: 0,
        }
    }
    fn bit(&mut self, b: u32) {
        if self.used == 0 {
            self.out.push(0);
        }
        if b & 1 != 0 {
            *self.out.last_mut().unwrap() |= 0x80 >> self.used;
        }
        self.used = (self.used + 1) & 7;
    }
    fn bits(&mut self, v: u64, n: u32) {
        for i in (0..n).rev() {
            self.bit(((v >> i) & 1) as u32);
        }
    }
    // Start next write on a fresh byte boundary (reader consumes pad as 0).
    fn align(&mut self) {
        self.used = 0;
    }
    fn u8(&mut self, v: u8) {
        debug_assert_eq!(self.used, 0);
        self.out.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.u8((v >> 8) as u8);
        self.u8(v as u8);
    }
    fn u24(&mut self, v: u32) {
        self.u8((v >> 16) as u8);
        self.u8((v >> 8) as u8);
        self.u8(v as u8);
    }
    fn u32(&mut self, v: u32) {
        self.u16((v >> 16) as u16);
        self.u16(v as u16);
    }
    fn nibble(&mut self, v: u8) {
        self.bits(v as u64, 4);
    }
    // unary: d ones then a zero (inverted-domain unary of Packing.c)
    fn unary(&mut self, d: u32) {
        for _ in 0..d {
            self.bit(1);
        }
        self.bit(0);
    }
}

// ============================== geometry ====================================
// Faithful port of the decoder-side subset of pi_compute()/calc_packet_inclusion()/
// calc_precinct_dimension() needed to lay out legal streams.
const MAX_BANDS: usize = 40;
const GROUP: u32 = 4;
const SIG_GROUP: u32 = 8;
const P_NORMAL: usize = 0;
const P_NORMAL_LAST: usize = 1; // last column
const P_LAST_NORMAL: usize = 2; // last line
const P_LAST: usize = 3;

fn div_up(a: u32, b: u32) -> u32 {
    a.div_ceil(b)
}

#[derive(Clone, Copy, Default)]
struct Band {
    id: usize,
    w: u32,
    h: u32,
    lines: u32, // rows per precinct line
}
#[derive(Clone, Default)]
struct Comp {
    sx: u32,
    sy: u32,
    w: u32,
    h: u32,
    dv: u32,
    prec_h: u32,
    bands: Vec<Band>,
}
#[derive(Clone, Copy, Default)]
struct BInfo {
    w: u32,
    h: u32,
    gcli: u32,
    sig: u32,
}
#[derive(Clone, Copy)]
struct Packet {
    line: u32,
    start: usize,
    stop: usize,
}
struct Geo {
    comps: Vec<Comp>,
    global: Vec<Option<(usize, usize)>>, // global band -> (comp, band)
    bands_all: usize,
    bands_exist: usize,
    packets: Vec<Packet>,
    col_num: u32,
    line_num: u32,
    slices: u32,
    short_hdr: bool,
    // info[kind][comp][band]
    info: [[[BInfo; 10]; 8]; 4],
    // coefficients[c][b][y*w+x] : signed stored magnitude (|v| < 2^11)
    coef: Vec<Vec<Vec<i32>>>,
}

fn truncation(gain: u8, pri: u8, qp: u8, rp: u8) -> u8 {
    let pump = (pri < rp) as u8;
    if qp < gain + pump {
        return 0;
    }
    (qp - gain - pump).min(15)
}

fn set_info(g: u32, s: u32, w: u32, h: u32) -> BInfo {
    let gcli = div_up(w, g);
    BInfo {
        w,
        h,
        gcli,
        sig: div_up(gcli, s),
    }
}

impl Geo {
    #[allow(clippy::too_many_arguments)]
    fn compute(
        w: u32,
        h: u32,
        comps: &[(u8, u8)],
        dh: u32,
        dv: u32,
        sd: u32,
        cw: u32,
        per_slice: u32,
        coef: &dyn Fn(usize, usize, u32, u32) -> i32,
    ) -> Geo {
        let nc = comps.len();
        assert!(nc <= 8 && sd <= nc as u32 && dv <= dh && dv <= 2 && dh <= 5);
        let cwd = nc as u32 - sd; // comps with decomposition
        let prec_h = 1u32 << dv;
        let mut g = Geo {
            comps: Vec::new(),
            global: vec![None; MAX_BANDS],
            bands_all: 0,
            bands_exist: 0,
            packets: Vec::new(),
            col_num: 0,
            line_num: div_up(h, prec_h),
            slices: 0,
            short_hdr: (w * nc as u32) < 32752,
            info: [[[BInfo::default(); 10]; 8]; 4],
            coef: Vec::new(),
        };
        g.slices = div_up(g.line_num, per_slice);
        // component geometry
        for (i, &(sx, sy)) in comps.iter().enumerate() {
            let (sx, sy) = (sx as u32, sy as u32);
            assert!(sx >= 1 && sy >= 1);
            let mut c = Comp {
                sx,
                sy,
                w: w / sx,
                h: h / sy,
                dv: 0,
                prec_h: prec_h / sy,
                bands: Vec::new(),
            };
            assert!(c.prec_h > 0);
            let (cdv, cdh) = if (i as u32) < cwd {
                assert!(dv >= sy / 2);
                (dv - sy / 2, dh)
            } else {
                (0, 0)
            };
            c.dv = cdv;
            let nb = 2 * cdv + cdh + 1;
            assert!((1..=10).contains(&nb));
            c.bands = vec![Band::default(); nb as usize];
            g.comps.push(c);
            g.bands_exist += nb as usize;
        }
        g.bands_all = g.comps[0].bands.len() * cwd as usize + sd as usize;
        // global band ids (interleave decomposed comps, no missing bands for
        // uniform comps; Sd comps take ids after all decomposed bands)
        let bands_num_global = 2 * dv + dh + 1;
        for (c, comp) in g.comps.iter_mut().enumerate().take(cwd as usize) {
            let nb = comp.bands.len() as u32;
            let ignore = bands_num_global - nb; // 0 when comps share band counts
            let at_end = 3 * comp.dv;
            let mut id = c as u32;
            for i in 0..nb {
                comp.bands[i as usize].id = id as usize;
                g.global[id as usize] = Some((c, i as usize));
                id += cwd;
                if ignore > 0 && i == nb.wrapping_sub(at_end).wrapping_add(1).wrapping_sub(ignore) {
                    id += cwd * ignore;
                }
            }
        }
        for c in cwd as usize..nc {
            assert_eq!(g.comps[c].bands.len(), 1);
            let id = cwd as usize * g.comps[0].bands.len() + c - cwd as usize;
            g.comps[c].bands[0].id = id;
            g.global[id] = Some((c, 0));
        }
        // band rectangle decomposition
        for c in 0..nc {
            let comp = &mut g.comps[c];
            let mut level = comp.bands.len() - 1;
            comp.bands[level].w = comp.w;
            comp.bands[level].h = comp.h;
            for _ in 0..comp.dv {
                let t = comp.bands[level];
                let (w2, w1) = (t.w / 2, t.w - t.w / 2);
                let (h2, h1) = (t.h / 2, t.h - t.h / 2);
                comp.bands[level].w = w2;
                comp.bands[level].h = h2;
                comp.bands[level - 1].w = w1;
                comp.bands[level - 1].h = h2;
                comp.bands[level - 2].w = w2;
                comp.bands[level - 2].h = h1;
                comp.bands[level - 3].w = w1;
                comp.bands[level - 3].h = h1;
                level -= 3;
            }
            let cdh = if (c as u32) < cwd { dh } else { 0 };
            for _ in comp.dv..cdh {
                let t = comp.bands[level];
                comp.bands[level].w = t.w / 2;
                comp.bands[level].h = t.h;
                comp.bands[level - 1].w = t.w - t.w / 2;
                comp.bands[level - 1].h = t.h;
                level -= 1;
            }
            for b in &comp.bands {
                assert!(b.w > 0 && b.h > 0);
            }
            let two_lines = if comp.dv == 2 { 3 } else { 0 };
            let nb = comp.bands.len();
            for (i, b) in comp.bands.iter_mut().enumerate() {
                b.lines = if i < nb - two_lines { 1 } else { 2 };
            }
        }
        for c in cwd as usize..nc {
            let comp = &mut g.comps[c];
            let v = ((1u32 << dv) >> (comp.sy - 1).min(31)).min(comp.h);
            for b in comp.bands.iter_mut() {
                b.lines = v;
            }
        }
        // packets (calc_packet_inclusion)
        let band_stop = dh.max(dv) - dh.min(dv) + 1;
        let c0b = g.comps[0].bands.len();
        g.packets.push(Packet {
            line: 0,
            start: 0,
            stop: band_stop as usize * cwd as usize,
        });
        for bs in band_stop..c0b as u32 {
            let start = bs as usize * cwd as usize;
            let mut stop = start;
            for i in start..(bs as usize + 1) * cwd as usize {
                if g.global[i].is_some() {
                    stop += 1;
                }
            }
            g.packets.push(Packet {
                line: 0,
                start,
                stop,
            });
        }
        for bs in band_stop..c0b as u32 {
            if g.comps[0].bands[bs as usize].lines == 1 {
                continue;
            }
            let start = bs as usize * cwd as usize;
            let mut stop = start;
            for i in start..(bs as usize + 1) * cwd as usize {
                if let Some((cc, bb)) = g.global[i]
                    && g.comps[cc].bands[bb].lines > 1
                {
                    stop += 1;
                }
            }
            g.packets.push(Packet {
                line: 1,
                start,
                stop,
            });
        }
        for (n_bands, c) in (cwd as usize * c0b..).zip(cwd as usize..nc) {
            for line in 0..g.comps[c].bands[0].lines {
                g.packets.push(Packet {
                    line,
                    start: n_bands,
                    stop: n_bands + 1,
                });
            }
        }
        // precinct dimensions (calc_precinct_dimension)
        let (grp, sig) = (GROUP, SIG_GROUP);
        if cw == 0 {
            g.col_num = 1;
            for c in 0..nc {
                for b in 0..g.comps[c].bands.len() {
                    let band = g.comps[c].bands[b];
                    let h_last = band
                        .h
                        .wrapping_sub((g.line_num - 1).wrapping_mul(band.lines));
                    for k in 0..4 {
                        let hh = if k >= 2 { h_last } else { band.lines };
                        g.info[k][c][b] = set_info(grp, sig, band.w, hh);
                    }
                }
            }
        } else {
            let sx_max = comps.iter().map(|c| c.0 as u32).max().unwrap();
            let cs = 8 * cw * sx_max * (1 << dh);
            g.col_num = div_up(w, cs);
            for c in 0..nc {
                let comp = &g.comps[c];
                for b in 0..comp.bands.len() {
                    let band = comp.bands[b];
                    let (w_b, w_c, s_x) = (band.w, comp.w, comp.sx);
                    let denom = s_x * w_c;
                    let width_norm = if w_b % 2 != 0 {
                        cs * w_b / denom
                    } else {
                        (cs * w_b).div_ceil(denom)
                    };
                    let width_last = w_b.wrapping_sub((g.col_num - 1).wrapping_mul(width_norm));
                    let h_last = band
                        .h
                        .wrapping_sub((g.line_num - 1).wrapping_mul(band.lines));
                    g.info[P_NORMAL][c][b] = set_info(grp, sig, width_norm, band.lines);
                    g.info[P_NORMAL_LAST][c][b] = set_info(grp, sig, width_last, band.lines);
                    g.info[P_LAST_NORMAL][c][b] = set_info(grp, sig, width_norm, h_last);
                    g.info[P_LAST][c][b] = set_info(grp, sig, width_last, h_last);
                }
            }
        }
        // coefficient grids: band.w x band.h of signed stored magnitudes
        for c in 0..nc {
            let mut cv = Vec::new();
            for b in 0..g.comps[c].bands.len() {
                let band = g.comps[c].bands[b];
                let mut v = vec![0i32; (band.w * band.h) as usize];
                for y in 0..band.h {
                    for x in 0..band.w {
                        v[(y * band.w + x) as usize] = coef(c, b, x, y);
                    }
                }
                cv.push(v);
            }
            g.coef.push(cv);
        }
        g
    }
}

// ============================== spec ========================================
#[derive(Clone, Copy)]
enum Nlt {
    Quad { sigma: u8, alpha: u16 },  // Tnlt=1
    Ext { t1: u32, t2: u32, e: u8 }, // Tnlt=2
}

#[derive(Clone)]
struct Spec {
    w: u32,
    h: u32,
    depth: u8,
    comps: Vec<(u8, u8)>,
    dh: u8,
    dv: u8,
    sd: u8,
    cw: u16,
    ppih: u16,
    plev: u16,
    qpih: u8,
    fs: u8,
    rm: u8,
    bw: u8,
    fq: u8,
    cpih: u8,
    lh: bool, // force long packet headers
    nlt: Option<Nlt>,
    cts: Option<(u8, u8, u8)>, // (Cf, e1, e2)
    crg: Option<[(u16, u16); 8]>,
    hsl: u16,              // precincts per slice
    caps: u16,             // capability bits mask (bit i -> capability[i])
    content: u32,          // coefficient content selector
    sig_bands: Vec<usize>, // global bands with SIGNIFICANCE coding mode
    raw_pkts: Vec<usize>,  // packet indices emitted in raw mode
    qp: Vec<u8>,           // per-precinct Qp (indexed line*cols+col mod len)
    rp: Vec<u8>,
    com: Option<Vec<u8>>,
}

fn base_spec(w: u32, h: u32, comps: &[(u8, u8)]) -> Spec {
    Spec {
        w,
        h,
        depth: 8,
        comps: comps.to_vec(),
        dh: 1,
        dv: 1,
        sd: 0,
        cw: 0,
        ppih: 0x6ec0, // JXS_PPIH_MLS_12 (lossless-style profile)
        plev: 0x0400, // arbitrary valid level
        qpih: 0,
        fs: 0,
        rm: 0,
        bw: 8,
        fq: 0,
        cpih: 0,
        lh: false,
        nlt: None,
        cts: None,
        crg: None,
        hsl: 0xffff, // single slice
        caps: 0,
        content: 1,
        sig_bands: Vec::new(),
        raw_pkts: Vec::new(),
        qp: vec![0],
        rp: vec![0],
        com: None,
    }
}

// coefficient generator: returns signed stored magnitude, |v| <= 2047
fn gen_coef(seed: u32, mode: u32) -> impl Fn(usize, usize, u32, u32) -> i32 {
    move |c, b, x, y| {
        let mut s = seed
            .wrapping_add((c as u32).wrapping_mul(0x9e37_79b1))
            .wrapping_add((b as u32).wrapping_mul(0x85eb_ca77))
            .wrapping_add(x.wrapping_mul(0x27d4_eb2f))
            .wrapping_add(y.wrapping_mul(0x1656_67b1));
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        match mode {
            // dense nonzero positive
            0 => (s % 2000) as i32 + 1,
            // sparse mixed-sign: zeroed 8x8-aligned regions for insignificance
            2 if (x / 8 + y / 8 + b as u32).is_multiple_of(3) => 0,
            2 => {
                let m = (s % 2048) as i32;
                if s & 0x10000 != 0 { -m } else { m }
            }
            // dense mixed-sign
            _ => {
                let m = (s % 2048) as i32;
                if s & 0x10000 != 0 { -m } else { m }
            }
        }
    }
}

// ============================== emit ========================================
fn bit_len(v: u32) -> u8 {
    (32 - v.leading_zeros()).min(32) as u8
}

fn emit_stream(spec: &Spec) -> Vec<u8> {
    let nc = spec.comps.len();
    let coef = gen_coef(0x5eed_1234, spec.content);
    let geo = Geo::compute(
        spec.w,
        spec.h,
        &spec.comps,
        spec.dh as u32,
        spec.dv as u32,
        spec.sd as u32,
        spec.cw as u32,
        spec.hsl.max(1) as u32,
        &coef,
    );
    let mut w = W::new();
    w.u16(0xff10); // SOC
    // CAP
    w.u16(0xff50);
    w.u16(4);
    for i in 0..9 {
        w.bit(((spec.caps >> i) & 1) as u32);
    }
    w.align();
    // PIH
    w.u16(0xff12);
    w.u16(26);
    let lcod_pos = w.out.len();
    w.u32(0);
    w.u16(spec.ppih);
    w.u16(spec.plev);
    w.u16(spec.w as u16);
    w.u16(spec.h as u16);
    w.u16(spec.cw);
    w.u16(spec.hsl);
    w.u8(nc as u8);
    w.u8(GROUP as u8);
    w.u8(SIG_GROUP as u8);
    w.u8(spec.bw);
    w.u8(spec.fq << 4 | 4); // Fq|Br
    w.u8(spec.cpih); // Fslc|Ppoc|Cpih
    w.u8(spec.dh << 4 | spec.dv); // Nlx|Nly
    let lh = spec.lh || !geo.short_hdr;
    w.u8((lh as u8) << 7 | 1u8 << 6 | spec.qpih << 4 | spec.fs << 2 | spec.rm);
    // CDT
    w.u16(0xff13);
    w.u16(2 * nc as u16 + 2);
    for &(sx, sy) in &spec.comps {
        w.u8(spec.depth);
        w.u8(sx << 4 | sy);
    }
    // WGT: gain/priority per existing global band
    let gains: Vec<(u8, u8)> = (0..geo.bands_all)
        .map(|b| {
            if geo.global[b].is_none() {
                return (0, 0);
            }
            // LL band priority 0 keeps gtli 0 under Qp=0; other bands get
            // spread values so per-precinct Qp exercises truncation.
            let v = (b * 7) % 16;
            (0u8, v as u8)
        })
        .collect();
    w.u16(0xff14);
    w.u16(2 * geo.bands_exist as u16 + 2);
    for (b, &(gain, priority)) in gains.iter().enumerate() {
        if geo.global[b].is_some() {
            w.u8(gain);
            w.u8(priority);
        }
    }
    // optional markers
    if spec.sd > 0 {
        w.u16(0xff17); // CWD
        w.u16(3);
        w.u8(spec.sd);
    }
    if let Some(nlt) = spec.nlt {
        w.u16(0xff16);
        match nlt {
            Nlt::Quad { sigma, alpha } => {
                w.u16(5);
                w.u8(1);
                w.u16((sigma as u16) << 15 | (alpha & 0x7fff));
            }
            Nlt::Ext { t1, t2, e } => {
                w.u16(12);
                w.u8(2);
                w.u32(t1);
                w.u32(t2);
                w.u8(e);
            }
        }
    }
    if let Some((cf, e1, e2)) = spec.cts {
        w.u16(0xff18);
        w.u16(4);
        w.u8(cf & 0x0f); // reserved|Cf
        w.u8(e1 << 4 | e2);
    }
    if let Some(crg) = spec.crg {
        w.u16(0xff19);
        w.u16(2 + 4 * nc as u16);
        for &(x, y) in crg.iter().take(nc) {
            w.u16(x);
            w.u16(y);
        }
    }
    if let Some(com) = &spec.com {
        w.u16(0xff15);
        w.u16(4 + com.len() as u16);
        w.u16(0); // Tcom
        for &b in com {
            w.u8(b);
        }
    }
    // slices
    let per_slice = spec.hsl.max(1) as u32;
    let mut qp_idx = 0usize;
    for s in 0..geo.slices {
        w.u16(0xff20); // SLH
        w.u16(4);
        w.u16(s as u16);
        let last = s == geo.slices - 1;
        let lines = if last {
            geo.line_num - s * per_slice
        } else {
            per_slice
        };
        for ln in 0..lines {
            for col in 0..geo.col_num {
                let last_line = last && ln == lines - 1;
                let last_col = col == geo.col_num - 1;
                let kind = match (last_line, last_col) {
                    (true, true) => P_LAST,
                    (true, false) => P_LAST_NORMAL,
                    (false, true) => P_NORMAL_LAST,
                    _ => P_NORMAL,
                };
                let qp = spec.qp[qp_idx % spec.qp.len()];
                let rp = spec.rp[qp_idx % spec.rp.len()];
                qp_idx += 1;
                emit_precinct(
                    &mut w,
                    spec,
                    &geo,
                    &gains,
                    s * per_slice + ln,
                    col,
                    kind,
                    qp,
                    rp,
                    !lh,
                );
            }
        }
    }
    w.u16(0xff11); // EOC
    let total = w.out.len() as u32;
    w.out[lcod_pos..lcod_pos + 4].copy_from_slice(&total.to_be_bytes());
    w.out
}

#[allow(clippy::too_many_arguments)]
fn emit_precinct(
    w: &mut W,
    spec: &Spec,
    geo: &Geo,
    gains: &[(u8, u8)],
    gline: u32,
    col: u32,
    kind: usize,
    qp: u8,
    rp: u8,
    short_hdr: bool,
) {
    let info = &geo.info[kind];
    let mut body = W::new(); // packet section after coding modes
    for (pi, pkt) in geo.packets.iter().enumerate() {
        // active band-lines for this packet in this precinct
        let mut act = Vec::new();
        for gi in pkt.start..pkt.stop {
            if let Some((c, b)) = geo.global[gi]
                && pkt.line < info[c][b].h
            {
                act.push((gi, c, b));
            }
        }
        if act.is_empty() {
            continue;
        }
        let raw = spec.raw_pkts.contains(&pi);
        let mut sw = W::new(); // significance bits
        let mut gw = W::new(); // gcli section
        let mut dw = W::new(); // data
        let mut kw = W::new(); // sign bits (Fs=1)
        for &(gi, c, b) in &act {
            let bi = info[c][b];
            let band = geo.comps[c].bands[b];
            let (gain, pri) = gains[gi];
            let gtli = truncation(gain, pri, qp, rp);
            let row = gline * band.lines + pkt.line;
            let x0 = col * geo.info[P_NORMAL][c][b].w;
            // gclis per group from stored magnitudes
            let ng = bi.gcli as usize;
            let mut gclis = vec![0u8; ng];
            let s_at = |i: u32| -> i32 {
                if i < bi.w {
                    geo.coef[c][b][(row * band.w + x0 + i) as usize]
                } else {
                    0
                }
            };
            for (g, gcli) in gclis.iter_mut().enumerate().take(ng) {
                let mut t = 0u8;
                for l in 0..GROUP {
                    let m = s_at(g as u32 * GROUP + l).unsigned_abs();
                    assert!(m < 2048, "stored magnitude must stay < 2^11");
                    t = t.max(bit_len(m));
                }
                assert!(gtli + t <= 15);
                *gcli = gtli + t;
            }
            // significance bits (only for SIGNIFICANCE-coded bands, non-raw)
            let sig_mode = spec.sig_bands.contains(&gi);
            if !raw && sig_mode {
                for sgi in 0..bi.sig {
                    let lo = sgi * SIG_GROUP;
                    let hi = ((sgi + 1) * SIG_GROUP).min(bi.gcli);
                    let insignificant = (lo..hi).all(|i| gclis[i as usize] <= gtli);
                    sw.bit(insignificant as u32);
                }
            }
            // gcli section
            if raw {
                for &g in &gclis {
                    gw.nibble(g);
                }
            } else if sig_mode {
                for sgi in 0..bi.sig {
                    let lo = sgi * SIG_GROUP;
                    let hi = ((sgi + 1) * SIG_GROUP).min(bi.gcli);
                    if (lo..hi).any(|i| gclis[i as usize] > gtli) {
                        for i in lo..hi {
                            gw.unary((gclis[i as usize] - gtli) as u32);
                        }
                    }
                }
            } else {
                for &g in &gclis {
                    gw.unary((g - gtli) as u32);
                }
            }
            // data section
            for (g, &gcli) in gclis.iter().enumerate().take(ng) {
                let t = gcli - gtli;
                if t == 0 {
                    continue;
                }
                let lanes: [i32; 4] = core::array::from_fn(|l| s_at(g as u32 * GROUP + l as u32));
                if spec.fs == 0 {
                    let nib = lanes
                        .iter()
                        .enumerate()
                        .fold(0u8, |a, (l, &v)| a | (((v < 0) as u8) << l));
                    dw.nibble(nib);
                }
                for k in (0..t).rev() {
                    let nib = lanes.iter().enumerate().fold(0u8, |a, (l, &v)| {
                        a | ((((v.unsigned_abs() >> k) & 1) as u8) << l)
                    });
                    dw.nibble(nib);
                }
            }
            // separate sign packet (Fs != 0): one bit per nonzero stored value
            if spec.fs != 0 {
                for i in 0..bi.w {
                    if s_at(i) != 0 {
                        kw.bit((s_at(i) < 0) as u32);
                    }
                }
            }
        }
        // assemble packet: header then sections with alignment
        if !raw {
            sw.align();
            gw.align();
        } else {
            gw.align();
        }
        dw.align();
        kw.align();
        let gcli_len = gw.out.len() as u32;
        let data_len = dw.out.len() as u32;
        let sign_len = if spec.fs != 0 { kw.out.len() as u32 } else { 0 };
        if short_hdr {
            assert!(data_len < 32768 && gcli_len < 8192 && sign_len < 2048);
            body.u8(((raw as u8) << 7) | ((data_len >> 8) & 0x7f) as u8);
            body.u8(data_len as u8);
            body.u8((gcli_len >> 5) as u8);
            body.u8(((gcli_len & 0x1f) << 3 | (sign_len >> 8) & 0x07) as u8);
            body.u8(sign_len as u8);
        } else {
            assert!(data_len < (1 << 20) && gcli_len < (1 << 20) && sign_len < (1 << 15));
            body.u8(((raw as u8) << 7) | ((data_len >> 13) & 0x7f) as u8);
            body.u8((data_len >> 5) as u8);
            body.u8((((data_len & 0x1f) << 3) | ((gcli_len >> 17) & 0x07)) as u8);
            body.u8((gcli_len >> 9) as u8);
            body.u8((gcli_len >> 1) as u8);
            body.u8((((gcli_len & 0x1) << 7) | ((sign_len >> 8) & 0x7f)) as u8);
            body.u8(sign_len as u8);
        }
        if !raw {
            body.out.extend_from_slice(&sw.out);
            // significance section is before gcli measurement: it sits
            // between packet header and gcli_len region in the stream.
        }
        body.out.extend_from_slice(&gw.out);
        body.out.extend_from_slice(&dw.out);
        if spec.fs != 0 {
            body.out.extend_from_slice(&kw.out);
        }
    }
    // precinct header: Lprc counts packet bytes after coding modes
    w.u24(body.out.len() as u32);
    w.u8(qp);
    w.u8(rp);
    for b in 0..geo.bands_all {
        if geo.global[b].is_some() {
            let mode = if spec.sig_bands.contains(&b) {
                2u8
            } else {
                0u8
            };
            w.bits(mode as u64, 2);
        }
    }
    w.align();
    w.out.extend_from_slice(&body.out);
}

// ============================== patching ====================================
// Insert `payload` right after the WGT segment of a C-encoded stream and fix
// Lcod. Optionally rewrite CAP capability bits, Cpih, and Cw.
fn find_marker(stream: &[u8], code: u16) -> Option<usize> {
    let mut i = 0;
    while i + 1 < stream.len() {
        let m = u16::from_be_bytes([stream[i], stream[i + 1]]);
        if m == code {
            return Some(i);
        }
        // markers with a length field: skip 2 + len; SOC has none
        if m == 0xff10 {
            i += 2;
        } else if i + 3 < stream.len() && (0xff12..=0xff20).contains(&m) {
            let l = u16::from_be_bytes([stream[i + 2], stream[i + 3]]) as usize;
            i += 2 + l;
        } else {
            i += 2; // precinct data: bail to linear scan
        }
    }
    None
}

fn patch_stream(stream: &[u8], ops: Vec<Patcher>) -> Vec<u8> {
    let mut s = stream.to_vec();
    // apply in-place byte patches first; marker inserts go after WGT below
    for op in &ops {
        match op {
            Patcher::Cpih(v) => {
                let pih = find_marker(&s, 0xff12).unwrap();
                s[pih + 25] = (s[pih + 25] & 0xf0) | v;
            }
            Patcher::Caps(mask) => {
                let cap = find_marker(&s, 0xff50).unwrap();
                let l = u16::from_be_bytes([s[cap + 2], s[cap + 3]]) as usize;
                let mut seg = vec![0xff, 0x50, 0, 4];
                let mut bits = 0u16;
                for i in 0..9 {
                    if (mask >> i) & 1 != 0 {
                        bits |= 0x8000 >> i;
                    }
                }
                seg.extend_from_slice(&bits.to_be_bytes());
                s.splice(cap..cap + 2 + l, seg);
            }
            _ => {}
        }
    }
    // recompute insert point after CAP splice may have moved it
    let wgt = find_marker(&s, 0xff14).unwrap();
    let insert_at = wgt + 2 + u16::from_be_bytes([s[wgt + 2], s[wgt + 3]]) as usize;
    let mut payload = Vec::new();
    for op in &ops {
        if let Patcher::Insert(b) = op {
            payload.extend_from_slice(b);
        }
    }
    s.splice(insert_at..insert_at, payload.iter().copied());
    // fix Lcod
    let pih = find_marker(&s, 0xff12).unwrap();
    let total = s.len() as u32;
    s[pih + 4..pih + 8].copy_from_slice(&total.to_be_bytes());
    s
}

enum Patcher {
    Insert(Vec<u8>),
    Cpih(u8),
    Caps(u16),
}

fn nlt_marker(nlt: Nlt) -> Vec<u8> {
    let mut w = W::new();
    w.u16(0xff16);
    match nlt {
        Nlt::Quad { sigma, alpha } => {
            w.u16(5);
            w.u8(1);
            w.u16((sigma as u16) << 15 | (alpha & 0x7fff));
        }
        Nlt::Ext { t1, t2, e } => {
            w.u16(12);
            w.u8(2);
            w.u32(t1);
            w.u32(t2);
            w.u8(e);
        }
    }
    w.out
}

fn cts_marker(cf: u8, e1: u8, e2: u8) -> Vec<u8> {
    let mut w = W::new();
    w.u16(0xff18);
    w.u16(4);
    w.u8(cf & 0x0f);
    w.u8(e1 << 4 | e2);
    w.out
}

fn crg_marker(coords: &[(u16, u16)]) -> Vec<u8> {
    let mut w = W::new();
    w.u16(0xff19);
    w.u16(2 + 4 * coords.len() as u16);
    for &(x, y) in coords {
        w.u16(x);
        w.u16(y);
    }
    w.out
}

// ============================== oracle harness ==============================
fn rust_decode(
    stream: &[u8],
    proxy: ProxyMode,
    msb: bool,
    pad: usize,
    threads: usize,
) -> Result<[Vec<u8>; 4]> {
    let mut d = Decoder::new(
        stream,
        DecoderConfig {
            output_format: jpeg_xs::DecoderOutputFormat::Planar,
            proxy,
            msb_aligned: msb,
            threads,
        },
    )?;
    let l = d.layout();
    if l.bit_depth <= 8 {
        let mut p: [Vec<u8>; 4] = core::array::from_fn(|c| {
            vec![0xa5; (l.planes[c].width as usize + pad) * l.planes[c].height as usize]
        });
        let strides = l.planes.map(|p| p.width as usize + pad);
        let views = p.each_mut().map(|v| v.as_mut_slice());
        let [a, b, c, e] = views;
        d.decode_raw(
            stream,
            PlanesMut::U8([
                (a, strides[0]),
                (b, strides[1]),
                (c, strides[2]),
                (e, strides[3]),
            ]),
        )?;
        Ok(p)
    } else {
        let mut p: [Vec<u16>; 4] = core::array::from_fn(|c| {
            vec![0xa5a5; (l.planes[c].width as usize + pad) * l.planes[c].height as usize]
        });
        let strides = l.planes.map(|p| p.width as usize + pad);
        let [a, b, c, e] = p.each_mut().map(|v| v.as_mut_slice());
        d.decode_raw(
            stream,
            PlanesMut::U16([
                (a, strides[0]),
                (b, strides[1]),
                (c, strides[2]),
                (e, strides[3]),
            ]),
        )?;
        Ok(p.map(|p| p.iter().flat_map(|x| x.to_ne_bytes()).collect()))
    }
}

const PAD: usize = 7;

// Outcome of a valid-stream cell: either exact pixel identity under every
// oracle configuration, or the stream is a legal fixture that the C oracle
// itself cannot decode deterministically (evidence string attached).
enum Verdict {
    Identity,
    Blocked(String),
}

fn preserve_fixture(path: &std::path::Path, bytes: &[u8]) {
    if path.exists() {
        if std::fs::read(path).expect("read old fixture") == bytes {
            return;
        }
        let mut backup = path.as_os_str().to_os_string();
        backup.push(format!(
            ".bak-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::rename(path, backup).expect("preserve old fixture");
    }
    std::fs::write(path, bytes).expect("write fixture");
}

fn fnv1a64(data: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

// Repeated C decodes against the first scalar result; returns one
// "rep=<desc> plane=p byte=i a=X b=Y" clause per disagreeing repetition.
fn oracle_evidence(stream: &[u8], proxy: u32, msb: bool, base: &[Vec<u8>; 4]) -> String {
    let mut out = String::new();
    for (rep, th, all) in [
        (1usize, 1u32, false),
        (2, 8, true),
        (3, 1, false),
        (4, 8, true),
    ] {
        let Ok(d) = zenjpegxs_cref::decode(stream, th, all, proxy, msb, PAD as u32) else {
            out.push_str(&format!(" rep{rep}(c{th})=err"));
            continue;
        };
        for (p, base_plane) in base.iter().enumerate().take(d.count) {
            if d.planes[p] != *base_plane {
                let i = d.planes[p]
                    .iter()
                    .zip(base_plane)
                    .position(|(a, b)| a != b)
                    .unwrap_or(0);
                out.push_str(&format!(
                    " rep{rep}(c{th}{}) plane={p} byte={i} a={:?} b={:?};",
                    if all { "/all" } else { "" },
                    base_plane.get(i),
                    d.planes[p].get(i)
                ));
                break;
            }
        }
    }
    out
}

fn compare(
    name: &str,
    stream: &[u8],
    proxies: &[(ProxyMode, u32)],
    msbs: &[bool],
) -> std::result::Result<Verdict, String> {
    if let Ok(dir) = std::env::var("XS_DUMP") {
        std::fs::create_dir_all(&dir).expect("dump dir");
        preserve_fixture(
            &std::path::Path::new(&dir).join(format!("{name}.jxs")),
            stream,
        );
    }
    for &(proxy, pid) in proxies {
        for &msb in msbs {
            let c1 = zenjpegxs_cref::decode(stream, 1, false, pid, msb, PAD as u32)
                .map_err(|e| format!("{name}: C decode error {e:x} proxy={pid} msb={msb}"))?;
            let c8 = zenjpegxs_cref::decode(stream, 8, true, pid, msb, PAD as u32)
                .map_err(|e| format!("{name}: C ALL decode error {e:x} proxy={pid} msb={msb}"))?;
            if c8.planes != c1.planes {
                let ev = oracle_evidence(stream, pid, msb, &c1.planes);
                return Ok(Verdict::Blocked(format!(
                    "{name}: oracle-blocked proxy={pid} msb={msb} len={} fnv={:016x}:{}",
                    stream.len(),
                    fnv1a64(stream),
                    ev
                )));
            }
            if name.starts_with("rctfb-") || name.starts_with("tetrixfb-") {
                let evidence = oracle_evidence(stream, pid, msb, &c1.planes);
                if !evidence.is_empty() {
                    return Ok(Verdict::Blocked(format!(
                        "{name}: repeated C decodes differ:{evidence}"
                    )));
                }
            }
            for t in [1usize, 4] {
                let ours = std::panic::catch_unwind(|| rust_decode(stream, proxy, msb, PAD, t))
                    .map_err(|_| format!("{name}: Rust panic proxy={pid} msb={msb} t={t}"))?
                    .map_err(|e| format!("{name}: Rust decode {e} proxy={pid} msb={msb} t={t}"))?;
                for (p, plane) in ours.iter().enumerate().take(c1.count) {
                    if *plane != c1.planes[p] {
                        let i = plane
                            .iter()
                            .zip(&c1.planes[p])
                            .position(|(a, b)| a != b)
                            .unwrap_or(plane.len().min(c1.planes[p].len()));
                        return Err(format!(
                            "{name}: proxy={pid} msb={msb} t={t} plane={p} first byte={i} Rust {:?} C {:?}",
                            plane.get(i),
                            c1.planes[p].get(i)
                        ));
                    }
                }
            }
        }
    }
    Ok(Verdict::Identity)
}

// C must reject; the Rust outcome classifies the result:
//   Rust rejects  -> agreeing rejection (counted separately from identity)
//   Rust accepts  -> C/Rust divergence note (gate failure until product fix)
//   Rust panics   -> robustness failure
fn expect_c_reject(name: &str, stream: &[u8]) -> std::result::Result<Option<String>, String> {
    if let Ok(dir) = std::env::var("XS_DUMP") {
        std::fs::create_dir_all(&dir).expect("dump dir");
        preserve_fixture(
            &std::path::Path::new(&dir).join(format!("{name}.jxs")),
            stream,
        );
    }
    let Err(ce) = zenjpegxs_cref::decode(stream, 1, false, 0, false, PAD as u32) else {
        return Err(format!("{name}: C accepted stream expected to fail"));
    };
    match std::panic::catch_unwind(|| rust_decode(stream, ProxyMode::Full, false, PAD, 1)) {
        Err(_) => Err(format!("{name}: Rust panicked on reject-path stream")),
        Ok(Err(_)) => Ok(None),
        Ok(Ok(_)) => Ok(Some(format!("{name}: C rejects ({ce:x}), Rust accepts"))),
    }
}

// ============================== C-encoded bases =============================
fn c_base(width: u32, height: u32, depth: u8, format: u32, comps: usize) -> Vec<u8> {
    // [w,h,depth,format,bpp_n,bpp_d,dv,dh,slice_h,uniform,rc,signs,sig,vp,
    //  raw_off,cap_compat,lossless,msb,cpih,lowcpu,threads,slice_pkt,prof,lev,all]
    let cfg: [u32; 25] = [
        width,
        height,
        depth as u32,
        format,
        8,
        1,
        1,
        1,
        height,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
    ];
    let mut planes: [Vec<u8>; 4] = Default::default();
    let mut state = 0x1234_5678u32;
    let bytes = if depth <= 8 { 1 } else { 2 };
    for p in planes.iter_mut().take(comps) {
        *p = vec![0u8; (width * height) as usize * bytes];
        for y in 0..height {
            for x in 0..width {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let v = (x * 3 + y * 7 + (state % 29)) & ((1 << depth) - 1);
                if bytes == 1 {
                    p[(y * width + x) as usize] = v as u8;
                } else {
                    // LSB-aligned u16 samples (msb_aligned=0 in cfg)
                    p[(y * width + x) as usize * 2..(y * width + x) as usize * 2 + 2]
                        .copy_from_slice(&(v as u16).to_ne_bytes());
                }
            }
        }
    }
    zenjpegxs_cref::encode(&cfg, &planes, [width; 4]).expect("C encode must succeed")
}

// ============================== cases =======================================
const F444: &[(u8, u8)] = &[(1, 1), (1, 1), (1, 1)];
const F4: &[(u8, u8)] = &[(1, 1), (1, 1), (1, 1), (1, 1)];
const FULL: &[(ProxyMode, u32)] = &[(ProxyMode::Full, 0)];
const FULL_HALF: &[(ProxyMode, u32)] = &[(ProxyMode::Full, 0), (ProxyMode::Half, 1)];

#[derive(Default)]
struct Tally {
    total: usize,          // executed cells
    identity: usize,       // valid streams pixel-identical under all oracle modes
    rejected: usize,       // agreeing C/Rust rejections
    blocked: Vec<String>,  // legal streams the C oracle decodes nondeterministically
    failures: Vec<String>, // C/Rust disagreements (gate stays red until fixed)
}

fn gate(t: &mut Tally, name: &str, stream: Vec<u8>, proxies: &[(ProxyMode, u32)], msbs: &[bool]) {
    t.total += 1;
    if let Ok(f) = std::env::var("XS_ONLY")
        && !name.contains(&f)
    {
        t.total -= 1;
        return;
    }
    match compare(name, &stream, proxies, msbs) {
        Ok(Verdict::Identity) => t.identity += 1,
        Ok(Verdict::Blocked(e)) => t.blocked.push(e),
        Err(e) => t.failures.push(e),
    }
}

#[test]
#[cfg(feature = "zencodec")]
fn shared_incremental_packs_components_with_different_slice_row_ranges() {
    let mut spec = base_spec(64, 32, F444);
    spec.sd = 1;
    spec.hsl = 4;
    spec.fq = 8;
    spec.bw = 20;
    spec.caps = 1 << 5;
    let stream = emit_stream(&spec);
    let config = jpeg_xs::codec::DecoderConfig::default().with_rgb_components();
    zencodec_testkit::check_incremental_contract(config, &stream).unwrap();
}

#[test]
fn special_streams() {
    let mut t = Tally::default();
    macro_rules! run {
        ($name:expr, $stream:expr, $proxies:expr) => {
            gate(
                &mut t,
                &$name.to_string(),
                $stream,
                $proxies,
                &[false, true],
            )
        };
    }
    // C must reject; Rust reject = agreeing rejection, Rust accept = failure
    macro_rules! creject {
        ($name:expr, $stream:expr) => {{
            let name: String = $name.to_string();
            t.total += 1;
            if std::env::var("XS_ONLY").is_ok_and(|f| !name.contains(&f)) {
                t.total -= 1;
            } else {
                match expect_c_reject(&name, &$stream) {
                    Err(e) => t.failures.push(e),
                    Ok(Some(note)) => t.failures.push(note),
                    Ok(None) => t.rejected += 1,
                }
            }
        }};
    }

    // ---------------- Sd (non-decomposed components, CWD) ----------------
    // caps bit5 = component-dependent wavelet decomposition support.
    for (name, mut spec) in [
        ("sd-3c-dv0h1-sd1", {
            let mut s = base_spec(64, 32, F444);
            s.dv = 0;
            s.sd = 1;
            s
        }),
        ("sd-3c-dv1h1-sd1-sy1", {
            let mut s = base_spec(64, 32, F444);
            s.sd = 1;
            s
        }),
        ("sd-3c-dv1h1-sd2", {
            let mut s = base_spec(64, 32, F444);
            s.sd = 2;
            s
        }),
        ("sd-4c-dv1h1-sd1", {
            let mut s = base_spec(64, 32, F4);
            s.sd = 1;
            s
        }),
        ("sd-3c-dv2h2-sd2", {
            let mut s = base_spec(64, 32, F444);
            s.dv = 2;
            s.dh = 2;
            s.sd = 2;
            s
        }),
        ("sd-3c-raw", {
            let mut s = base_spec(64, 32, F444);
            s.sd = 1;
            s.raw_pkts = vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
            s
        }),
        ("sd-3c-fs1", {
            let mut s = base_spec(64, 32, F444);
            s.sd = 1;
            s.fs = 1;
            s
        }),
        ("sd-3c-sig", {
            let mut s = base_spec(64, 32, F444);
            s.sd = 1;
            s.content = 2; // sparse -> insignificant groups appear
            s.sig_bands = vec![1, 2];
            s
        }),
        ("sd-3c-qp", {
            let mut s = base_spec(64, 32, F444);
            s.sd = 1;
            s.qp = vec![0, 1, 2, 3];
            s
        }),
        ("sd-3c-qpih1", {
            let mut s = base_spec(64, 32, F444);
            s.sd = 1;
            s.qpih = 1;
            s
        }),
        ("sd-3c-dv1h3-sd1", {
            let mut s = base_spec(96, 32, F444);
            s.dh = 3;
            s.sd = 1;
            s
        }),
        ("sd-3c-deep12", {
            let mut s = base_spec(64, 32, F444);
            s.sd = 1;
            s.depth = 12;
            s.bw = 12;
            s
        }),
        ("sd-3c-bw20", {
            let mut s = base_spec(64, 32, F444);
            s.sd = 1;
            s.depth = 10;
            s.bw = 20;
            s.fq = 8;
            s.ppih = 0x3240; // main profile
            s
        }),
    ] {
        spec.caps |= 1 << 5;
        if !spec.raw_pkts.is_empty() {
            spec.caps |= 1 << 8;
        }
        run!(name, emit_stream(&spec), FULL);
    }
    // Subsampled Sd components supported by the C format table (422/420).
    // The oracle uses decoder_init geometry because the fast scan reports full-size Sd planes.
    for (name, spec) in [
        ("sd-3c-dv1h1-sd1-422", {
            let mut s = base_spec(64, 32, &[(1, 1), (2, 1), (2, 1)]);
            s.sd = 1;
            s
        }),
        ("sd-3c-dv1h1-sd1-420", {
            let mut s = base_spec(64, 32, &[(1, 1), (2, 2), (2, 2)]);
            s.sd = 1;
            s
        }),
    ] {
        let mut spec = spec;
        spec.caps |= 1 << 5;
        run!(name, emit_stream(&spec), FULL);
    }
    // sd == comps_num is rejected by the C scan (ParseHeader.c "Sd >= comps_num").
    // Baseline product finding: Rust currently accepts; fix is coordinator-owned.
    {
        let mut s = base_spec(32, 16, F444);
        s.sd = 3;
        s.caps |= 1 << 5;
        creject!("sd-all-comps", emit_stream(&s));
    }
    // An Sd comp with Sy=2 whose sampling set matches no entry in C's
    // get_format_from_params() (it ignores Sd): probe passes but
    // dec_init_common rejects COLOUR_FORMAT_INVALID (silent InvalidBitstream).
    // C-side coverage limit; Rust outcome is recorded.
    {
        let mut s = base_spec(64, 32, &[(1, 1), (1, 1), (1, 2)]);
        s.sd = 1;
        s.caps |= 1 << 5;
        creject!("sd-3c-dv1h1-sd1-sy2", emit_stream(&s));
    }

    // ---------------- multi-column precincts (Cw > 0) ----------------
    for (name, spec) in [
        ("cols-cw4", {
            let mut s = base_spec(256, 32, F444);
            s.cw = 4; // cs = 8*4*1*2 = 64 -> 4 columns
            s
        }),
        ("cols-cw4-odd", {
            let mut s = base_spec(200, 32, F444);
            s.cw = 4; // last column remainder
            s
        }),
        ("cols-cw2-slices", {
            let mut s = base_spec(192, 32, F444);
            s.cw = 2; // cs = 32 -> 6 columns
            s.hsl = 1; // 4 precinct lines -> 4 slices
            s
        }),
        ("cols-cw4-dv2", {
            let mut s = base_spec(256, 32, F444);
            s.cw = 4;
            s.dv = 2;
            s.dh = 2;
            s
        }),
        ("cols-cw4-raw", {
            let mut s = base_spec(256, 32, F444);
            s.cw = 4;
            s.raw_pkts = vec![0, 1];
            s.caps |= 1 << 8;
            s
        }),
        ("cols-cw4-fs1", {
            let mut s = base_spec(256, 32, F444);
            s.cw = 4;
            s.fs = 1;
            s
        }),
        ("cols-cw4-sig", {
            let mut s = base_spec(256, 32, F444);
            s.cw = 4;
            s.content = 2;
            s.sig_bands = vec![0, 1, 2, 3];
            s
        }),
        ("cols-cw4-sd1", {
            let mut s = base_spec(256, 32, F444);
            s.cw = 4;
            s.sd = 1;
            s.caps |= 1 << 5;
            s
        }),
        ("cols-cw4-deep12", {
            let mut s = base_spec(256, 32, F444);
            s.cw = 4;
            s.depth = 12;
            s.bw = 12;
            s
        }),
        ("cols-lh", {
            let mut s = base_spec(256, 32, F444);
            s.cw = 4;
            s.lh = true; // long packet headers
            s
        }),
        ("cols-cw4-com", {
            let mut s = base_spec(256, 32, F444);
            s.cw = 4;
            s.com = Some(b"special stream comment".to_vec());
            s
        }),
    ] {
        let dv = spec.dv as u32;
        let proxies: &[(ProxyMode, u32)] = if spec.sd > 0 {
            FULL
        } else if dv >= 2 {
            &[
                (ProxyMode::Full, 0),
                (ProxyMode::Half, 1),
                (ProxyMode::Quarter, 2),
            ]
        } else {
            FULL_HALF
        };
        run!(name, emit_stream(&spec), proxies);
    }

    // ---------------- NLT markers on real C streams ----------------
    let base8 = c_base(64, 32, 8, 4, 3); // YUV444 8-bit
    let base12 = c_base(64, 32, 12, 4, 3); // YUV444 12-bit
    for (name, stream) in [
        (
            "nlt-quad-s0-a20000",
            patch_stream(
                &base8,
                vec![
                    Patcher::Insert(nlt_marker(Nlt::Quad {
                        sigma: 0,
                        alpha: 20000,
                    })),
                    Patcher::Caps(1 << 2),
                ],
            ),
        ),
        (
            "nlt-quad-s1-a30000",
            patch_stream(
                &base8,
                vec![
                    Patcher::Insert(nlt_marker(Nlt::Quad {
                        sigma: 1,
                        alpha: 30000,
                    })),
                    Patcher::Caps(1 << 2),
                ],
            ),
        ),
        (
            "nlt-quad-s1-a4000",
            patch_stream(
                &base8,
                vec![
                    Patcher::Insert(nlt_marker(Nlt::Quad {
                        sigma: 1,
                        alpha: 4000,
                    })),
                    Patcher::Caps(1 << 2),
                ],
            ),
        ),
        (
            "nlt-quad-12bit",
            patch_stream(
                &base12,
                vec![
                    Patcher::Insert(nlt_marker(Nlt::Quad {
                        sigma: 0,
                        alpha: 21000,
                    })),
                    Patcher::Caps(1 << 2),
                ],
            ),
        ),
        (
            "nlt-ext-8bit",
            patch_stream(
                &base8,
                vec![
                    Patcher::Insert(nlt_marker(Nlt::Ext {
                        t1: 60_000,
                        t2: 300_000,
                        e: 6,
                    })),
                    Patcher::Caps(1 << 3),
                ],
            ),
        ),
        (
            "nlt-ext-12bit",
            patch_stream(
                &base12,
                vec![
                    Patcher::Insert(nlt_marker(Nlt::Ext {
                        t1: 100_000,
                        t2: 800_000,
                        e: 4,
                    })),
                    Patcher::Caps(1 << 3),
                ],
            ),
        ),
    ] {
        run!(name, stream, FULL_HALF);
    }

    // ---------------- Star-Tetrix (Cpih=3 + CTS + CRG) ----------------
    let base4c = c_base(64, 32, 8, 5, 4);
    for (name, cf, ct, e1, e2) in [
        ("tetrix-ct0-cf0-e00", 0u8, 0u8, 0u8, 0u8),
        ("tetrix-ct0-cf1-e00", 1, 0, 0, 0),
        ("tetrix-ct0-cf3-e00", 3, 0, 0, 0),
        ("tetrix-ct1-cf0-e00", 0, 1, 0, 0),
        ("tetrix-ct1-cf1-e12", 1, 1, 1, 2),
        ("tetrix-ct1-cf3-e21", 3, 1, 2, 1),
    ] {
        let crg: Vec<(u16, u16)> = if ct == 0 {
            vec![(0, 0), (0x8000, 0), (0, 0x8000), (0x8000, 0x8000)]
        } else {
            vec![(0x8000, 0), (0, 0), (0x8000, 0x8000), (0, 0x8000)]
        };
        let stream = patch_stream(
            &base4c,
            vec![
                Patcher::Cpih(3),
                Patcher::Insert(cts_marker(cf, e1, e2)),
                Patcher::Insert(crg_marker(&crg)),
                Patcher::Caps(1 << 1),
            ],
        );
        run!(name, stream, FULL);
    }
    // tetrix + NLT exercises the whole-frame NLT path of decode_final
    {
        let crg = vec![(0, 0), (0x8000, 0), (0, 0x8000), (0x8000, 0x8000)];
        let stream = patch_stream(
            &base4c,
            vec![
                Patcher::Cpih(3),
                Patcher::Insert(cts_marker(0, 0, 0)),
                Patcher::Insert(crg_marker(&crg)),
                Patcher::Insert(nlt_marker(Nlt::Quad {
                    sigma: 0,
                    alpha: 15000,
                })),
                Patcher::Caps(1 << 1 | 1 << 2),
            ],
        );
        run!("tetrix-ct0-cf0-nlt", stream, FULL);
    }

    // ------------- whole-frame Cpih at >8-bit, both alignments -------------
    // For hdr_Cpih != 0 the C decoder writes output pixels through
    // nlt_inverse_transform (whole-frame), which ignores the
    // output_bit_depth_msb_aligned API option; the Rust decoder honors
    // msb_aligned there. The msb=true cells below are expected baseline
    // failures on this base (product fix is coordinator-owned) and stay in
    // the failing gate; they must pass after integration.
    for (name, depth, ct, cf, e1, e2) in [
        ("tetrix-ct0-cf0-d10", 10u8, 0u8, 0u8, 0u8, 0u8),
        ("tetrix-ct1-cf1-e12-d10", 10, 1, 1, 1, 2),
        ("tetrix-ct0-cf1-d12", 12, 0, 1, 0, 0),
        ("tetrix-ct1-cf3-e21-d12", 12, 1, 3, 2, 1),
    ] {
        let base = c_base(64, 32, depth, 5, 4);
        let crg: Vec<(u16, u16)> = if ct == 0 {
            vec![(0, 0), (0x8000, 0), (0, 0x8000), (0x8000, 0x8000)]
        } else {
            vec![(0x8000, 0), (0, 0), (0x8000, 0x8000), (0, 0x8000)]
        };
        let stream = patch_stream(
            &base,
            vec![
                Patcher::Cpih(3),
                Patcher::Insert(cts_marker(cf, e1, e2)),
                Patcher::Insert(crg_marker(&crg)),
                Patcher::Caps(1 << 1),
            ],
        );
        run!(name, stream, FULL);
    }
    // whole-frame Star-Tetrix + NLT at 12-bit
    {
        let base = c_base(64, 32, 12, 5, 4);
        let crg = vec![(0, 0), (0x8000, 0), (0, 0x8000), (0x8000, 0x8000)];
        let stream = patch_stream(
            &base,
            vec![
                Patcher::Cpih(3),
                Patcher::Insert(cts_marker(0, 0, 0)),
                Patcher::Insert(crg_marker(&crg)),
                Patcher::Insert(nlt_marker(Nlt::Quad {
                    sigma: 0,
                    alpha: 15000,
                })),
                Patcher::Caps(1 << 1 | 1 << 2),
            ],
        );
        run!("tetrix-ct0-cf0-nlt-d12", stream, FULL);
    }

    // RCT (Cpih=1): rct_per_precinct requires 3 decomposed comps sharing
    // frame geometry. Without Sd it stays per-precinct; with Sd=1 it falls
    // back to the whole-frame Sd copy in svt_jpeg_xs_decode_final.
    for depth in [8u8, 10, 12] {
        let mut s = base_spec(64, 32, F444);
        s.cpih = 1;
        s.depth = depth;
        s.bw = depth;
        s.caps |= 1 << 1;
        run!(format!("rct-pp-d{depth}"), emit_stream(&s), FULL);
    }
    // Full last precinct: regression for the C zero-remainder copy-count bug.
    // The explicitly patched oracle must reconstruct every final row.
    for depth in [8u8, 10, 12] {
        let mut s = base_spec(64, 32, F444);
        s.cpih = 1;
        s.sd = 1;
        s.depth = depth;
        s.bw = depth;
        s.caps |= 1 << 1 | 1 << 5;
        run!(format!("rctfb-sd1-d{depth}"), emit_stream(&s), FULL);
    }
    // h=33: nonzero remainder makes the same copy determinate -> identity.
    for depth in [8u8, 10, 12] {
        let mut s = base_spec(64, 33, F444);
        s.cpih = 1;
        s.sd = 1;
        s.depth = depth;
        s.bw = depth;
        s.caps |= 1 << 1 | 1 << 5;
        run!(format!("rctfb-sd1-odd33-d{depth}"), emit_stream(&s), FULL);
    }
    // whole-frame RCT fallback + NLT at 12-bit (determinate height)
    {
        let mut s = base_spec(64, 33, F444);
        s.cpih = 1;
        s.sd = 1;
        s.depth = 12;
        s.bw = 12;
        s.caps |= 1 << 1 | 1 << 2 | 1 << 5;
        s.nlt = Some(Nlt::Quad {
            sigma: 1,
            alpha: 20000,
        });
        run!("rctfb-sd1-nlt-odd33-d12", emit_stream(&s), FULL);
    }
    // Star-Tetrix + Sd, same divisible/odd-height pair (whole-frame too)
    {
        let mut s = base_spec(64, 32, F4);
        s.cpih = 3;
        s.sd = 1;
        s.cts = Some((1, 0, 0));
        s.crg = Some([
            (0, 0),
            (0x8000, 0),
            (0, 0x8000),
            (0x8000, 0x8000),
            (0, 0),
            (0, 0),
            (0, 0),
            (0, 0),
        ]);
        s.caps |= 1 << 1 | 1 << 5;
        run!("tetrixfb-sd1-d8", emit_stream(&s), FULL);
    }
    {
        let mut s = base_spec(64, 33, F4);
        s.cpih = 3;
        s.sd = 1;
        s.cts = Some((1, 0, 0));
        s.crg = Some([
            (0, 0),
            (0x8000, 0),
            (0, 0x8000),
            (0x8000, 0x8000),
            (0, 0),
            (0, 0),
            (0, 0),
            (0, 0),
        ]);
        s.caps |= 1 << 1 | 1 << 5;
        run!("tetrixfb-sd1-odd33-d8", emit_stream(&s), FULL);
    }

    // Tail-count boundaries: a full final precinct and every V2 partial height.
    // RCT with one/two suppressed components and Star-Tetrix exercise all raw tails.
    for v in 0..=2 {
        for height in [31, 32, 33, 34] {
            for depth in [8, 12] {
                for (cpih, sd) in [(0, 1), (0, 2), (1, 1), (1, 2), (3, 1)] {
                    let mut s = base_spec(64, height, if cpih == 3 { F4 } else { F444 });
                    s.cpih = cpih;
                    s.sd = sd;
                    s.dv = v;
                    s.dh = v.max(1);
                    s.depth = depth;
                    s.bw = depth;
                    s.caps |= 1 << 1 | 1 << 5;
                    if cpih == 3 {
                        s.cts = Some((1, 0, 0));
                        s.crg = Some([
                            (0, 0),
                            (0x8000, 0),
                            (0, 0x8000),
                            (0x8000, 0x8000),
                            (0, 0),
                            (0, 0),
                            (0, 0),
                            (0, 0),
                        ]);
                    }
                    let family = match cpih {
                        0 => "sdrows",
                        1 => "rctfb",
                        _ => "tetrixfb",
                    };
                    run!(
                        format!("{family}-tail-v{v}-h{height}-d{depth}-sd{sd}"),
                        emit_stream(&s),
                        FULL
                    );
                }
            }
        }
    }

    // Three transformed colour components keep per-precinct RCT active while the
    // fourth, undecomposed component must still emit every raw alpha row.
    for v in 0..=2 {
        for height in [31, 32, 33, 34] {
            for depth in [8, 12] {
                let mut s = base_spec(64, height, F4);
                s.cpih = 1;
                s.sd = 1;
                s.dv = v;
                s.dh = v.max(1);
                s.depth = depth;
                s.bw = depth;
                s.caps |= 1 << 1 | 1 << 5;
                run!(
                    format!("rct-alpha-sdrows-v{v}-h{height}-d{depth}"),
                    emit_stream(&s),
                    FULL
                );
            }
        }
    }

    // ---------------- report ----------------
    for b in &t.blocked {
        println!("special-stream blocked: {b}");
    }
    println!(
        "special-stream gate: {}/{} identity cells, {} agreeing rejections / {} selected, {} oracle-blocked, {} failures",
        t.identity,
        t.total - t.rejected,
        t.rejected,
        t.total,
        t.blocked.len(),
        t.failures.len()
    );
    assert!(t.total > 0, "no special-stream cases selected");
    if !t.failures.is_empty() || !t.blocked.is_empty() {
        panic!(
            "special-stream gate failures:\n{}\noracle blockers:\n{}",
            t.failures.join("\n"),
            t.blocked.join("\n")
        );
    }
}
