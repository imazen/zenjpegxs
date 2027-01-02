//! Release RateControl.c and PrecinctEnc.c. Cache traversal is part of the bitstream contract.
use crate::{
    binary_search::{BinarySearch, SearchResult, Step},
    encoder::EncoderSessionConfig,
    error::{Error, Result},
    pi::*,
    pi_enc::PiEnc,
    types::*,
    unpack::zeros,
};
use alloc::vec::Vec;
#[derive(Default)]
pub(crate) struct Line {
    pub coeff: core::ops::Range<usize>,
    pub gcli: core::ops::Range<usize>,
    pub sig: core::ops::Range<usize>,
    costs: LineCosts,
}
/// Immutable per-line costs for every truncation level. Binary-search probes
/// keep their original cache traversal but no longer scan the GCLI rows again.
#[derive(Default)]
struct LineCosts {
    planes: [u32; 16],
    nonzero: [u16; 16],
    removed: [u16; 16],
    signs: [u16; 16],
}
impl LineCosts {
    fn prepare(&mut self, coeff: &[u16], gcli: &[u8], sig: &[u8], cfg: &EncoderSessionConfig) {
        let mut histogram = gcli_histogram(gcli);
        self.planes[15] = 0;
        self.nonzero[15] = 0;
        let mut nonzero = 0;
        for t in (0..15).rev() {
            nonzero += histogram[t + 1];
            self.nonzero[t] = nonzero as u16;
            self.planes[t] = self.planes[t + 1] + nonzero;
        }
        if cfg.significance {
            histogram.fill(0);
            if let Some((&last, head)) = sig.split_last() {
                for &max in head {
                    histogram[(max & 15) as usize] += 8;
                }
                histogram[(last & 15) as usize] += (gcli.len() - head.len() * 8) as u32;
            }
            let mut removed = 0;
            for (t, &count) in histogram.iter().enumerate() {
                removed += count;
                self.removed[t] = removed as u16;
            }
        }
        if cfg.signs == SignHandling::Full && cfg.quantization == QuantType::Deadzone {
            histogram.fill(0);
            for &v in coeff {
                histogram[(16 - (v & 0x7fff).leading_zeros()) as usize] += 1;
            }
            let mut remaining = coeff.len() as u32;
            for (t, &count) in histogram.iter().enumerate() {
                remaining -= count;
                self.signs[t] = remaining as u16;
            }
        }
    }
}
pub(crate) struct LineData<'a> {
    pub coeff: &'a [u16],
    pub gcli: &'a [u8],
    pub sig: &'a [u8],
}
impl Line {
    fn data<'a>(&self, coeff: &'a [u16], gcli: &'a [u8], sig: &'a [u8]) -> LineData<'a> {
        LineData {
            coeff: &coeff[self.coeff.clone()],
            gcli: &gcli[self.gcli.clone()],
            sig: &sig[self.sig.clone()],
        }
    }
}
#[derive(Default)]
pub(crate) struct CacheLine {
    pub data: u32,
    pub gcli: u32,
    pub significance: u32,
    pub signs: u32,
    pub vp: core::ops::Range<usize>,
    pub vp_sig: core::ops::Range<usize>,
}
pub(crate) struct Cache {
    pub last: u8,
    pub method: u8,
    pub lines: [CacheLine; 4],
}
impl Default for Cache {
    fn default() -> Self {
        Self {
            last: 255,
            method: 0,
            lines: core::array::from_fn(|_| CacheLine::default()),
        }
    }
}
#[derive(Default)]
pub(crate) struct Band {
    pub gtli: u8,
    pub lines: [Line; 4],
    pub cache: [Cache; 2],
    pub index: usize,
}
pub(crate) struct Precinct {
    pub coeff: Vec<u16>,
    pub gcli: Vec<u8>,
    pub sig: Vec<u8>,
    pub vp: Vec<u8>,
    pub vp_sig: Vec<u8>,
    components: [core::ops::Range<usize>; 4],
    pub bands: [[Band; 10]; 4],
    pub info: usize,
    pub need_recalculate: bool,
    pub quant: u8,
    pub refinement: u8,
    pub padding: u32,
    pub total: u32,
    pub retrieved: u32,
    pub cut: bool,
    pub rc_hint_q: u8,
    pub rc_hint_valid: bool,
    pub raw: [u8; 30],
    pub sig_size: [u32; 30],
    pub gcli_size: [u32; 30],
    pub data_size: [u32; 30],
    pub sign_size: [u32; 30],
}
impl Precinct {
    pub(crate) fn new(pi: &Pi, pe: &PiEnc, idx: usize, prediction: bool) -> Result<Self> {
        let mut p = Self {
            coeff: Vec::new(),
            gcli: Vec::new(),
            sig: Vec::new(),
            vp: Vec::new(),
            vp_sig: Vec::new(),
            components: Default::default(),
            bands: core::array::from_fn(|_| core::array::from_fn(|_| Band::default())),
            info: if idx + 1 == pi.precincts_line_num as usize {
                2
            } else {
                0
            },
            need_recalculate: false,
            quant: 0,
            refinement: 0,
            padding: 0,
            total: 0,
            retrieved: 0,
            cut: false,
            rc_hint_q: 0,
            rc_hint_valid: false,
            raw: [0; 30],
            sig_size: [0; 30],
            gcli_size: [0; 30],
            data_size: [0; 30],
            sign_size: [0; 30],
        };
        let (mut coeff, mut gc, mut sig, mut vp, mut vs) = (0, 0, 0, 0, 0);
        for c in 0..pi.comps_num as usize {
            p.components[c] = coeff..coeff + pe.coeff_size[c];
            for b in 0..pi.components[c].bands_num as usize {
                let width = pi.components[c].bands[b].width as usize;
                let rows = pi.components[c].bands[b].height_lines_num as usize;
                let gw = width.div_ceil(4);
                let sw = gw.div_ceil(8);
                let band = &mut p.bands[c][b];
                for y in 0..rows {
                    let line = &mut band.lines[y];
                    let at = coeff + pe.bands[c][b].coeff + y * width;
                    line.coeff = at..at + width;
                    line.gcli = gc..gc + gw;
                    line.sig = sig..sig + sw;
                    gc += gw;
                    sig += sw;
                    if prediction {
                        for cache in &mut band.cache {
                            cache.lines[y].vp = vp..vp + gw;
                            cache.lines[y].vp_sig = vs..vs + sw;
                            vp += gw;
                            vs += sw;
                        }
                    }
                }
            }
            coeff += pe.coeff_size[c];
        }
        p.coeff = zeros(coeff)?;
        p.gcli = zeros(gc)?;
        p.sig = zeros(sig)?;
        p.vp = zeros(vp)?;
        p.vp_sig = zeros(vs)?;
        Ok(p)
    }
    pub(crate) fn line(&self, c: usize, b: usize, y: usize) -> LineData<'_> {
        self.bands[c][b].lines[y].data(&self.coeff, &self.gcli, &self.sig)
    }
    pub(crate) fn component_mut(&mut self, c: usize) -> &mut [u16] {
        &mut self.coeff[self.components[c].clone()]
    }
    pub(crate) fn prepare_costs(&mut self, pi: &Pi, cfg: &EncoderSessionConfig) {
        for c in 0..pi.comps_num as usize {
            for b in 0..pi.components[c].bands_num as usize {
                for line in
                    &mut self.bands[c][b].lines[..pi.p_info[self.info].b_info[c][b].height as usize]
                {
                    line.costs.prepare(
                        &self.coeff[line.coeff.clone()],
                        &self.gcli[line.gcli.clone()],
                        &self.sig[line.sig.clone()],
                        cfg,
                    );
                }
            }
        }
    }
    pub(crate) fn reset(&mut self, pi: &Pi) {
        for c in 0..pi.comps_num as usize {
            for b in 0..pi.components[c].bands_num as usize {
                let band = &mut self.bands[c][b];
                band.cache[0].last = 255;
                band.cache[1].last = 255;
                band.index = 0;
            }
        }
    }
    pub(crate) fn reuse(&mut self, pi: &Pi, idx: usize) {
        self.info = if idx + 1 == pi.precincts_line_num as usize {
            2
        } else {
            0
        };
        self.need_recalculate = false;
        self.quant = 0;
        self.refinement = 0;
        self.padding = 0;
        self.total = 0;
        self.retrieved = 0;
        self.cut = false;
        self.raw.fill(0);
        self.sig_size.fill(0);
        self.gcli_size.fill(0);
        self.data_size.fill(0);
        self.sign_size.fill(0);
        self.reset(pi);
    }
    pub(crate) fn truncation(&mut self, pi: &Pi, q: u8, r: u8) -> bool {
        let mut empty = true;
        for c in 0..pi.comps_num as usize {
            for b in 0..pi.components[c].bands_num as usize {
                let base = pi.components[c].bands[b];
                let v = compute_truncation(base.gain, base.priority, q, r);
                self.bands[c][b].gtli = v;
                empty &= v == 15;
            }
        }
        empty
    }
    pub(crate) fn headers(&self, pi: &Pi) -> u32 {
        (crate::header::PRECINCT_HEADER_SIZE * 8 + pi.bands_num_exists * 2).div_ceil(8)
            + (if pi.use_short_header {
                crate::header::PACKET_HEADER_SHORT_SIZE
            } else {
                crate::header::PACKET_HEADER_LONG_SIZE
            }) * pi.p_info[self.info].packets_exist_num as u32
    }
}
fn vlc(delta: i32, r: i32, t: i32) -> u8 {
    let max = (r - t).max(0);
    if delta > max {
        (delta + max) as u8
    } else if delta < 0 {
        (-2 * delta - 1) as u8
    } else {
        (2 * delta) as u8
    }
}

pub(crate) fn vpred_cost(pred: &[u8], gcli: &[u8], predicted: &mut [u8], gtli: u8, t: u8) -> u32 {
    let mut cost = 0;
    for i in 0..gcli.len() {
        let r = pred[i].max(t);
        let cur = gcli[i].max(gtli);
        predicted[i] = vlc(cur as i32 - r as i32, r as i32, gtli as i32);
        cost += predicted[i] as u32;
    }
    cost
}

pub(crate) fn vpred_reduction(
    pred: &[u8],
    gcli: &[u8],
    predicted: &[u8],
    predicted_sig: &mut [u8],
    gtli: u8,
    t: u8,
    zero_coefficients: bool,
) -> u32 {
    let mut reduction = 0;
    for (s, sig) in predicted_sig.iter_mut().enumerate() {
        let begin = s * 8;
        let end = (begin + 8).min(gcli.len());
        let insignificant = (begin..end).all(|i| {
            if zero_coefficients {
                gcli[i] <= gtli
            } else {
                pred[i].max(t) == gcli[i].max(gtli)
            }
        });
        *sig = insignificant as u8;
        if insignificant {
            reduction += (begin..end).map(|i| predicted[i] as u32 + 1).sum::<u32>();
        }
    }
    reduction
}

#[cfg(zenjpegxs_internal_tests)]
pub(crate) mod test_access {
    pub(crate) fn vlc(delta: i32, prediction: i32, gtli: i32) -> u8 {
        super::vlc(delta, prediction, gtli)
    }
}
fn full_signs(line: &LineData<'_>, gtli: u8, quant: QuantType) -> u32 {
    line.coeff
        .iter()
        .enumerate()
        .filter(|&(i, v)| {
            let g = line.gcli[i / 4];
            if g <= gtli {
                return false;
            }
            let d = (v & 0x7fff) as u32;
            match quant {
                QuantType::Deadzone => d >> gtli != 0,
                QuantType::Uniform => ((d << (g - gtli + 1)) - d + (1 << g)) >> (g + 1) != 0,
            }
        })
        .count() as u32
}
fn band_methods(
    p: &mut Precinct,
    top: Option<&Precinct>,
    pi: &Pi,
    cfg: &EncoderSessionConfig,
    vpred: bool,
    signs: SignHandling,
) -> Result<()> {
    for c in 0..pi.comps_num as usize {
        for b in 0..pi.components[c].bands_num as usize {
            let bi = pi.p_info[p.info].b_info[c][b];
            let rows = bi.height as usize;
            let band = &mut p.bands[c][b];
            if rows == 0 || band.cache[band.index].last == band.gtli {
                continue;
            }
            p.need_recalculate = true;
            let other = (band.index + 1) % 2;
            if band.cache[other].last == band.gtli {
                band.index = other;
                continue;
            }
            band.index = other;
            let gtli = band.gtli;
            let cache = &mut band.cache[other];
            cache.method = 0;
            let gw = bi.gcli_width as usize;
            let sw = bi.significance_width as usize;
            let mut best = 0;
            let mut zero_sig = [0u32; 4];
            let mut vp_cost = [0u32; 4];
            let mut vp_sig_cost = [0u32; 4];
            for y in 0..rows {
                let line = band.lines[y].data(&p.coeff, &p.gcli, &p.sig);
                let entry = &mut cache.lines[y];
                let costs = &band.lines[y].costs;
                let t = gtli as usize;
                let nonzero = u32::from(costs.nonzero[t]);
                let gc_bits = costs.planes[t] + gw as u32;
                let data = costs.planes[t]
                    + if signs == SignHandling::Off {
                        nonzero
                    } else {
                        0
                    };
                entry.data = data * 4;
                entry.gcli = gc_bits;
                entry.significance = 0;
                entry.signs = match signs {
                    SignHandling::Off => 0,
                    SignHandling::Fast => nonzero * 4,
                    SignHandling::Full => match cfg.quantization {
                        QuantType::Deadzone => u32::from(costs.signs[t]),
                        QuantType::Uniform => full_signs(&line, gtli, cfg.quantization),
                    },
                };
                best += gc_bits;
                zero_sig[y] = gc_bits - u32::from(costs.removed[t]);
            }
            if cfg.significance {
                let cost = sw as u32 * rows as u32 + zero_sig[..rows].iter().sum::<u32>();
                if best > cost {
                    best = cost;
                    cache.method = 2;
                    for y in 0..rows {
                        cache.lines[y].significance = sw as u32;
                        cache.lines[y].gcli = zero_sig[y];
                    }
                }
            }
            if vpred && let Some(top) = top {
                let top_band = &top.bands[c][b];
                let top_rows = pi.p_info[top.info].b_info[c][b].height as usize;
                let mut normal = 0;
                let mut sigcost = 0;
                for y in 0..rows {
                    let pred = if y == 0 {
                        &top.gcli[top_band.lines[top_rows - 1].gcli.clone()]
                    } else {
                        &p.gcli[band.lines[y - 1].gcli.clone()]
                    };
                    let t = gtli.max(if y == 0 { top_band.gtli } else { gtli });
                    let line = band.lines[y].data(&p.coeff, &p.gcli, &p.sig);
                    let entry = &mut cache.lines[y];
                    let predicted = &mut p.vp[entry.vp.clone()];
                    let predicted_sig = &mut p.vp_sig[entry.vp_sig.clone()];
                    let cost = gw as u32 + vpred_cost(pred, line.gcli, predicted, gtli, t);
                    let reduction = vpred_reduction(
                        pred,
                        line.gcli,
                        predicted,
                        predicted_sig,
                        gtli,
                        t,
                        cfg.vertical_prediction == VerticalPrediction::ZeroCoefficients,
                    );
                    vp_cost[y] = cost;
                    vp_sig_cost[y] = cost - reduction;
                    normal += cost;
                    sigcost += cost - reduction + sw as u32;
                }
                if best > normal {
                    best = normal;
                    cache.method = 1;
                }
                if cfg.significance && best > sigcost {
                    cache.method = 3;
                }
                if cache.method & 1 != 0 {
                    for y in 0..rows {
                        cache.lines[y].gcli = if cache.method == 3 {
                            vp_sig_cost[y]
                        } else {
                            vp_cost[y]
                        };
                        cache.lines[y].significance = if cache.method == 3 { sw as u32 } else { 0 };
                    }
                }
            }
            cache.last = gtli;
        }
    }
    Ok(())
}
pub(crate) fn budget(
    p: &mut Precinct,
    top: Option<&Precinct>,
    pi: &Pi,
    cfg: &EncoderSessionConfig,
    vpred: bool,
    signs: SignHandling,
) -> Result<u32> {
    band_methods(p, top, pi, cfg, vpred, signs)?;
    let mut total = 0;
    for (i, pkt) in pi.packets[..pi.packets_num as usize].iter().enumerate() {
        let (mut data, mut sign, mut gc, mut sig) = (0u32, 0u32, 0u32, 0u32);
        for idx in pkt.band_start as usize..pkt.band_stop as usize {
            let g = pi.global_band_info[idx];
            let c = g.comp_id as usize;
            let b = g.band_id as usize;
            let y = pkt.line_idx as usize;
            if y < pi.p_info[p.info].b_info[c][b].height as usize {
                let band = &p.bands[c][b];
                let line = &band.cache[band.index].lines[y];
                data += line.data;
                sign += line.signs;
                gc += line.gcli;
                sig += line.significance;
            }
        }
        p.data_size[i] = data.div_ceil(8);
        p.sign_size[i] = sign.div_ceil(8);
        let raw = pi.p_info[p.info].packet_size_gcli_raw_bytes[i];
        if !cfg.raw_mode_disabled && sig.div_ceil(8) + gc.div_ceil(8) > raw {
            p.raw[i] = 1;
            p.sig_size[i] = 0;
            p.gcli_size[i] = raw;
        } else {
            p.raw[i] = 0;
            p.sig_size[i] = sig.div_ceil(8);
            p.gcli_size[i] = gc.div_ceil(8);
        }
        total += p.data_size[i] + p.sign_size[i] + p.sig_size[i] + p.gcli_size[i];
    }
    Ok(total)
}
#[derive(Clone, Copy, Default)]
struct FastLineCost {
    data: u32,
    sig: u32,
    gcli: u32,
}

#[derive(Clone, Copy, Default)]
struct FastBandCost {
    method: u8,
    lines: [FastLineCost; MAX_BAND_LINES],
}

fn eval_packet_bytes_fast(
    data_bits: u32,
    sig_bits: u32,
    gcli_bits: u32,
    raw_enabled: bool,
    raw_bytes: u32,
) -> u32 {
    let data = data_bits.div_ceil(8);
    let sig = sig_bits.div_ceil(8);
    let gcli = gcli_bits.div_ceil(8);
    data + if raw_enabled && sig + gcli > raw_bytes {
        raw_bytes
    } else {
        sig + gcli
    }
}

fn eval_band_lines_fast(
    p: &Precinct,
    pi: &Pi,
    cfg: &EncoderSessionConfig,
    c: usize,
    b: usize,
    gtli: u8,
) -> FastBandCost {
    let bi = pi.p_info[p.info].b_info[c][b];
    let rows = bi.height as usize;
    let gw = bi.gcli_width as usize;
    let sw = bi.significance_width as usize;
    let band = &p.bands[c][b];
    let t = gtli as usize;
    let mut out = FastBandCost::default();
    let mut best = 0;
    let mut with_significance = 0;
    for (y, line) in band.lines[..rows].iter().enumerate() {
        let costs = &line.costs;
        let planes = costs.planes[t];
        let sum_data = planes + u32::from(costs.nonzero[t]);
        let gcli = planes + gw as u32;
        out.lines[y] = FastLineCost {
            data: sum_data * 4,
            sig: 0,
            gcli,
        };
        best += gcli;
        with_significance += sw as u32 + gcli - u32::from(costs.removed[t]);
    }
    if cfg.significance && rows != 0 && best > with_significance {
        out.method = 2;
        for (y, line) in band.lines[..rows].iter().enumerate() {
            out.lines[y].sig = sw as u32;
            out.lines[y].gcli -= u32::from(line.costs.removed[t]);
        }
    }
    out
}

fn eval_q_budget_fast(
    p: &Precinct,
    pi: &Pi,
    pe: &PiEnc,
    cfg: &EncoderSessionConfig,
    q: u8,
) -> (bool, u32) {
    let mut pkt_data = [0u32; MAX_PACKETS];
    let mut pkt_sig = [0u32; MAX_PACKETS];
    let mut pkt_gcli = [0u32; MAX_PACKETS];
    let mut empty = true;
    for pb in &pe.bands_by_priority[..pe.bands_by_priority_num] {
        let c = pb.comp_id as usize;
        let b = pb.band_id as usize;
        let gtli = compute_truncation(pb.gain, pb.priority, q, 0);
        empty &= gtli == TRUNCATION_MAX;
        let rows = pi.p_info[p.info].b_info[c][b].height as usize;
        if rows == 0 {
            continue;
        }
        let eval = eval_band_lines_fast(p, pi, cfg, c, b, gtli);
        for (l, line) in eval.lines[..rows].iter().enumerate() {
            let packet = pb.pkt_idx[l] as usize;
            debug_assert!(packet < pi.packets_num as usize);
            pkt_data[packet] += line.data;
            pkt_sig[packet] += line.sig;
            pkt_gcli[packet] += line.gcli;
        }
    }
    let mut total = 0;
    for packet in 0..pi.packets_num as usize {
        total += eval_packet_bytes_fast(
            pkt_data[packet],
            pkt_sig[packet],
            pkt_gcli[packet],
            !cfg.raw_mode_disabled,
            pi.p_info[p.info].packet_size_gcli_raw_bytes[packet],
        );
    }
    (empty, total)
}

fn search_quant_fast(
    p: &Precinct,
    pi: &Pi,
    pe: &PiEnc,
    cfg: &EncoderSessionConfig,
    available: u32,
) -> Result<u8> {
    let max_q = pe.max_quant as i32;
    let mut lo = 0i32;
    let mut hi = max_q;
    let mut best = -1i32;
    let mut hint = if p.rc_hint_valid { p.rc_hint_q } else { 6 };
    if i32::from(hint) > max_q {
        hint = (max_q >> 1) as u8;
    }
    let hint = i32::from(hint);
    let (empty, mut cost) = eval_q_budget_fast(p, pi, pe, cfg, hint as u8);
    if empty {
        hi = hint - 1;
    } else if cost <= available {
        best = hint;
        hi = hint - 1;
        if hi >= lo {
            let (empty, c) = eval_q_budget_fast(p, pi, pe, cfg, hi as u8);
            cost = c;
            if empty {
                hi -= 1;
            } else if cost <= available {
                best = hi;
                hi -= 1;
            } else {
                lo = hi + 1;
            }
        }
    } else {
        lo = hint + 1;
        if lo <= hi {
            let (empty, c) = eval_q_budget_fast(p, pi, pe, cfg, lo as u8);
            cost = c;
            if empty {
                hi = lo - 1;
            } else if cost <= available {
                best = lo;
                hi = lo - 1;
            } else {
                lo += 1;
            }
        }
    }
    while lo <= hi {
        let mid = (lo + hi) >> 1;
        let (empty, cost) = eval_q_budget_fast(p, pi, pe, cfg, mid as u8);
        if empty {
            hi = mid - 1;
        } else if cost <= available {
            best = mid;
            hi = mid - 1;
        } else {
            lo = mid + 1;
        }
    }
    if best < 0 {
        return crate::error::located(Error::EncodeFrame);
    }
    Ok(best as u8)
}

#[derive(Clone, Copy)]
struct FastState {
    gtli: [u8; MAX_BANDS],
    bands: [FastBandCost; MAX_BANDS],
    pkt_data: [u32; MAX_PACKETS],
    pkt_sig: [u32; MAX_PACKETS],
    pkt_gcli: [u32; MAX_PACKETS],
    total: u32,
}

fn build_fast_state(
    p: &Precinct,
    pi: &Pi,
    pe: &PiEnc,
    cfg: &EncoderSessionConfig,
    q: u8,
) -> FastState {
    let mut state = FastState {
        gtli: [0; MAX_BANDS],
        bands: [FastBandCost::default(); MAX_BANDS],
        pkt_data: [0; MAX_PACKETS],
        pkt_sig: [0; MAX_PACKETS],
        pkt_gcli: [0; MAX_PACKETS],
        total: 0,
    };
    for (k, pb) in pe.bands_by_priority[..pe.bands_by_priority_num]
        .iter()
        .enumerate()
    {
        let c = pb.comp_id as usize;
        let b = pb.band_id as usize;
        let gtli = compute_truncation(pb.gain, pb.priority, q, 0);
        state.gtli[k] = gtli;
        let rows = pi.p_info[p.info].b_info[c][b].height as usize;
        if rows == 0 {
            continue;
        }
        state.bands[k] = eval_band_lines_fast(p, pi, cfg, c, b, gtli);
        for (l, line) in state.bands[k].lines[..rows].iter().enumerate() {
            let packet = pb.pkt_idx[l] as usize;
            debug_assert!(packet < pi.packets_num as usize);
            state.pkt_data[packet] += line.data;
            state.pkt_sig[packet] += line.sig;
            state.pkt_gcli[packet] += line.gcli;
        }
    }
    for packet in 0..pi.packets_num as usize {
        state.total += eval_packet_bytes_fast(
            state.pkt_data[packet],
            state.pkt_sig[packet],
            state.pkt_gcli[packet],
            !cfg.raw_mode_disabled,
            pi.p_info[p.info].packet_size_gcli_raw_bytes[packet],
        );
    }
    state
}

fn fast_state_total(
    precinct: &Precinct,
    pi: &Pi,
    cfg: &EncoderSessionConfig,
    state: &FastState,
) -> u32 {
    (0..pi.packets_num as usize)
        .map(|packet| {
            eval_packet_bytes_fast(
                state.pkt_data[packet],
                state.pkt_sig[packet],
                state.pkt_gcli[packet],
                !cfg.raw_mode_disabled,
                pi.p_info[precinct.info].packet_size_gcli_raw_bytes[packet],
            )
        })
        .sum()
}

fn search_qr_fast(
    p: &mut Precinct,
    pi: &Pi,
    pe: &PiEnc,
    cfg: &EncoderSessionConfig,
    available: u32,
) -> Result<(u8, u8, u32)> {
    #[cfg(test)]
    let legacy = {
        let q = search_quant(p, None, pi, pe, cfg, available, false, SignHandling::Off)?;
        let (r, data) =
            search_refine(p, None, pi, pe, cfg, q, available, false, SignHandling::Off)?;
        p.reset(pi);
        (q, r, data)
    };
    let q = search_quant_fast(p, pi, pe, cfg, available)?;
    let mut state = build_fast_state(p, pi, pe, cfg, q);
    let mut best_r = 0u8;
    let mut cursor = 0usize;
    let bands = &pe.bands_by_priority[..pe.bands_by_priority_num];
    for r in 0..pe.max_refinement as u8 {
        while cursor < bands.len() && bands[cursor].priority < r {
            cursor += 1;
        }
        let mut end = cursor;
        while end < bands.len() && bands[end].priority == r {
            end += 1;
        }
        if cursor == end {
            best_r = r + 1;
            continue;
        }

        let mut candidate = state;
        let mut any = false;
        for j in cursor..end {
            let pb = bands[j];
            let c = pb.comp_id as usize;
            let b = pb.band_id as usize;
            let rows = pi.p_info[p.info].b_info[c][b].height as usize;
            let new_gtli = compute_truncation(pb.gain, pb.priority, q, r + 1);
            if rows == 0 {
                candidate.gtli[j] = new_gtli;
                continue;
            }
            if new_gtli == candidate.gtli[j] {
                continue;
            }
            any = true;
            let eval = eval_band_lines_fast(p, pi, cfg, c, b, new_gtli);
            for (l, line) in eval.lines[..rows].iter().enumerate() {
                let packet = pb.pkt_idx[l] as usize;
                debug_assert!(packet < pi.packets_num as usize);
                candidate.pkt_data[packet] =
                    candidate.pkt_data[packet] - candidate.bands[j].lines[l].data + line.data;
                candidate.pkt_sig[packet] =
                    candidate.pkt_sig[packet] - candidate.bands[j].lines[l].sig + line.sig;
                candidate.pkt_gcli[packet] =
                    candidate.pkt_gcli[packet] - candidate.bands[j].lines[l].gcli + line.gcli;
            }
            candidate.gtli[j] = new_gtli;
            candidate.bands[j] = eval;
        }
        if !any {
            state = candidate;
            best_r = r + 1;
            cursor = end;
            continue;
        }
        candidate.total = fast_state_total(p, pi, cfg, &candidate);
        if candidate.total <= available {
            state = candidate;
            best_r = r + 1;
            cursor = end;
        } else {
            break;
        }
    }

    if p.truncation(pi, q, best_r) {
        return crate::error::located(Error::EncodeFrame);
    }
    let data = budget(p, None, pi, cfg, false, SignHandling::Off)?;
    debug_assert_eq!(data, state.total);
    p.rc_hint_q = q;
    p.rc_hint_valid = true;
    let result = (q, best_r, data);
    #[cfg(test)]
    assert_eq!(
        result, legacy,
        "fast and legacy rate-control decisions differ"
    );
    Ok(result)
}

fn search_quant(
    p: &mut Precinct,
    top: Option<&Precinct>,
    pi: &Pi,
    pe: &PiEnc,
    cfg: &EncoderSessionConfig,
    available: u32,
    vpred: bool,
    signs: SignHandling,
) -> Result<u8> {
    let simple_signs = if signs == SignHandling::Full {
        SignHandling::Fast
    } else {
        signs
    };
    let mut search = BinarySearch::new(
        0,
        pe.max_quant,
        false,
        if pe.max_quant >= 6 { 6 } else { 0 },
    );
    let mut step = Step::Begin;
    let q = loop {
        match search.next(step) {
            SearchResult::Error => return crate::error::located(Error::EncodeFrame),
            SearchResult::Found(q) => break q as u8,
            SearchResult::Continue(q) => {
                if p.truncation(pi, q as u8, 0) {
                    step = Step::OutOfRange;
                    continue;
                }
                let cost = budget(p, top, pi, cfg, false, simple_signs)?;
                step = if cost > available {
                    Step::TooSmall
                } else {
                    Step::TooBig
                };
            }
        }
    };
    if !vpred && signs == simple_signs {
        return Ok(q);
    }
    p.reset(pi);
    let mut best = None;
    for test in (0..q).rev() {
        if !p.truncation(pi, test, 0) && budget(p, top, pi, cfg, vpred, signs)? <= available {
            best = Some(test);
        } else {
            break;
        }
    }
    if let Some(q) = best {
        return Ok(q);
    }
    for test in q..=pe.max_quant as u8 {
        if !p.truncation(pi, test, 0) && budget(p, top, pi, cfg, vpred, signs)? <= available {
            return Ok(test);
        }
    }
    crate::error::located(Error::EncodeFrame)
}
fn search_refine(
    p: &mut Precinct,
    top: Option<&Precinct>,
    pi: &Pi,
    pe: &PiEnc,
    cfg: &EncoderSessionConfig,
    q: u8,
    available: u32,
    vpred: bool,
    signs: SignHandling,
) -> Result<(u8, u32)> {
    let mut search = BinarySearch::new(
        0,
        pe.max_refinement,
        true,
        if pe.max_refinement > 6 { 6 } else { 0 },
    );
    let mut step = Step::Begin;
    let mut last = None;
    loop {
        match search.next(step) {
            SearchResult::Error => return crate::error::located(Error::EncodeFrame),
            SearchResult::Found(r) => {
                let cost = if let Some((test, cost)) = last {
                    if test == r {
                        cost
                    } else {
                        p.truncation(pi, q, r as u8);
                        budget(p, top, pi, cfg, vpred, signs)?
                    }
                } else {
                    p.truncation(pi, q, r as u8);
                    budget(p, top, pi, cfg, vpred, signs)?
                };
                return Ok((r as u8, cost));
            }
            SearchResult::Continue(r) => {
                last = None;
                if p.truncation(pi, q, r as u8) {
                    step = Step::OutOfRange;
                    continue;
                }
                let cost = budget(p, top, pi, cfg, vpred, signs)?;
                last = Some((r, cost));
                step = if cost <= available {
                    Step::TooSmall
                } else {
                    Step::TooBig
                };
            }
        }
    }
}
pub(crate) fn precinct(
    p: &mut Precinct,
    mut top: Option<&mut Precinct>,
    pi: &Pi,
    pe: &PiEnc,
    cfg: &EncoderSessionConfig,
    available: u32,
) -> Result<()> {
    let vpred = cfg.vertical_prediction != VerticalPrediction::Disabled;
    let signs = cfg.signs;
    if cfg.lossless {
        p.truncation(pi, 0, 0);
        p.quant = 0;
        p.refinement = 0;
        p.padding = 0;
        p.total = p.headers(pi) + budget(p, top.as_deref(), pi, cfg, vpred, signs)?;
        return if p.total > crate::header::PRECINCT_MAX_BYTES {
            crate::error::located(Error::EncodeFrame)
        } else {
            Ok(())
        };
    }
    if available > crate::header::PRECINCT_MAX_BYTES {
        return crate::error::located(Error::EncodeFrame);
    }
    let headers = p.headers(pi);
    if available <= headers {
        return crate::error::located(Error::ImpossibleCompression);
    }
    if vpred
        && let Some(top) = top.as_mut()
        && top.need_recalculate
    {
        p.reset(pi);
        top.need_recalculate = false;
    }
    let data_available = available - headers;
    let fast = !vpred && signs == SignHandling::Off;
    let (q, r, data) = if fast {
        search_qr_fast(p, pi, pe, cfg, data_available)?
    } else {
        let q = search_quant(p, top.as_deref(), pi, pe, cfg, data_available, vpred, signs)?;
        let (r, data) = search_refine(
            p,
            top.as_deref(),
            pi,
            pe,
            cfg,
            q,
            data_available,
            vpred,
            signs,
        )?;
        (q, r, data)
    };
    p.quant = q;
    p.refinement = r;
    p.padding = data_available
        .checked_sub(data)
        .ok_or_else(|| whereat::at!(Error::EncodeFrame))?;
    p.total = available;
    Ok(())
}
pub(crate) fn slice(
    precincts: &mut [Precinct],
    pi: &Pi,
    pe: &PiEnc,
    cfg: &EncoderSessionConfig,
    available: u32,
) -> Result<()> {
    let signs = if cfg.signs == SignHandling::Full {
        SignHandling::Fast
    } else {
        cfg.signs
    };
    let n = precincts.len();
    if available.div_ceil(n as u32) > crate::header::PRECINCT_MAX_BYTES {
        return crate::error::located(Error::EncodeFrame);
    }
    let headers: u32 = precincts
        .iter_mut()
        .map(|p| {
            p.total = p.headers(pi);
            p.total
        })
        .sum();
    if available <= headers {
        return crate::error::located(Error::ImpossibleCompression);
    }
    let avail = available - headers;
    let mut search = BinarySearch::new(
        0,
        pe.max_quant,
        false,
        if pe.max_quant >= 6 { 6 } else { 0 },
    );
    let mut step = Step::Begin;
    let q = loop {
        match search.next(step) {
            SearchResult::Error => return crate::error::located(Error::EncodeFrame),
            SearchResult::Found(q) => break q as u8,
            SearchResult::Continue(q) => {
                let mut total = 0;
                let mut empty = false;
                for p in precincts.iter_mut() {
                    if p.truncation(pi, q as u8, 0) {
                        empty = true;
                        break;
                    }
                    total += budget(p, None, pi, cfg, false, signs)?;
                }
                step = if empty {
                    Step::OutOfRange
                } else if total > avail {
                    Step::TooSmall
                } else {
                    Step::TooBig
                };
            }
        }
    };
    let mut search = BinarySearch::new(
        0,
        pe.max_refinement,
        true,
        if pe.max_refinement > 6 { 6 } else { 0 },
    );
    let mut step = Step::Begin;
    let r = loop {
        match search.next(step) {
            SearchResult::Error => return crate::error::located(Error::EncodeFrame),
            SearchResult::Found(r) => break r as u8,
            SearchResult::Continue(r) => {
                let mut total = 0;
                let mut empty = false;
                for p in precincts.iter_mut() {
                    if p.truncation(pi, q, r as u8) {
                        empty = true;
                        break;
                    }
                    total += budget(p, None, pi, cfg, false, signs)?;
                }
                step = if empty {
                    Step::OutOfRange
                } else if total <= avail {
                    Step::TooSmall
                } else {
                    Step::TooBig
                };
            }
        }
    };
    let mut padding = avail;
    for (i, p) in precincts.iter_mut().enumerate() {
        p.quant = q;
        p.refinement = r;
        if p.truncation(pi, q, r) {
            return crate::error::located(Error::EncodeFrame);
        }
        let data = budget(p, None, pi, cfg, false, signs)?;
        padding = padding
            .checked_sub(data)
            .ok_or_else(|| whereat::at!(Error::EncodeFrame))?;
        p.padding = if i + 1 == n { padding } else { 0 };
        p.total += data + p.padding;
    }
    Ok(())
}

/// The actual line-cost histogram, shared with the unpublished test boundary.
pub(crate) fn gcli_histogram(gcli: &[u8]) -> [u32; 16] {
    let mut h0 = [0u32; 16];
    let mut h1 = [0u32; 16];
    let mut h2 = [0u32; 16];
    let mut h3 = [0u32; 16];
    let (chunks, tail) = gcli.as_chunks::<4>();
    for c in chunks {
        h0[(c[0] & 15) as usize] += 1;
        h1[(c[1] & 15) as usize] += 1;
        h2[(c[2] & 15) as usize] += 1;
        h3[(c[3] & 15) as usize] += 1;
    }
    for &g in tail {
        h0[(g & 15) as usize] += 1;
    }
    core::array::from_fn(|i| h0[i] + h1[i] + h2[i] + h3[i])
}
