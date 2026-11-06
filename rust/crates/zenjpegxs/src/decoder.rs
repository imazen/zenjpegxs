//! Decoder.c: two-phase slice unpacking and per-component reconstruction.
use crate::{
    error::{Error, Result},
    header::{self, HeaderConst, HeaderDynamic},
    idwt::{self, Bands},
    pi::*,
    reader::BitReader,
    types::*,
    unpack::{self, DecPrecinct, zeros},
};
use alloc::vec::Vec;

/// Decoder output and scheduling configuration.
#[derive(Clone, Copy, Debug, Default)]
pub struct DecoderConfig {
    /// Output resolution.
    pub proxy: ProxyMode,
    /// Maximum workers; zero chooses the available parallelism.
    pub threads: usize,
    /// Store high-bit-depth samples in the high bits of each u16.
    pub msb_aligned: bool,
}
/// Geometry and bytes consumed by a decoded frame.
#[derive(Clone, Copy, Debug)]
pub struct DecodedInfo {
    pub layout: ImageLayout,
    pub bytes_consumed: usize,
}
/// Decoder retaining the constant configuration across frames.
pub struct Decoder {
    config: DecoderConfig,
    header: HeaderConst,
    pi: Pi,
    layout: ImageLayout,
    rct_precinct: bool,
}

struct Coefficients {
    data: Vec<u16>,
    stride: usize,
    offsets: [[usize; 10]; 4],
}
impl Coefficients {
    fn new(pi: &Pi) -> Result<Self> {
        let mut stride = 0usize;
        let mut offsets = [[0; 10]; 4];
        for c in 0..pi.comps_num as usize {
            for b in 0..pi.components[c].bands_num as usize {
                offsets[c][b] = stride;
                stride += pi.components[c].bands[b].width as usize
                    * pi.components[c].bands[b].height_lines_num as usize;
            }
        }
        let len = stride
            .checked_mul(pi.precincts_line_num as usize)
            .ok_or(Error::InvalidBitstream)?;
        if len > u32::MAX as usize {
            return Err(Error::InvalidBitstream);
        }
        Ok(Self {
            data: zeros(len)?,
            stride,
            offsets,
        })
    }
    fn bands(&self, pi: &Pi, c: usize, idx: usize) -> Bands<'_> {
        core::array::from_fn(|b| {
            if b >= pi.components[c].bands_num as usize {
                return &[][..];
            }
            let at = idx * self.stride + self.offsets[c][b];
            let len = pi.components[c].bands[b].width as usize
                * pi.components[c].bands[b].height_lines_num as usize;
            &self.data[at..at + len]
        })
    }
}
struct TransformBuffers {
    ring: [Vec<i32>; 4],
    tmp: [Vec<i32>; 4],
}
impl TransformBuffers {
    fn new(pi: &Pi, shared: bool) -> Result<Self> {
        let mut s = Self {
            ring: Default::default(),
            tmp: Default::default(),
        };
        for c in 0..pi.comps_num as usize {
            let w = if shared {
                pi.width
            } else {
                pi.components[c].width
            } as usize;
            let v = if shared {
                pi.decom_v
            } else {
                pi.components[c].decom_v
            };
            s.ring[c] = zeros(w * (1 << (v + 1)).max(1) as usize)?;
            s.tmp[c] = zeros(match v {
                0 => w,
                1 => 3 * w,
                _ => 7 * w.div_ceil(2) + 4 * w,
            })?;
        }
        Ok(s)
    }
    fn offsets(comp: &Component, idx: usize) -> [usize; 8] {
        let w = comp.width as usize;
        match comp.decom_v {
            0 => [0; 8],
            1 => core::array::from_fn(|i| ((2 * idx + i) % 4) * w),
            _ => core::array::from_fn(|i| ((4 * idx + i) % 8) * w),
        }
    }
    fn initialize(
        &mut self,
        pi: &Pi,
        coeff: &Coefficients,
        c: usize,
        slot: usize,
        idx: usize,
        shift: u32,
    ) {
        if idx == 0 {
            return;
        }
        let prev1 = coeff.bands(pi, c, idx - 1);
        let prev2 = if idx > 1 {
            coeff.bands(pi, c, idx - 2)
        } else {
            [&[][..]; 10]
        };
        let offset = Self::offsets(&pi.components[c], idx)[0];
        idwt::initialize(
            &pi.components[c],
            &prev2,
            &prev1,
            &mut self.ring[slot],
            offset,
            idx,
            &mut self.tmp[slot],
            shift,
        );
    }
    fn transform(
        &mut self,
        pi: &Pi,
        coeff: &Coefficients,
        c: usize,
        slot: usize,
        idx: usize,
        shift: u32,
    ) -> idwt::Lines {
        let input = coeff.bands(pi, c, idx);
        let prev = if idx > 0 {
            coeff.bands(pi, c, idx - 1)
        } else {
            [&[][..]; 10]
        };
        let offsets = Self::offsets(&pi.components[c], idx);
        idwt::transform(
            &pi.components[c],
            &input,
            &prev,
            &mut self.ring[slot],
            offsets,
            idx,
            &mut self.tmp[slot],
            pi.precincts_line_num as usize,
            shift,
        )
    }
}

impl Decoder {
    /// Parse a frame header and prepare its output layout.
    pub fn new(bitstream: &[u8], config: DecoderConfig) -> Result<Self> {
        let mut h = HeaderConst::default();
        let mut d = HeaderDynamic::default();
        header::get_header(&mut BitReader::new(bitstream), &mut h, &mut d)?;
        let mut pi = Pi::compute(
            false,
            h.comps_num as u32,
            h.coeff_group_size as u32,
            h.significance_group_size as u32,
            h.width as u32,
            h.height as u32,
            h.decom_h as u32,
            h.decom_v as u32,
            h.sd as u32,
            &h.sx,
            &h.sy,
            h.precinct_width,
            h.hsl
                .checked_shl(h.decom_v as u32)
                .ok_or(Error::InvalidBitstream)?,
        )?;
        if pi.precincts_col_num >= 130 {
            return Err(Error::InvalidBitstream);
        }
        let mut old_band_idx = 0usize;
        for b in 0..pi.bands_num_all as usize {
            let g = pi.global_band_info[b];
            if g.band_id == BAND_NOT_EXIST {
                continue;
            }
            let band = &mut pi.components[g.comp_id as usize].bands[g.band_id as usize];
            band.gain = h.gain[old_band_idx];
            band.priority = h.priority[old_band_idx];
            old_band_idx += 1;
        }
        pi.update_proxy_mode(config.proxy)?;
        let format = header::rgb_format(
            header::format_from_params(pi.comps_num, &h.sx, &h.sy),
            h.cpih,
        )
        .ok_or(Error::InvalidBitstream)?;
        let layout = ImageLayout {
            width: pi.width,
            height: pi.height,
            bit_depth: h.bit_depth[0],
            format,
            plane_count: pi.comps_num as u8,
            planes: core::array::from_fn(|c| PlaneLayout {
                width: pi.components[c].width,
                height: pi.components[c].height,
            }),
        };
        let rct_precinct = h.cpih == 1
            && pi.comps_num >= 3
            && pi.comps_num - pi.sd >= 3
            && (0..3).all(|c| {
                let comp = pi.components[c];
                let first = pi.components[0];
                comp.width == pi.width
                    && comp.height == pi.height
                    && comp.decom_h == first.decom_h
                    && comp.decom_v == first.decom_v
                    && comp.precinct_height == first.precinct_height
            });
        Ok(Self {
            config,
            header: h,
            pi,
            layout,
            rct_precinct,
        })
    }
    /// Output buffer dimensions.
    pub fn layout(&self) -> ImageLayout {
        self.layout
    }
    /// Decode one frame into caller-owned strided planes.
    pub fn decode(&mut self, bitstream: &[u8], mut output: PlanesMut<'_>) -> Result<DecodedInfo> {
        let pi = &self.pi;
        for c in 0..pi.comps_num as usize {
            output.check(c, pi.components[c].width, pi.components[c].height)?;
        }
        if matches!(&output, PlanesMut::U8(_)) != (self.layout.bit_depth <= 8) {
            return Err(Error::BadParameter);
        }
        let mut r = BitReader::new(bitstream);
        let mut h = HeaderConst::default();
        let mut d = HeaderDynamic::default();
        header::get_header(&mut r, &mut h, &mut d)?;
        if h != self.header {
            return Err(Error::ConfigChange);
        }
        let mut coeff = Coefficients::new(pi)?;
        let cols = pi.precincts_col_num as usize;
        let mut precincts = Vec::new();
        for _ in 0..=cols {
            precincts.push(DecPrecinct::new(pi)?);
        }
        for slice in 0..pi.slice_num {
            if header::get_slice_header(&mut r)? as u32 != slice {
                return Err(Error::InvalidBitstream);
            }
            let lines = (pi.precincts_line_num - slice * pi.precincts_per_slice)
                .min(pi.precincts_per_slice);
            for line in 0..lines {
                for column in 0..cols {
                    let idx = slice * pi.precincts_per_slice + line;
                    let info_idx = usize::from(idx == pi.precincts_line_num - 1) * 2
                        + usize::from(column == cols - 1);
                    let info = &pi.p_info[info_idx];
                    let (top, current) = precincts.split_at_mut(cols);
                    unpack::unpack_precinct(
                        &mut r,
                        &mut current[0],
                        if line == 0 { None } else { Some(&top[column]) },
                        pi,
                        info,
                        &d,
                    )?;
                    unpack::reconstruct_coefficients(&mut current[0], pi, info, d.qpih != 0)?;
                    for c in 0..pi.comps_num as usize {
                        for b in 0..pi.components[c].bands_num as usize {
                            let bi = info.b_info[c][b];
                            let w = pi.components[c].bands[b].width as usize;
                            let x = column * pi.p_info[PRECINCT_NORMAL].b_info[c][b].width as usize;
                            for y in 0..bi.height as usize {
                                let at =
                                    idx as usize * coeff.stride + coeff.offsets[c][b] + y * w + x;
                                let dst = coeff
                                    .data
                                    .get_mut(at..at + bi.width as usize)
                                    .ok_or(Error::InvalidBitstream)?;
                                dst.copy_from_slice(
                                    &current[0].bands[c][b].coeff[y * w..y * w + bi.width as usize],
                                );
                            }
                        }
                    }
                    precincts.swap(column, cols);
                }
            }
        }
        if !r.enough_bytes(2) {
            return Err(Error::BitstreamTooShort);
        }
        if r.u16() != header::EOC {
            return Err(Error::InvalidBitstream);
        }
        if h.cpih != 0 && !self.rct_precinct {
            self.whole_frame(&coeff, &d, &mut output)?;
        } else {
            self.slices(&coeff, &d, &mut output)?;
        }
        Ok(DecodedInfo {
            layout: self.layout,
            bytes_consumed: r.offset as usize,
        })
    }
    fn write_line(
        &self,
        c: usize,
        y: usize,
        input: &[i32],
        d: &HeaderDynamic,
        output: &mut PlanesMut<'_>,
    ) -> Result<()> {
        let w = self.pi.components[c].width as usize;
        if y >= self.pi.components[c].height as usize {
            return Err(Error::InvalidBitstream);
        }
        match output {
            PlanesMut::U8(p) => {
                let (data, stride) = &mut p[c];
                for x in 0..w {
                    data[y * *stride + x] =
                        crate::nlt::sample(input[x], self.layout.bit_depth, d)? as u8;
                }
            }
            PlanesMut::U16(p) => {
                let (data, stride) = &mut p[c];
                for x in 0..w {
                    let v = crate::nlt::sample(input[x], self.layout.bit_depth, d)?;
                    data[y * *stride + x] = v
                        << if self.config.msb_aligned {
                            16 - self.layout.bit_depth
                        } else {
                            0
                        };
                }
            }
        }
        Ok(())
    }
    fn transform_all(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        buffers: &mut TransformBuffers,
        idx: usize,
        output: &mut PlanesMut<'_>,
    ) -> Result<()> {
        let pi = &self.pi;
        let mut c = 0;
        if self.rct_precinct {
            let lines: [idwt::Lines; 3] =
                core::array::from_fn(|c| buffers.transform(pi, coeff, c, c, idx, d.fq as u32));
            let w = pi.width as usize;
            let mut rows = [zeros(w)?, zeros(w)?, zeros(w)?];
            let mut y = (idx * pi.components[0].precinct_height as usize) as i32 + lines[0].delta;
            for line in lines[0].start..=lines[0].stop {
                for c in 0..3 {
                    let at = lines[c].offsets[line];
                    rows[c].copy_from_slice(&buffers.ring[c][at..at + w]);
                }
                let [r, g, b] = &mut rows;
                crate::kernels::inverse_rct(r, g, b);
                for c in 0..3 {
                    self.write_line(c, y as usize, &rows[c], d, output)?;
                }
                y += 1;
            }
            c = 3;
        }
        for c in c..pi.comps_num as usize {
            let lines = buffers.transform(pi, coeff, c, c, idx, d.fq as u32);
            let mut y = (idx * pi.components[c].precinct_height as usize) as i32 + lines.delta;
            let w = pi.components[c].width as usize;
            for line in lines.start..=lines.stop {
                let at = lines.offsets[line];
                self.write_line(c, y as usize, &buffers.ring[c][at..at + w], d, output)?;
                y += 1;
            }
        }
        Ok(())
    }
    fn slices(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        output: &mut PlanesMut<'_>,
    ) -> Result<()> {
        let pi = &self.pi;
        // C worker context and final overlap context have distinct, persistent buffers.
        let mut inside = TransformBuffers::new(pi, false)?;
        let mut overlap = TransformBuffers::new(pi, true)?;
        for slice in 0..pi.slice_num as usize {
            let first = slice * pi.precincts_per_slice as usize;
            let count =
                (pi.precincts_line_num as usize - first).min(pi.precincts_per_slice as usize);
            for line in 0..count {
                let idx = first + line;
                if pi.decom_v == 0 {
                    self.transform_all(coeff, d, &mut inside, idx, output)?;
                } else if count > 2 {
                    if line == 0 && slice != 0 {
                        continue;
                    }
                    if line == 1 && slice != 0 {
                        for c in 0..pi.comps_num as usize {
                            inside.initialize(pi, coeff, c, c, idx + 1, d.fq as u32);
                        }
                    } else {
                        self.transform_all(coeff, d, &mut inside, idx, output)?;
                    }
                }
            }
            if (slice == 0 && pi.precincts_per_slice > 2) || pi.decom_v == 0 {
                continue;
            }
            if self.rct_precinct {
                for c in 0..pi.comps_num as usize {
                    overlap.initialize(pi, coeff, c, c, first, d.fq as u32);
                }
                for line in 0..count.min(2) {
                    self.transform_all(coeff, d, &mut overlap, first + line, output)?;
                }
            } else {
                // In the oracle all components reuse slot zero on the final path.
                for c in 0..pi.comps_num as usize {
                    overlap.initialize(pi, coeff, c, 0, first, d.fq as u32);
                    for line in 0..count.min(2) {
                        let idx = first + line;
                        let lines = overlap.transform(pi, coeff, c, 0, idx, d.fq as u32);
                        let mut y =
                            (idx * pi.components[c].precinct_height as usize) as i32 + lines.delta;
                        let w = pi.components[c].width as usize;
                        for line in lines.start..=lines.stop {
                            let at = lines.offsets[line];
                            self.write_line(
                                c,
                                y as usize,
                                &overlap.ring[0][at..at + w],
                                d,
                                output,
                            )?;
                            y += 1;
                        }
                    }
                }
            }
        }
        Ok(())
    }
    fn whole_frame(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        output: &mut PlanesMut<'_>,
    ) -> Result<()> {
        let pi = &self.pi;
        let mut planes: [Vec<i32>; 4] = Default::default();
        let mut buffers = TransformBuffers::new(pi, true)?;
        for c in 0..pi.comps_num as usize {
            planes[c] = zeros(pi.width as usize * pi.height as usize)?;
        }
        for c in 0..(pi.comps_num - pi.sd) as usize {
            let comp = &pi.components[c];
            let w = comp.width as usize;
            for idx in 0..pi.precincts_line_num as usize {
                let input = coeff.bands(pi, c, idx);
                let prev = if idx > 0 {
                    coeff.bands(pi, c, idx - 1)
                } else {
                    [&[][..]; 10]
                };
                let at = idx * comp.precinct_height as usize * w;
                let offsets = match comp.decom_v {
                    0 => [at; 8],
                    1 => core::array::from_fn(|i| at.wrapping_add(i * w).wrapping_sub(2 * w)),
                    _ => core::array::from_fn(|i| at.wrapping_add(i * w).wrapping_sub(4 * w)),
                };
                idwt::transform(
                    comp,
                    &input,
                    &prev,
                    &mut planes[c],
                    offsets,
                    idx,
                    &mut buffers.tmp[0],
                    pi.precincts_line_num as usize,
                    d.fq as u32,
                );
            }
        }
        for c in (pi.comps_num - pi.sd) as usize..pi.comps_num as usize {
            let comp = &pi.components[c];
            let w = comp.width as usize;
            for idx in 0..pi.precincts_line_num as usize {
                let input = coeff.bands(pi, c, idx);
                let rows = if pi.decom_v != 0 && idx == pi.precincts_line_num as usize - 1 {
                    comp.height % comp.precinct_height
                } else {
                    comp.precinct_height
                } as usize;
                let at = idx * comp.precinct_height as usize * w;
                for i in 0..rows * w {
                    planes[c][at + i] = (input[0][i] as i16 as i32).wrapping_shl(d.fq as u32);
                }
            }
        }
        match self.header.cpih {
            1 => {
                let [r, g, b, _] = &mut planes;
                crate::kernels::inverse_rct(r, g, b);
            }
            3 => crate::mct::inverse_star(&mut planes, pi.width as usize, pi.height as usize, d)?,
            _ => return Err(Error::InvalidBitstream),
        }
        for c in 0..pi.comps_num as usize {
            let comp = &pi.components[c];
            let w = comp.width as usize;
            for y in 0..comp.height as usize {
                self.write_line(c, y, &planes[c][y * w..(y + 1) * w], d, output)?;
            }
        }
        Ok(())
    }
}
