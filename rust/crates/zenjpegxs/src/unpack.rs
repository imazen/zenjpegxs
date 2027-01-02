//! Packing.c and Precinct.c: precinct entropy decoding.
use crate::{
    error::{Error, Result},
    header::HeaderDynamic,
    pi::*,
    reader::BitReader,
};
use alloc::vec::Vec;
use archmage::prelude::*;

#[inline(always)]
fn gather_scalar(mut bits: u64) -> u64 {
    bits &= 0x1111_1111_1111_1111;
    bits = (bits | (bits >> 3)) & 0x0303_0303_0303_0303;
    bits = (bits | (bits >> 6)) & 0x000f_000f_000f_000f;
    bits = (bits | (bits >> 12)) & 0x0000_00ff_0000_00ff;
    (bits | (bits >> 24)) & 0xffff
}

#[inline(always)]
fn gather_lanes_scalar(bits: u64) -> u64 {
    gather_scalar(bits >> 3)
        | (gather_scalar(bits >> 2) << 16)
        | (gather_scalar(bits >> 1) << 32)
        | (gather_scalar(bits) << 48)
}

#[inline(always)]
fn deposit_signs_scalar(mut bits: u32, mask: u32) -> u32 {
    let mut out = 0;
    let mut rest = mask;
    while rest != 0 {
        let lane = rest.trailing_zeros();
        out |= (bits & 1) << lane;
        bits >>= 1;
        rest &= rest - 1;
    }
    out
}

#[derive(Default)]
struct DecBand {
    gcli: core::ops::Range<usize>,
    sig: core::ops::Range<usize>,
    gtli: u8,
    leftover: [u8; MAX_BAND_LINES],
}
struct BandData<'a> {
    coeff: &'a mut [u16],
    gcli: &'a mut [u8],
    sig: &'a mut [u8],
    gtli: u8,
    leftover: &'a mut [u8; MAX_BAND_LINES],
}
#[derive(Clone, Copy)]
struct Prediction<'a> {
    gcli: &'a [u8],
    gtli: u8,
}
pub(crate) struct DecPrecinct {
    bands: [[DecBand; MAX_BANDS_PER_COMPONENT]; MAX_COMPONENTS],
    pub(crate) band_nz: [u64; MAX_COMPONENTS],
    gcli: Vec<u8>,
    sig: Vec<u8>,
}
// A single precinct column borrows its strided bands directly from the
// coefficient frame. No staging slab or coefficient copy is needed.
pub(crate) struct CoefficientView<'a> {
    pub(crate) frame_line: &'a mut [u16],
    pub(crate) offsets: &'a [[usize; 10]; 4],
    pub(crate) column: usize,
}
impl CoefficientView<'_> {
    fn band(&mut self, pi: &Pi, c: usize, b: usize) -> Result<&mut [u16]> {
        let band = &pi.components[c].bands[b];
        let base = self.offsets[c][b];
        let x = self.column * pi.p_info[PRECINCT_NORMAL].b_info[c][b].width as usize;
        let end = base + band.width as usize * band.height_lines_num as usize;
        self.frame_line
            .get_mut(base + x..end)
            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))
    }
}
impl DecPrecinct {
    pub(crate) fn new(pi: &Pi) -> Result<Self> {
        let mut p = Self {
            bands: core::array::from_fn(|_| core::array::from_fn(|_| DecBand::default())),
            band_nz: [0; MAX_COMPONENTS],
            gcli: Vec::new(),
            sig: Vec::new(),
        };
        let (mut gcli, mut sig) = (0, 0);
        for c in 0..pi.comps_num as usize {
            for b in 0..pi.components[c].bands_num as usize {
                let lines = pi.components[c].bands[b].height_lines_num as usize;
                let gw = pi
                    .p_info
                    .iter()
                    .map(|p| p.b_info[c][b].gcli_width as usize)
                    .max()
                    .unwrap_or(0);
                let sw = pi
                    .p_info
                    .iter()
                    .map(|p| p.b_info[c][b].significance_width as usize)
                    .max()
                    .unwrap_or(0);
                if lines > MAX_BAND_LINES
                    || pi
                        .p_info
                        .iter()
                        .any(|p| p.b_info[c][b].height as usize > MAX_BAND_LINES)
                {
                    return crate::error::located(Error::InvalidBitstream);
                }
                let band = &mut p.bands[c][b];
                band.gcli = gcli..gcli + gw * lines;
                band.sig = sig..sig + sw * lines;
                gcli += gw * lines;
                sig += sw * lines;
            }
        }
        // Prediction state stays worker-local; coefficient rows live directly
        // in the caller's disjoint frame arena.
        p.gcli = zeros(gcli)?;
        p.sig = zeros(sig)?;
        Ok(p)
    }
    fn data_mut<'a>(
        &'a mut self,
        c: usize,
        b: usize,
        coefficients: &'a mut CoefficientView<'_>,
        pi: &Pi,
    ) -> Result<BandData<'a>> {
        let band = &mut self.bands[c][b];
        Ok(BandData {
            coeff: coefficients.band(pi, c, b)?,
            gcli: &mut self.gcli[band.gcli.clone()],
            sig: &mut self.sig[band.sig.clone()],
            gtli: band.gtli,
            leftover: &mut band.leftover,
        })
    }
    fn prediction(&self, c: usize, b: usize) -> Prediction<'_> {
        let band = &self.bands[c][b];
        Prediction {
            gcli: &self.gcli[band.gcli.clone()],
            gtli: band.gtli,
        }
    }
}
pub(crate) fn zeros<T: Default + Clone>(len: usize) -> Result<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(len)
        .map_err(|_| whereat::at!(Error::OutOfMemory))?;
    v.resize(len, T::default());
    Ok(v)
}
pub(crate) fn resize<T: Default + Clone>(v: &mut Vec<T>, len: usize) -> Result<()> {
    v.try_reserve_exact(len.saturating_sub(v.len()))
        .map_err(|_| whereat::at!(Error::OutOfMemory))?;
    v.resize(len, T::default());
    Ok(())
}
fn spend(left: &mut i32, bits: u32) -> Result<()> {
    *left -= bits as i32;
    if *left < 0 {
        crate::error::located(Error::InvalidBitstream)
    } else {
        Ok(())
    }
}

// The inverted shift register preserves all three refill branches in the oracle.
struct VlcReader<'a> {
    mem: &'a [u8],
    pos: usize,
    limit: u32,
    used: u32,
    reg: u64,
    count: u32,
}
impl<'a> VlcReader<'a> {
    fn new(r: &BitReader<'a>, left: i32) -> Self {
        let mut v = Self {
            mem: r.mem,
            pos: r.offset as usize,
            limit: left.max(0) as u32,
            used: 0,
            reg: 0,
            count: 0,
        };
        if r.bits_used != 0 {
            v.reg =
                ((!v.at(0) & ((1u16 << (8 - r.bits_used)) - 1) as u8) as u64) << (56 + r.bits_used);
            v.count = 8 - r.bits_used;
            v.pos += 1;
        }
        v
    }
    fn at(&self, delta: usize) -> u8 {
        self.mem.get(self.pos + delta).copied().unwrap_or(0)
    }
    #[inline(always)]
    fn next(&mut self) -> Result<u8> {
        if self.reg >> 32 == 0 {
            self.refill()?;
        }
        let n = (self.reg >> 32) as u32;
        let consumed = n.leading_zeros() + 1;
        self.count -= consumed;
        self.used += consumed;
        self.reg <<= consumed;
        Ok((consumed - 1) as u8)
    }
    // Keep the common unary-code step small enough to stay in the GCLI loop.
    #[inline(never)]
    fn refill(&mut self) -> Result<()> {
        if self.count <= 32 {
            if self.limit >= self.used + self.count + 64 {
                let word = !u64::from_be_bytes(self.word::<8>());
                let add = (64 - self.count) & !7;
                let keep = if add == 64 {
                    word
                } else {
                    (word >> (64 - add)) << (64 - add)
                };
                self.reg |= keep >> self.count;
                self.pos += (add / 8) as usize;
                self.count += add;
            } else if self.limit >= self.used + 64 {
                let word = !u32::from_be_bytes(self.word::<4>());
                self.reg |= (word as u64) << (32 - self.count);
                self.pos += 4;
                self.count += 32;
                while self.count <= 48 {
                    let word = !u16::from_be_bytes(self.word::<2>());
                    self.reg |= (word as u64) << (48 - self.count);
                    self.pos += 2;
                    self.count += 16;
                }
            } else if self.limit > self.used + self.count {
                let mut left = self.limit - self.used - self.count;
                for _ in 0..4 {
                    if left >= 8 {
                        self.reg |= (!self.at(0) as u64) << (56 - self.count);
                        self.pos += 1;
                        left -= 8;
                    } else if left != 0 {
                        self.reg |=
                            ((!self.at(0) >> (8 - left)) as u64) << (64 - self.count - left);
                        left = 0;
                    }
                    self.count += 8;
                }
            } else {
                self.count = 64;
            }
        }
        if self.reg >> 32 == 0 {
            return crate::error::located(Error::InvalidBitstream);
        }
        Ok(())
    }
    #[inline(always)]
    fn word<const N: usize>(&self) -> [u8; N] {
        if let Some(bytes) = self.mem.get(self.pos..self.pos + N) {
            bytes.try_into().expect("fixed-size VLC word")
        } else {
            core::array::from_fn(|i| self.at(i))
        }
    }
    fn finish(self, r: &mut BitReader<'_>, left: &mut i32) -> Result<()> {
        spend(left, self.used)?;
        r.skip_bits(self.used);
        Ok(())
    }
}

macro_rules! unpack_data_body {
    ($token:ident, $r:ident, $dst:ident, $gcli:ident, $gtli:ident, $signs:ident, $left:ident, $gather:expr) => {{
        let groups = $dst.len() / 4;
        let gcli = $gcli
            .get(..$dst.len().div_ceil(4))
            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
        let (full, tail) = $dst.split_at_mut(groups * 4);
        full.fill(0);
        tail.fill(0);
        let threshold = u8x32::splat_t($token, $gtli);
        let mem = $r.mem;
        let mem_len = mem.len();
        let mut offset = $r.offset as usize;
        let mut bits_used = $r.bits_used;
        let mut left_bits = *$left;
        let sign_extra = u32::from(!$signs);
        for (chunk, gc) in full.chunks_mut(128).zip(gcli[..groups].chunks(32)) {
            let values = if gc.len() == 32 {
                u8x32::from_slice_t($token, gc)
            } else {
                let mut padded = [0; 32];
                padded[..gc.len()].copy_from_slice(gc);
                u8x32::from_array_t($token, padded)
            };
            let mut active = values.simd_gt(threshold).bitmask();
            while active != 0 {
                let group = active.trailing_zeros() as usize;
                let value = gc[group];
                let n = value as u32 - $gtli as u32;
                let total_bits = 4 * (n + sign_extra);
                let (planes, sign) =
                    if n <= 15 && offset + 8 <= mem_len && bits_used + total_bits <= 64 {
                        left_bits -= total_bits as i32;
                        if left_bits < 0 {
                            $r.offset = offset as u32;
                            $r.bits_used = bits_used;
                            *$left = left_bits;
                            return crate::error::located(Error::InvalidBitstream);
                        }
                        let word = u64::from_be_bytes(mem[offset..offset + 8].try_into().unwrap())
                            << bits_used;
                        let (planes, sign) = if !$signs {
                            ((word << 4) >> (64 - n * 4), (word >> 60) as u8)
                        } else {
                            (word >> (64 - n * 4), 0)
                        };
                        let t = bits_used + total_bits;
                        offset += (t >> 3) as usize;
                        bits_used = t & 7;
                        (planes, sign)
                    } else {
                        $r.offset = offset as u32;
                        $r.bits_used = bits_used;
                        *$left = left_bits;
                        let res = group_planes($r, $left, value, $gtli, $signs)?;
                        offset = $r.offset as usize;
                        bits_used = $r.bits_used;
                        left_bits = *$left;
                        res
                    };
                let lanes = ($gather)(planes);
                let packed = shift_group(lanes, value, $gtli, sign);
                let out: &mut [u16; 4] = (&mut chunk[group * 4..group * 4 + 4]).try_into().unwrap();
                *out = group_words(packed);
                active &= active - 1;
            }
        }
        $r.offset = offset as u32;
        $r.bits_used = bits_used;
        *$left = left_bits;
        let mut leftover = 0;
        if !tail.is_empty() && gcli[groups] > $gtli {
            let value = gcli[groups];
            let (planes, sign) = group_planes($r, $left, value, $gtli, $signs)?;
            let lanes = ($gather)(planes);
            let words = group_words(shift_group(lanes, value, $gtli, sign));
            if $signs {
                leftover = words[tail.len()..].iter().filter(|&&v| v != 0).count() as u8;
            }
            tail.copy_from_slice(&words[..tail.len()]);
        }
        Ok(leftover)
    }};
}

#[attune(_v4x_t(cfg(avx512)), _v4_t(cfg(avx512)), _v3_t, define(u8x32))]
fn k_unpack_data(
    token: Token,
    r: &mut BitReader<'_>,
    dst: &mut [u16],
    gcli: &[u8],
    gtli: u8,
    signs: bool,
    left: &mut i32,
) -> Result<u8> {
    unpack_data_body!(token, r, dst, gcli, gtli, signs, left, |bits: u64| {
        _pext_u64(bits, 0x8888_8888_8888_8888)
            | (_pext_u64(bits, 0x4444_4444_4444_4444) << 16)
            | (_pext_u64(bits, 0x2222_2222_2222_2222) << 32)
            | (_pext_u64(bits, 0x1111_1111_1111_1111) << 48)
    })
}

#[attune(_neon_t, _wasm128_t, _scalar_t, define(u8x32))]
fn k_unpack_data(
    token: Token,
    r: &mut BitReader<'_>,
    dst: &mut [u16],
    gcli: &[u8],
    gtli: u8,
    signs: bool,
    left: &mut i32,
) -> Result<u8> {
    unpack_data_body!(token, r, dst, gcli, gtli, signs, left, gather_lanes_scalar)
}

#[inline(always)]
fn group_planes(
    r: &mut BitReader<'_>,
    left: &mut i32,
    value: u8,
    gtli: u8,
    signs: bool,
) -> Result<(u64, u8)> {
    let n = value as u32 - gtli as u32;
    spend(left, 4 * (n + u32::from(!signs)))?;
    let sign = if !signs { r.nibble() } else { 0 };
    Ok((r.planes(n.min(15) * 4), sign))
}

#[inline(always)]
fn shift_group(mut lanes: u64, value: u8, gtli: u8, sign: u8) -> u64 {
    const SIGN_SPREAD: [u64; 16] = {
        let mut values = [0; 16];
        let mut i = 0;
        while i < 16 {
            let bits = i as u64;
            values[i] =
                ((bits & 8) << 12) | ((bits & 4) << 29) | ((bits & 2) << 46) | ((bits & 1) << 63);
            i += 1;
        }
        values
    };
    // Preserve the scalar oracle's lane truncation on corrupt GCLI.
    let shift = u32::from(gtli) & 15;
    if value > 15 {
        lanes &= (0xffff >> shift) * 0x0001_0001_0001_0001;
    }
    (lanes << shift) | SIGN_SPREAD[(sign & 15) as usize]
}

#[inline(always)]
fn group_words(packed: u64) -> [u16; 4] {
    [
        packed as u16,
        (packed >> 16) as u16,
        (packed >> 32) as u16,
        (packed >> 48) as u16,
    ]
}

pub(crate) fn unpack_data(
    r: &mut BitReader<'_>,
    dst: &mut [u16],
    gcli: &[u8],
    gtli: u8,
    signs: bool,
    left: &mut i32,
) -> Result<u8> {
    attuned!(
        k_unpack_data(r, dst, gcli, gtli, signs, left),
        [
            _v4x(cfg(avx512)),
            _v4(cfg(avx512)),
            _v3,
            _neon,
            _wasm128,
            _scalar
        ]
    )
}

fn unpack_sign_scalar(r: &mut BitReader<'_>, dst: &mut [u16], left: &mut i32) -> Result<()> {
    for v in dst.iter_mut() {
        if *v != 0 {
            spend(left, 1)?;
            *v |= (r.bit() as u16) << 15;
        }
    }
    Ok(())
}

/// Read up to thirty-two MSB-first stream bits into the low bits of the result.
/// The first stream bit is the most significant of those low bits. The reader's
/// zero-padded short-window behavior is retained for corrupt inputs.
#[inline(always)]
fn sign_window(r: &BitReader<'_>, bits: u32) -> u32 {
    debug_assert!((1..=32).contains(&bits));
    let at = r.offset as usize;
    let word = if let Some(bytes) = r.mem.get(at..at + 8) {
        u64::from_be_bytes(bytes.try_into().unwrap())
    } else {
        u64::from_be_bytes(core::array::from_fn(|i| r.at(at.saturating_add(i))))
    };
    ((word << r.bits_used) >> (64 - bits)) as u32
}

macro_rules! unpack_sign_body {
    ($token:ident, $r:ident, $dst:ident, $left:ident, $deposit:expr) => {{
        let mut offset = 0;
        while offset < $dst.len() {
            let n = ($dst.len() - offset).min(32);
            let chunk = &mut $dst[offset..offset + n];
            let mut padded = [0u16; 32];
            padded[..n].copy_from_slice(chunk);
            let zero = u16x16::splat_t($token, 0);
            let lo = u16x16::from_slice_t($token, &padded[..16])
                .simd_ne(zero)
                .bitmask();
            let hi = u16x16::from_slice_t($token, &padded[16..])
                .simd_ne(zero)
                .bitmask();
            let mask = (lo & 0xffff) | ((hi & 0xffff) << 16);
            let count = mask.count_ones();
            // Preserve the scalar failure exactly: when this step does not fit the
            // budget, resume the original coefficient-at-a-time contract there.
            if *$left < count as i32 {
                return unpack_sign_scalar($r, &mut $dst[offset..], $left);
            }
            *$left -= count as i32;
            if count != 0 {
                let raw = sign_window($r, count);
                let ordered = if count == 32 {
                    raw.reverse_bits()
                } else {
                    raw.reverse_bits() >> (32 - count)
                };
                let signs = ($deposit)(ordered, mask);
                let mut rest = mask;
                while rest != 0 {
                    let lane = rest.trailing_zeros() as usize;
                    chunk[lane] |= ((signs >> lane) as u16 & 1) << 15;
                    rest &= rest - 1;
                }
                $r.skip_bits(count);
            }
            offset += n;
        }
        Ok(())
    }};
}

#[attune(_v4x_t(cfg(avx512)), _v4_t(cfg(avx512)), _v3_t, define(u16x16))]
fn k_unpack_sign(
    token: Token,
    r: &mut BitReader<'_>,
    dst: &mut [u16],
    left: &mut i32,
) -> Result<()> {
    unpack_sign_body!(token, r, dst, left, |ordered, mask| _pdep_u32(
        ordered, mask
    ))
}

#[attune(_neon_t, _wasm128_t, _scalar_t, define(u16x16))]
fn k_unpack_sign(
    token: Token,
    r: &mut BitReader<'_>,
    dst: &mut [u16],
    left: &mut i32,
) -> Result<()> {
    unpack_sign_body!(token, r, dst, left, deposit_signs_scalar)
}

pub(crate) fn unpack_sign(
    r: &mut BitReader<'_>,
    dst: &mut [u16],
    leftover: u8,
    left: &mut i32,
) -> Result<()> {
    attuned!(
        k_unpack_sign(r, dst, left),
        [
            _v4x(cfg(avx512)),
            _v4(cfg(avx512)),
            _v3,
            _neon,
            _wasm128,
            _scalar
        ]
    )?;
    if !dst.len().is_multiple_of(4) {
        spend(left, leftover as u32)?;
        r.skip_bits(leftover as u32);
    }
    Ok(())
}

#[cfg(test)]
fn read_gcli_batched(
    r: &mut BitReader<'_>,
    band: &mut BandData<'_>,
    top: Option<Prediction<'_>>,
    bi: PrecinctBandInfo,
    y: usize,
    max_lines: usize,
    mode: u8,
    run: bool,
    left: &mut i32,
) -> Result<()> {
    let gw = bi.gcli_width as usize;
    let sw = bi.significance_width as usize;
    let vertical = mode & 1 != 0;
    let significance = mode & 2 != 0;
    if gw >= 16 && (!vertical || y != 0 || top.is_some()) {
        let count = if significance {
            (0..gw).filter(|&i| band.sig[y * sw + i / 8] == 0).count()
        } else {
            gw
        };
        if count >= 16 {
            let row = y * gw;
            let offset = if vertical { 0 } else { band.gtli };
            if let Some(bits) =
                crate::unary::run(r, *left, &mut band.gcli[row..row + count], offset)
            {
                if vertical || significance {
                    let gtli = band.gtli;
                    let top_gtli = if y == 0 {
                        top.map_or(gtli, |t| t.gtli)
                    } else {
                        gtli
                    };
                    let t = gtli.max(top_gtli);
                    let mut code = count;
                    // Scatter backward so writes cannot replace an unread code.
                    for i in (0..gw).rev() {
                        let significant = !significance || band.sig[y * sw + i / 8] == 0;
                        let m_top = if vertical {
                            if y == 0 {
                                top.unwrap().gcli[(max_lines - 1) * gw + i]
                            } else {
                                band.gcli[(y - 1) * gw + i]
                            }
                            .max(t)
                        } else {
                            gtli
                        };
                        band.gcli[row + i] = if significant {
                            code -= 1;
                            let x = band.gcli[row + code];
                            if vertical {
                                (m_top as i32
                                    + prediction_delta(x as i32, m_top as i32, gtli as i32))
                                    as u8
                            } else {
                                x
                            }
                        } else if vertical && !run {
                            m_top
                        } else {
                            gtli
                        };
                    }
                }
                spend(left, bits)?;
                r.skip_bits(bits);
                return Ok(());
            }
            // Provisional codes are confined to this row. The scalar path
            // rewrites it completely and preserves its corruption side effects.
        }
    }
    read_gcli(r, band, top, bi, y, max_lines, mode, run, left)
}

#[inline(never)]
fn read_gcli(
    r: &mut BitReader<'_>,
    band: &mut BandData<'_>,
    top: Option<Prediction<'_>>,
    bi: PrecinctBandInfo,
    y: usize,
    max_lines: usize,
    mode: u8,
    run: bool,
    left: &mut i32,
) -> Result<()> {
    let gw = bi.gcli_width as usize;
    let sw = bi.significance_width as usize;
    let vertical = mode & 1 != 0;
    let significance = mode & 2 != 0;
    let gtli = band.gtli;
    let mut vlc = VlcReader::new(r, *left);
    let mut invalid = false;

    macro_rules! next_vlc {
        () => {
            match vlc.next() {
                Ok(value) => value as i32,
                Err(_) => {
                    invalid = true;
                    -1
                }
            }
        };
    }

    if !vertical {
        let dst = &mut band.gcli[y * gw..y * gw + gw];
        if !significance {
            for slot in dst.iter_mut() {
                let x = next_vlc!();
                *slot = gtli.wrapping_add(x as u8);
            }
        } else {
            let sig_row = &band.sig[y * sw..y * sw + sw];
            for (chunk, &sig) in dst.chunks_mut(8).zip(sig_row) {
                if sig == 0 {
                    for slot in chunk.iter_mut() {
                        let x = next_vlc!();
                        *slot = gtli.wrapping_add(x as u8);
                    }
                } else {
                    chunk.fill(gtli);
                }
            }
        }
    } else {
        let (top_row, dst, t) = if y == 0 {
            let top = top.ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
            let top_row = &top.gcli[(max_lines - 1) * gw..max_lines * gw];
            let dst = &mut band.gcli[..gw];
            (top_row, dst, gtli.max(top.gtli))
        } else {
            let (before, after) = band.gcli.split_at_mut(y * gw);
            let top_row = &before[(y - 1) * gw..y * gw];
            let dst = &mut after[..gw];
            (top_row, dst, gtli)
        };
        if !significance {
            for (slot, &top_val) in dst.iter_mut().zip(top_row) {
                let m_top = top_val.max(t);
                let x = next_vlc!();
                *slot = (m_top as i32 + prediction_delta(x, m_top as i32, gtli as i32)) as u8;
            }
        } else {
            let sig_row = &band.sig[y * sw..y * sw + sw];
            for ((chunk, top_chunk), &sig) in dst.chunks_mut(8).zip(top_row.chunks(8)).zip(sig_row)
            {
                if sig == 0 {
                    for (slot, &top_val) in chunk.iter_mut().zip(top_chunk) {
                        let m_top = top_val.max(t);
                        let x = next_vlc!();
                        *slot =
                            (m_top as i32 + prediction_delta(x, m_top as i32, gtli as i32)) as u8;
                    }
                } else if !run {
                    for (slot, &top_val) in chunk.iter_mut().zip(top_chunk) {
                        *slot = top_val.max(t);
                    }
                } else {
                    chunk.fill(gtli);
                }
            }
        }
    }

    if invalid {
        crate::error::located(Error::InvalidBitstream)
    } else {
        vlc.finish(r, left)
    }
}

fn prediction_delta(x: i32, prediction: i32, gtli: i32) -> i32 {
    let threshold = (prediction - gtli).max(0);
    if x > 2 * threshold {
        x - threshold
    } else if x & 1 != 0 {
        -((x + 1) / 2)
    } else {
        x / 2
    }
}

#[cfg(zenjpegxs_internal_tests)]
pub(crate) mod test_access {
    use super::*;

    pub(crate) fn unary(r: &mut BitReader<'_>, left: &mut i32) -> Result<u8> {
        let mut reader = VlcReader::new(r, *left);
        let value = reader.next()?;
        reader.finish(r, left)?;
        Ok(value)
    }
    pub(crate) fn delta(value: i32, prediction: i32, gtli: i32) -> i32 {
        super::prediction_delta(value, prediction, gtli)
    }
    pub(crate) fn gcli(
        r: &mut BitReader<'_>,
        gcli: &mut [u8],
        sig: &mut [u8],
        gtli: u8,
        top: Option<(&[u8], u8)>,
        width: u32,
        sig_width: u32,
        y: usize,
        max_lines: usize,
        mode: u8,
        run: bool,
        left: &mut i32,
    ) -> Result<()> {
        let mut leftovers = [0; MAX_BAND_LINES];
        let mut band = BandData {
            coeff: &mut [],
            gcli,
            sig,
            gtli,
            leftover: &mut leftovers,
        };
        let top = top.map(|(gcli, gtli)| Prediction { gcli, gtli });
        let info = PrecinctBandInfo {
            gcli_width: width,
            significance_width: sig_width,
            ..Default::default()
        };
        super::read_gcli(r, &mut band, top, info, y, max_lines, mode, run, left)
    }
}
fn finish_subpacket(
    r: &mut BitReader<'_>,
    start: u32,
    expected: u32,
    left: &mut i32,
) -> Result<()> {
    r.align();
    *left -= *left & 7;
    let actual = r.offset - start;
    if actual > expected {
        return crate::error::located(Error::InvalidBitstream);
    }
    let padding = expected - actual;
    if !r.enough_bytes(padding) {
        return crate::error::located(Error::InvalidBitstream);
    }
    r.add_padding(padding);
    spend(left, padding * 8)
}

fn fuse_deadzone_inv_sign(data: &mut [u16], gcli: &[u8], gtli: u8) -> Result<()> {
    crate::quant::dequantize_inv_sign_deadzone(data, gcli, gtli)
}

pub(crate) fn unpack_precinct(
    r: &mut BitReader<'_>,
    p: &mut DecPrecinct,
    coefficients: &mut CoefficientView<'_>,
    top: Option<&DecPrecinct>,
    pi: &Pi,
    info: &PrecinctInfo,
    d: &HeaderDynamic,
) -> Result<()> {
    if !r.enough_bytes(5 + (pi.bands_num_exists * 2).div_ceil(8)) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    let bytes = r.u24();
    if bytes > crate::header::PRECINCT_MAX_BYTES {
        return crate::error::located(Error::InvalidBitstream);
    }
    let quant = r.u8();
    let refinement = r.u8();
    let long = d.lh != 0 || !pi.use_short_header;
    let mut modes = [0u8; MAX_BANDS];
    for b in 0..pi.bands_num_all as usize {
        let g = pi.global_band_info[b];
        if g.band_id == BAND_NOT_EXIST {
            continue;
        }
        modes[b] = r.bits2();
        if top.is_none() && modes[b] & 1 != 0 {
            return crate::error::located(Error::InvalidBitstream);
        }
        let band = pi.components[g.comp_id as usize].bands[g.band_id as usize];
        p.bands[g.comp_id as usize][g.band_id as usize].gtli =
            compute_truncation(band.gain, band.priority, quant, refinement);
    }
    r.align();
    if !r.enough_bytes(bytes) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    let start_precinct = r.offset;
    let mut left = (bytes * 8) as i32;
    p.band_nz = [0; MAX_COMPONENTS];
    for (packet_idx, pkt) in pi.packets[..pi.packets_num as usize].iter().enumerate() {
        let y = pkt.line_idx as usize;
        let bands = &info.packet_bands[packet_idx];
        if !bands.valid {
            return crate::error::located(Error::InvalidBitstream);
        }
        if bands.as_slice().is_empty() {
            continue;
        }
        let header_bytes = if long { 7 } else { 5 };
        spend(&mut left, header_bytes * 8)?;
        if !r.enough_bytes(header_bytes) {
            return crate::error::located(Error::BitstreamTooShort);
        }
        let at = r.offset as usize;
        let raw = r.at(at) >> 7 != 0;
        let (data_len, gcli_len, sign_len) = if long {
            (
                ((r.at(at) & 127) as u32) << 13
                    | (r.at(at + 1) as u32) << 5
                    | (r.at(at + 2) as u32) >> 3,
                ((r.at(at + 2) & 7) as u32) << 17
                    | (r.at(at + 3) as u32) << 9
                    | (r.at(at + 4) as u32) << 1
                    | (r.at(at + 5) as u32) >> 7,
                ((r.at(at + 5) & 127) as u32) << 8 | r.at(at + 6) as u32,
            )
        } else {
            (
                ((r.at(at) & 127) as u32) << 8 | r.at(at + 1) as u32,
                (r.at(at + 2) as u32) << 5 | (r.at(at + 3) as u32) >> 3,
                ((r.at(at + 3) & 7) as u32) << 8 | r.at(at + 4) as u32,
            )
        };
        r.offset += header_bytes;
        if left < ((data_len + gcli_len + sign_len) * 8) as i32 {
            return crate::error::located(Error::InvalidBitstream);
        }
        if !raw {
            for &idx in bands.as_slice() {
                let idx = idx as usize;
                let g = pi.global_band_info[idx];
                let c = g.comp_id as usize;
                let b = g.band_id as usize;
                let bi = info.b_info[c][b];
                if modes[idx] & 2 != 0 {
                    let sw = bi.significance_width as usize;
                    spend(&mut left, sw as u32)?;
                    let band = p.data_mut(c, b, coefficients, pi)?;
                    for i in 0..sw {
                        band.sig[y * sw + i] = r.bit();
                    }
                }
            }
            r.align();
            left -= left & 7;
        }
        let start = r.offset;
        for &idx in bands.as_slice() {
            let idx = idx as usize;
            let g = pi.global_band_info[idx];
            let c = g.comp_id as usize;
            let b = g.band_id as usize;
            let bi = info.b_info[c][b];
            let mut band = p.data_mut(c, b, coefficients, pi)?;
            if raw {
                let gw = bi.gcli_width as usize;
                spend(&mut left, gw as u32 * 4)?;
                r.raw_gclis(&mut band.gcli[y * gw..(y + 1) * gw]);
            } else {
                read_gcli(
                    r,
                    &mut band,
                    top.map(|t| t.prediction(c, b)),
                    bi,
                    y,
                    pi.components[c].bands[b].height_lines_num as usize,
                    modes[idx],
                    d.rm != 0,
                    &mut left,
                )?;
            }
        }
        finish_subpacket(r, start, gcli_len, &mut left)?;
        let start = r.offset;
        for &idx in bands.as_slice() {
            let idx = idx as usize;
            let g = pi.global_band_info[idx];
            let c = g.comp_id as usize;
            let b = g.band_id as usize;
            let bi = info.b_info[c][b];
            let active = {
                let band = p.data_mut(c, b, coefficients, pi)?;
                let off = y * pi.components[c].bands[b].width as usize;
                let dst = band
                    .coeff
                    .get_mut(off..off + bi.width as usize)
                    .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                let gw = bi.gcli_width as usize;
                let bits_before = left;
                band.leftover[y] = unpack_data(
                    r,
                    dst,
                    &band.gcli[y * gw..(y + 1) * gw],
                    band.gtli,
                    d.fs != 0,
                    &mut left,
                )?;
                if d.fs == 0 && d.qpih == 0 {
                    fuse_deadzone_inv_sign(dst, &band.gcli[y * gw..(y + 1) * gw], band.gtli)?;
                }
                left != bits_before
            };
            if active {
                p.band_nz[c] |= 1u64 << (4 * b + y);
            }
        }
        finish_subpacket(r, start, data_len, &mut left)?;
        if d.fs != 0 {
            let start = r.offset;
            for &idx in bands.as_slice() {
                let idx = idx as usize;
                let g = pi.global_band_info[idx];
                let c = g.comp_id as usize;
                let b = g.band_id as usize;
                let bi = info.b_info[c][b];
                let has_nz = p.band_nz[c] & (1u64 << (4 * b + y)) != 0;
                let band = p.data_mut(c, b, coefficients, pi)?;
                let off = y * pi.components[c].bands[b].width as usize;
                let row = &mut band.coeff[off..off + bi.width as usize];
                if has_nz {
                    unpack_sign(r, row, band.leftover[y], &mut left)?;
                }
                if d.qpih == 0 {
                    let gw = bi.gcli_width as usize;
                    fuse_deadzone_inv_sign(row, &band.gcli[y * gw..(y + 1) * gw], band.gtli)?;
                }
            }
            finish_subpacket(r, start, sign_len, &mut left)?;
        }
    }
    let actual = r.offset - start_precinct;
    if actual > bytes {
        return crate::error::located(Error::InvalidBitstream);
    }
    r.add_padding(bytes - actual);
    Ok(())
}

pub(crate) fn reconstruct_coefficients(
    p: &mut DecPrecinct,
    coefficients: &mut CoefficientView<'_>,
    pi: &Pi,
    info: &PrecinctInfo,
    uniform: bool,
    fused_deadzone: bool,
) -> Result<()> {
    for c in 0..pi.comps_num as usize {
        for b in 0..pi.components[c].bands_num as usize {
            let bi = info.b_info[c][b];
            let band = p.data_mut(c, b, coefficients, pi)?;
            let fullw = pi.components[c].bands[b].width as usize;
            for y in 0..bi.height as usize {
                let data = &mut band.coeff[y * fullw..y * fullw + bi.width as usize];
                let gw = bi.gcli_width as usize;
                if !fused_deadzone {
                    crate::quant::dequantize(
                        data,
                        &band.gcli[y * gw..(y + 1) * gw],
                        band.gtli,
                        uniform,
                    )?;
                    crate::kernels::inv_sign(data);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use archmage::testing::{CompileTimePolicy, for_each_token_permutation};

    #[test]
    fn batched_gcli_rows_preserve_scalar_predictions_errors_and_cursor() {
        fn drive(
            scalar: bool,
            gw: usize,
            start: u32,
            mode: u8,
            case: usize,
        ) -> (Result<()>, alloc::vec::Vec<u8>, u32, u32, i32) {
            let sw = gw.div_ceil(8);
            let y = case % 2;
            let gtli = [0, 2, 7, 15][case % 4];
            let pattern = [0, 255, 85, 170, 240, 15, 127, 254][case % 8];
            let mut input = [pattern; 64];
            if case >= 24 {
                input.fill(0);
                for bit in 4..36 {
                    input[bit / 8] |= 128 >> (bit % 8);
                }
            }
            let length = [0, 1, 16, 64][case % 4];
            let mut reader = BitReader::new(&input[..length]);
            reader.bits_used = start;
            let mut left = [0, 133, 512][case % 3];
            let mut gcli: alloc::vec::Vec<u8> =
                (0..gw * 2).map(|i| ((i * 7 + case) & 15) as u8).collect();
            let prediction: alloc::vec::Vec<u8> =
                (0..gw * 2).map(|i| ((i * 3 + case) & 15) as u8).collect();
            let top = if case.is_multiple_of(5) {
                None
            } else {
                Some(Prediction {
                    gcli: &prediction,
                    gtli: 3,
                })
            };
            let mut sig: alloc::vec::Vec<u8> = (0..sw * 2)
                .map(|i| ((i + case).is_multiple_of(3)) as u8)
                .collect();
            let mut leftovers = [0; MAX_BAND_LINES];
            let mut band = BandData {
                coeff: &mut [],
                gcli: &mut gcli,
                sig: &mut sig,
                gtli,
                leftover: &mut leftovers,
            };
            let info = PrecinctBandInfo {
                gcli_width: gw as u32,
                significance_width: sw as u32,
                ..Default::default()
            };
            let result = if scalar {
                read_gcli(
                    &mut reader,
                    &mut band,
                    top,
                    info,
                    y,
                    2,
                    mode,
                    !case.is_multiple_of(2),
                    &mut left,
                )
            } else {
                read_gcli_batched(
                    &mut reader,
                    &mut band,
                    top,
                    info,
                    y,
                    2,
                    mode,
                    !case.is_multiple_of(2),
                    &mut left,
                )
            };
            (result, gcli, reader.offset, reader.bits_used, left)
        }
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for gw in [0, 1, 15, 16, 17, 31, 32, 33, 63, 64, 65, 127, 128, 129] {
                for start in 0..8 {
                    for mode in 0..4 {
                        for case in 0..32 {
                            assert_eq!(
                                drive(false, gw, start, mode, case),
                                drive(true, gw, start, mode, case),
                                "gw={gw} start={start} mode={mode} case={case} {permutation}"
                            );
                        }
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }

    #[test]
    fn sign_rows_match_scalar_exactly_including_budget_failure_and_cursor() {
        fn scalar_full(
            r: &mut BitReader<'_>,
            dst: &mut [u16],
            leftover: u8,
            left: &mut i32,
        ) -> Result<()> {
            unpack_sign_scalar(r, dst, left)?;
            if !dst.len().is_multiple_of(4) {
                spend(left, leftover as u32)?;
                r.skip_bits(leftover as u32);
            }
            Ok(())
        }
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for width in (0usize..=70).chain([127, 128, 129, 255]) {
                for start in 0..8 {
                    for density in 0..5 {
                        for budget in [0, 1, 7, 23, 100_000] {
                            let input: [u8; 96] = core::array::from_fn(|i| {
                                (i * 43 + width * 17 + start as usize * 19) as u8
                            });
                            let coefficients: Vec<u16> = (0..width)
                                .map(|i| {
                                    let live = match density {
                                        0 => i % 3 == 0,
                                        1 => i % 2 == 0,
                                        2 => true,
                                        3 => i % 5 != 0,
                                        _ => i == width - 1,
                                    };
                                    if live {
                                        ((i as u16 + 1) * 37) & 0x7fff
                                    } else {
                                        0
                                    }
                                })
                                .collect();
                            for short_input in [false, true] {
                                let len = if short_input { 2 } else { input.len() };
                                let mut expected_r = BitReader::new(&input[..len]);
                                expected_r.bits_used = start;
                                let mut actual_r = expected_r;
                                let mut expected = coefficients.clone();
                                let mut actual = coefficients.clone();
                                let mut expected_left = budget;
                                let mut actual_left = budget;
                                let leftover = (width % 4) as u8;
                                let expected_result = scalar_full(
                                    &mut expected_r,
                                    &mut expected,
                                    leftover,
                                    &mut expected_left,
                                );
                                let actual_result = unpack_sign(
                                    &mut actual_r,
                                    &mut actual,
                                    leftover,
                                    &mut actual_left,
                                );
                                assert_eq!(actual_result, expected_result, "{permutation}");
                                assert_eq!(
                                    actual, expected,
                                    "w={width} start={start} d={density} b={budget} short={short_input} {permutation}"
                                );
                                assert_eq!(
                                    (actual_r.offset, actual_r.bits_used, actual_left),
                                    (expected_r.offset, expected_r.bits_used, expected_left),
                                    "cursor/budget w={width} start={start} d={density} b={budget} short={short_input} {permutation}"
                                );
                            }
                        }
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }

    #[test]
    fn invalid_unary_codes_finish_the_gcli_row_without_committing_cursor() {
        // Packing.c's scalar contract, also checked by the unchanged upstream
        // run-vs-C corruption fixture: -1 is written into zero-prediction
        // output as gtli-1; vertical prediction retains its predictor.
        fn check(input: [u8; 8], expected: &[u8], mode: u8, sig: &mut [u8]) {
            let mut r = BitReader::new(&input);
            let mut gcli = alloc::vec![0;expected.len()];
            let prediction = alloc::vec![4;expected.len()];
            let top = Prediction {
                gcli: &prediction,
                gtli: 3,
            };
            let mut leftovers = [0; MAX_BAND_LINES];
            let mut band = BandData {
                coeff: &mut [],
                gcli: &mut gcli,
                sig,
                gtli: 2,
                leftover: &mut leftovers,
            };
            let info = PrecinctBandInfo {
                gcli_width: expected.len() as u32,
                significance_width: expected.len().div_ceil(8) as u32,
                ..Default::default()
            };
            let mut left = 64;
            assert_eq!(
                read_gcli(
                    &mut r,
                    &mut band,
                    Some(top),
                    info,
                    0,
                    1,
                    mode,
                    false,
                    &mut left
                ),
                crate::error::located(Error::InvalidBitstream)
            );
            assert_eq!(gcli, expected);
            assert_eq!((r.offset, r.bits_used, left), (0, 0, 64));
        }
        for mode in [0, 2] {
            check([0xff; 8], &[1; 5], mode, &mut [0]);
            check(
                [0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
                &[2, 1, 1, 1, 1],
                mode,
                &mut [0],
            );
        }
        check([0xff; 8], &[1, 1, 1, 1, 1, 1, 1, 1, 2], 2, &mut [0, 1]);
        for mode in [1, 3] {
            check([0xff; 8], &[4; 5], mode, &mut [0]);
        }
    }

    #[test]
    fn grouped_planes_match_c_including_corrupt_gcli_and_budget_errors() {
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for gtli in 0..=15 {
                for width in (0usize..=65).chain([127, 128, 129, 255, 256, 257]) {
                    let input: [u8; 544] =
                        core::array::from_fn(|i| (i * 79 + width * 13 + gtli as usize * 17) as u8);
                    for corrupt in [false, true] {
                        let gcli: Vec<u8> = (0..width.div_ceil(4))
                            .map(|i| {
                                let value = i * 37 + width + gtli as usize;
                                if corrupt {
                                    value as u8
                                } else {
                                    (value & 15) as u8
                                }
                            })
                            .collect();
                        for signs in [false, true] {
                            for start in [0, 4] {
                                for budget in [0, 17, 100_000] {
                                    let (error, expected, used, left, leftover) =
                                        zenjpegxs_cref::kernels::unpack_groups(
                                            &input, width, &gcli, gtli, signs, start, budget,
                                        );
                                    let mut reader = BitReader::new(&input);
                                    reader.bits_used = start;
                                    let mut output = alloc::vec![0xa55a; width];
                                    let mut actual_left = budget;
                                    let result = unpack_data(
                                        &mut reader,
                                        &mut output,
                                        &gcli,
                                        gtli,
                                        signs,
                                        &mut actual_left,
                                    );
                                    assert_eq!(result.is_ok(), error == 0, "{permutation}");
                                    assert_eq!(reader.offset * 8 + reader.bits_used, used);
                                    assert_eq!(actual_left, left);
                                    if let Ok(actual_leftover) = result {
                                        assert_eq!(output, expected, "{permutation}");
                                        assert_eq!(actual_leftover, leftover);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }
}
