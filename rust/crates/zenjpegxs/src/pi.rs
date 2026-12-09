//! Picture information: band topology, precinct geometry and packet inclusion.
//! Ports `Pi.c`, `PiEnc.c` and `EncDec.c`.

use crate::error::{Error, Result};
use crate::types::ProxyMode;

pub(crate) const MAX_COMPONENTS: usize = 4;
pub(crate) const MAX_DECOMP_H: u32 = 5;
pub(crate) const MAX_DECOMP_V: u32 = 2;
pub(crate) const MAX_BANDS_PER_COMPONENT: usize = 10;
pub(crate) const MAX_BANDS: usize = 40;
pub(crate) const MAX_PACKETS: usize = 30;
pub(crate) const MAX_BAND_LINES: usize = 4;
pub(crate) const BAND_NOT_EXIST: u8 = 0xff;
pub(crate) const TRUNCATION_MAX: u8 = 15;
pub(crate) const GROUP_SIZE: u32 = 4;
pub(crate) const SIGNIFICANCE_GROUP_SIZE: u32 = 8;

pub(crate) const PRECINCT_NORMAL: usize = 0;
pub(crate) const PRECINCT_NORMAL_LAST: usize = 1;
pub(crate) const PRECINCT_LAST_NORMAL: usize = 2;
pub(crate) const PRECINCT_LAST: usize = 3;

#[inline]
pub(crate) const fn div_round_up(val: u32, round: u32) -> u32 {
    val.div_ceil(round)
}

#[inline]
pub(crate) const fn bits_to_bytes(bits: u32) -> u32 {
    (bits + 7) >> 3
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct PrecinctBandInfo {
    pub width: u32,
    pub gcli_width: u32,
    pub significance_width: u32,
    pub height: u32,
}

// Packet membership depends only on the picture geometry and precinct shape.
// Store compact global-band indices once, rather than allocating or filtering
// the same topology on every entropy-coding pass.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PacketBands {
    pub indices: [u8; MAX_BANDS],
    pub count: u8,
    pub valid: bool,
}
impl Default for PacketBands {
    fn default() -> Self {
        Self {
            indices: [0; MAX_BANDS],
            count: 0,
            valid: true,
        }
    }
}
impl PacketBands {
    pub(crate) fn as_slice(&self) -> &[u8] {
        &self.indices[..self.count as usize]
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PrecinctInfo {
    pub packets_exist_num: i32,
    pub b_info: [[PrecinctBandInfo; MAX_BANDS_PER_COMPONENT]; MAX_COMPONENTS],
    pub packet_size_gcli_raw_bytes: [u32; MAX_PACKETS],
    pub packet_bands: [PacketBands; MAX_PACKETS],
}

impl Default for PrecinctInfo {
    fn default() -> Self {
        Self {
            packets_exist_num: 0,
            b_info: [[PrecinctBandInfo::default(); MAX_BANDS_PER_COMPONENT]; MAX_COMPONENTS],
            packet_size_gcli_raw_bytes: [0; MAX_PACKETS],
            packet_bands: [PacketBands::default(); MAX_PACKETS],
        }
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Packet {
    pub band_start: u32,
    pub band_stop: u32,
    pub line_idx: u32,
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Band {
    pub band_id: u32,
    pub width: u32,
    pub height: u32,
    pub height_lines_num: u32,
    pub gain: u8,
    pub priority: u8,
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Component {
    pub sx: u32,
    pub sy: u32,
    pub width: u32,
    pub height: u32,
    pub decom_h: u32,
    pub decom_v: u32,
    pub precinct_height: u32,
    pub bands_num: u32,
    pub bands: [Band; MAX_BANDS_PER_COMPONENT],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GlobalBand {
    pub comp_id: u8,
    pub band_id: u8,
}

#[derive(Clone, Debug)]
pub(crate) struct Pi {
    pub comps_num: u32,
    pub width: u32,
    pub height: u32,
    pub decom_h: u32,
    pub decom_v: u32,
    pub bands_num_all: u32,
    pub bands_num_exists: u32,
    pub coeff_group_size: u32,
    pub significance_group_size: u32,
    pub sd: u32,
    pub precincts_per_slice: u32,
    pub precincts_col_num: u32,
    pub precincts_line_num: u32,
    pub slice_num: u32,
    pub use_short_header: bool,
    pub components: [Component; MAX_COMPONENTS],
    pub global_band_info: [GlobalBand; MAX_BANDS],
    pub packets_num: u32,
    pub packets: [Packet; MAX_PACKETS],
    pub p_info: [PrecinctInfo; 4],
}

fn set_precinct(group: u32, sig: u32, width: u32, height: u32) -> PrecinctBandInfo {
    let gcli_width = div_round_up(width, group);
    PrecinctBandInfo {
        width,
        height,
        gcli_width,
        significance_width: div_round_up(gcli_width, sig),
    }
}

impl Pi {
    fn calc_precinct_dimension(&mut self, for_encoder: bool, precinct_width: u32) {
        self.precincts_line_num = div_round_up(self.height, 1 << self.decom_v);
        let (g, s) = (self.coeff_group_size, self.significance_group_size);
        if precinct_width == 0 {
            self.precincts_col_num = 1;
            for c in 0..self.comps_num as usize {
                for b in 0..self.components[c].bands_num as usize {
                    let band = self.components[c].bands[b];
                    let height_norm = band.height_lines_num;
                    let height_last = band
                        .height
                        .wrapping_sub((self.precincts_line_num - 1).wrapping_mul(height_norm));
                    self.p_info[PRECINCT_NORMAL].b_info[c][b] =
                        set_precinct(g, s, band.width, height_norm);
                    self.p_info[PRECINCT_NORMAL_LAST].b_info[c][b] =
                        set_precinct(g, s, band.width, height_norm);
                    self.p_info[PRECINCT_LAST_NORMAL].b_info[c][b] =
                        set_precinct(g, s, band.width, height_last);
                    self.p_info[PRECINCT_LAST].b_info[c][b] =
                        set_precinct(g, s, band.width, height_last);
                }
            }
        } else {
            let mut sx_max = 0;
            for c in 0..self.comps_num as usize {
                sx_max = sx_max.max(self.components[c].sx);
            }
            let cs = 8u32
                .wrapping_mul(precinct_width)
                .wrapping_mul(sx_max)
                .wrapping_mul(1 << self.decom_h);
            self.precincts_col_num = self
                .width
                .wrapping_add(cs)
                .wrapping_sub(1)
                .checked_div(cs)
                .unwrap_or(0);
            for c in 0..self.comps_num as usize {
                let comp = self.components[c];
                for b in 0..comp.bands_num as usize {
                    let band = comp.bands[b];
                    let (w_b, w_c, s_x) = (band.width, comp.width, comp.sx);
                    let height_norm = band.height_lines_num;
                    let denom = s_x.wrapping_mul(w_c);
                    let width_norm = if w_b % 2 != 0 {
                        cs.wrapping_mul(w_b).checked_div(denom).unwrap_or(0)
                    } else {
                        cs.wrapping_mul(w_b)
                            .wrapping_add(denom)
                            .wrapping_sub(1)
                            .checked_div(denom)
                            .unwrap_or(0)
                    };
                    let width_last = w_b.wrapping_sub(
                        self.precincts_col_num
                            .wrapping_sub(1)
                            .wrapping_mul(width_norm),
                    );
                    let height_last = band
                        .height
                        .wrapping_sub((self.precincts_line_num - 1).wrapping_mul(height_norm));
                    self.p_info[PRECINCT_NORMAL].b_info[c][b] =
                        set_precinct(g, s, width_norm, height_norm);
                    self.p_info[PRECINCT_NORMAL_LAST].b_info[c][b] =
                        set_precinct(g, s, width_last, height_norm);
                    self.p_info[PRECINCT_LAST_NORMAL].b_info[c][b] =
                        set_precinct(g, s, width_norm, height_last);
                    self.p_info[PRECINCT_LAST].b_info[c][b] =
                        set_precinct(g, s, width_last, height_last);
                }
            }
        }
        for info in &mut self.p_info {
            for (packet, membership) in self.packets[..self.packets_num as usize]
                .iter()
                .zip(&mut info.packet_bands)
            {
                for idx in packet.band_start as usize..packet.band_stop as usize {
                    let g = self.global_band_info[idx];
                    if g.band_id == BAND_NOT_EXIST || g.comp_id == BAND_NOT_EXIST {
                        membership.valid = false;
                        continue;
                    }
                    if packet.line_idx < info.b_info[g.comp_id as usize][g.band_id as usize].height
                    {
                        membership.indices[membership.count as usize] = idx as u8;
                        membership.count += 1;
                    }
                }
            }
        }
        if for_encoder {
            self.p_info[PRECINCT_NORMAL].packets_exist_num = self.packets_num as i32;
            self.p_info[PRECINCT_NORMAL_LAST].packets_exist_num = self.packets_num as i32;
            let mut packets_num = 0;
            for p in 0..self.packets_num as usize {
                let pkt = self.packets[p];
                let mut skip = true;
                for band_idx in pkt.band_start..pkt.band_stop {
                    let g = self.global_band_info[band_idx as usize];
                    if pkt.line_idx
                        < self.p_info[PRECINCT_LAST_NORMAL].b_info[g.comp_id as usize]
                            [g.band_id as usize]
                            .height
                    {
                        skip = false;
                        break;
                    }
                }
                if !skip {
                    packets_num += 1;
                }
            }
            self.p_info[PRECINCT_LAST_NORMAL].packets_exist_num = packets_num;
            self.p_info[PRECINCT_LAST].packets_exist_num = -1;
            for t in 0..4 {
                for p in 0..self.packets_num as usize {
                    let pkt = self.packets[p];
                    let mut bits = 0u32;
                    for band_idx in pkt.band_start..pkt.band_stop {
                        let g = self.global_band_info[band_idx as usize];
                        let bi = self.p_info[t].b_info[g.comp_id as usize][g.band_id as usize];
                        if pkt.line_idx < bi.height {
                            bits += bi.gcli_width * 4;
                        }
                    }
                    self.p_info[t].packet_size_gcli_raw_bytes[p] = bits_to_bytes(bits);
                }
            }
        } else {
            for t in 0..4 {
                self.p_info[t].packets_exist_num = -1;
            }
        }
    }

    fn calc_packet_inclusion(&mut self) {
        let comp_with_decomp = self.comps_num - self.sd;
        let mut n = 0usize;
        let band_stop = self.decom_h.max(self.decom_v) - self.decom_h.min(self.decom_v) + 1;
        self.packets[n] = Packet {
            line_idx: 0,
            band_start: 0,
            band_stop: band_stop * comp_with_decomp,
        };
        n += 1;
        let c0_bands = self.components[0].bands_num;
        for band_start in band_stop..c0_bands {
            let start = band_start * comp_with_decomp;
            let mut stop = start;
            for i in start..(band_start + 1) * comp_with_decomp {
                if self.global_band_info[i as usize].band_id != BAND_NOT_EXIST {
                    stop += 1;
                }
            }
            self.packets[n] = Packet {
                line_idx: 0,
                band_start: start,
                band_stop: stop,
            };
            n += 1;
        }
        for band_start in band_stop..c0_bands {
            if self.components[0].bands[band_start as usize].height_lines_num == 1 {
                continue;
            }
            let start = band_start * comp_with_decomp;
            let mut stop = start;
            for i in start..(band_start + 1) * comp_with_decomp {
                let g = self.global_band_info[i as usize];
                if g.band_id != BAND_NOT_EXIST
                    && self.components[g.comp_id as usize].bands[g.band_id as usize]
                        .height_lines_num
                        > 1
                {
                    stop += 1;
                }
            }
            self.packets[n] = Packet {
                line_idx: 1,
                band_start: start,
                band_stop: stop,
            };
            n += 1;
        }
        for (n_bands, c) in (comp_with_decomp * c0_bands..).zip(comp_with_decomp..self.comps_num) {
            for line in 0..self.components[c as usize].bands[0].height_lines_num {
                if n >= MAX_PACKETS {
                    break;
                }
                self.packets[n] = Packet {
                    line_idx: line,
                    band_start: n_bands,
                    band_stop: n_bands + 1,
                };
                n += 1;
            }
        }
        self.packets_num = n as u32;
    }

    /// `pi_compute()`.
    pub(crate) fn compute(
        for_encoder: bool,
        comps_num: u32,
        group_size: u32,
        sig_group_size: u32,
        width: u32,
        height: u32,
        decom_h: u32,
        decom_v: u32,
        sd: u32,
        sx: &[u32; 4],
        sy: &[u32; 4],
        precinct_width: u32,
        slice_height: u32,
    ) -> Result<Pi> {
        if sd > comps_num
            || decom_v > decom_h
            || decom_h > MAX_DECOMP_H
            || decom_v > MAX_DECOMP_V
            || comps_num as usize > MAX_COMPONENTS
            || slice_height == 0
        {
            return crate::error::located(Error::BadParameter);
        }
        let precinct_height = 1u32 << decom_v;
        if slice_height < height && !slice_height.is_multiple_of(precinct_height) {
            return crate::error::located(Error::BadParameter);
        }
        let mut pi = Pi {
            comps_num,
            width,
            height,
            decom_h,
            decom_v,
            bands_num_all: 0,
            bands_num_exists: 0,
            coeff_group_size: group_size,
            significance_group_size: sig_group_size,
            sd,
            precincts_per_slice: div_round_up(slice_height, precinct_height),
            precincts_col_num: 0,
            precincts_line_num: 0,
            slice_num: div_round_up(height, slice_height),
            use_short_header: false,
            components: [Component::default(); MAX_COMPONENTS],
            global_band_info: [GlobalBand {
                comp_id: BAND_NOT_EXIST,
                band_id: BAND_NOT_EXIST,
            }; MAX_BANDS],
            packets_num: 0,
            packets: [Packet::default(); MAX_PACKETS],
            p_info: Default::default(),
        };
        let comp_with_decomp = comps_num - sd;
        for c in 0..comps_num as usize {
            if sx[c] < 1 || sy[c] < 1 {
                return crate::error::located(Error::BadParameter);
            }
            let comp = &mut pi.components[c];
            comp.sx = sx[c];
            comp.sy = sy[c];
            comp.width = width / comp.sx;
            comp.height = height / comp.sy;
            comp.precinct_height = precinct_height / comp.sy;
            if comp.precinct_height == 0 {
                return crate::error::located(Error::BadParameter);
            }
            if (c as u32) < comp_with_decomp {
                comp.decom_h = decom_h;
                if decom_v < comp.sy / 2 {
                    return crate::error::located(Error::BadParameter);
                }
                comp.decom_v = decom_v - comp.sy / 2;
            } else {
                comp.decom_h = 0;
                comp.decom_v = 0;
            }
            comp.bands_num = 2 * comp.decom_v + comp.decom_h + 1;
            if MAX_BANDS_PER_COMPONENT < comp.bands_num as usize || comp.bands_num < 1 {
                return crate::error::located(Error::BadParameter);
            }
            pi.bands_num_exists += comp.bands_num;
        }
        pi.bands_num_all = pi.components[0].bands_num * comp_with_decomp + sd;

        let bands_num_global = 2 * decom_v + decom_h + 1;
        for c in 0..comp_with_decomp as usize {
            let bands_num = pi.components[c].bands_num;
            let bands_to_ignore = bands_num_global - bands_num;
            let bands_at_the_end = 3 * pi.components[c].decom_v;
            let mut band_id = c as u32;
            for i in 0..bands_num {
                pi.components[c].bands[i as usize].band_id = band_id;
                let g = pi
                    .global_band_info
                    .get_mut(band_id as usize)
                    .ok_or_else(|| whereat::at!(Error::BadParameter))?;
                g.comp_id = c as u8;
                g.band_id = i as u8;
                band_id += comp_with_decomp;
                if bands_to_ignore > 0
                    && i == bands_num
                        .wrapping_sub(bands_at_the_end)
                        .wrapping_add(1)
                        .wrapping_sub(bands_to_ignore)
                {
                    band_id += comp_with_decomp * bands_to_ignore;
                }
            }
        }
        for c in comp_with_decomp as usize..comps_num as usize {
            if pi.components[c].bands_num != 1 {
                return crate::error::located(Error::BadParameter);
            }
            let band_id =
                comp_with_decomp * pi.components[0].bands_num + c as u32 - comp_with_decomp;
            pi.components[c].bands[0].band_id = band_id;
            let g = pi
                .global_band_info
                .get_mut(band_id as usize)
                .ok_or_else(|| whereat::at!(Error::BadParameter))?;
            g.comp_id = c as u8;
            g.band_id = 0;
        }

        for c in 0..comps_num as usize {
            let comp = &mut pi.components[c];
            let mut level = comp.bands_num as usize - 1;
            comp.bands[level].width = comp.width;
            comp.bands[level].height = comp.height;
            for _ in 0..comp.decom_v {
                if level < 3 {
                    return crate::error::located(Error::BadParameter);
                }
                let t = comp.bands[level];
                let width2 = t.width / 2;
                let width1 = t.width - width2;
                let height2 = t.height / 2;
                let height1 = t.height - height2;
                comp.bands[level].width = width2;
                comp.bands[level].height = height2;
                comp.bands[level - 1].width = width1;
                comp.bands[level - 1].height = height2;
                comp.bands[level - 2].width = width2;
                comp.bands[level - 2].height = height1;
                comp.bands[level - 3].width = width1;
                comp.bands[level - 3].height = height1;
                level -= 3;
            }
            for _ in comp.decom_v..comp.decom_h {
                if level < 1 {
                    return crate::error::located(Error::BadParameter);
                }
                let t = comp.bands[level];
                let width2 = t.width / 2;
                let width1 = t.width - width2;
                comp.bands[level].width = width2;
                comp.bands[level].height = t.height;
                comp.bands[level - 1].width = width1;
                comp.bands[level - 1].height = t.height;
                level -= 1;
            }
            for l in 0..comp.bands_num as usize {
                if comp.bands[l].width == 0 || comp.bands[l].height == 0 {
                    return crate::error::located(Error::BadParameter);
                }
            }
            let bands_2_lines = if comp.decom_v == 2 { 3 } else { 0 };
            for l in 0..comp.bands_num {
                comp.bands[l as usize].height_lines_num = if l < comp.bands_num - bands_2_lines {
                    1
                } else {
                    2
                };
            }
        }
        for c in comp_with_decomp as usize..comps_num as usize {
            let comp = &mut pi.components[c];
            if comp.sy < 1 {
                return crate::error::located(Error::BadParameter);
            }
            let v = ((1u32 << decom_v) >> (comp.sy - 1).min(31)).min(comp.height);
            for l in 0..comp.bands_num as usize {
                comp.bands[l].height_lines_num = v;
            }
        }

        pi.calc_packet_inclusion();
        pi.use_short_header = (pi.width * pi.comps_num) < 32752;
        pi.calc_precinct_dimension(for_encoder, precinct_width);
        Ok(pi)
    }

    /// `pi_update_proxy_mode()`.
    pub(crate) fn update_proxy_mode(&mut self, mode: ProxyMode) -> Result<()> {
        let ss = match mode {
            ProxyMode::Full => return Ok(()),
            ProxyMode::Half => {
                self.packets_num = if self.decom_v == 1 { 1 } else { 4 };
                1
            }
            ProxyMode::Quarter => {
                self.packets_num = 1;
                2
            }
        };
        if ss > self.decom_v || ss > self.decom_h {
            return crate::error::located(Error::BadParameter);
        }
        self.decom_v -= ss;
        self.decom_h -= ss;
        self.width = div_round_up(self.width, 1 << ss);
        self.height = div_round_up(self.height, 1 << ss);
        for c in 0..self.comps_num as usize {
            let comp = &mut self.components[c];
            if ss > comp.decom_v || ss > comp.decom_h {
                return crate::error::located(Error::BadParameter);
            }
            comp.width = div_round_up(comp.width, 1 << ss);
            comp.height = div_round_up(comp.height, 1 << ss);
            comp.precinct_height >>= ss;
            comp.decom_v -= ss;
            comp.decom_h -= ss;
            comp.bands_num = 2 * comp.decom_v + comp.decom_h + 1;
        }
        Ok(())
    }
}

/// `compute_truncation()`.
#[inline]
pub(crate) fn compute_truncation(gain: u8, priority: u8, quantization: u8, refinement: u8) -> u8 {
    let pump_up = u8::from(priority < refinement);
    if (quantization as u32) < gain as u32 + pump_up as u32 {
        return 0;
    }
    (quantization - gain - pump_up).min(TRUNCATION_MAX)
}
