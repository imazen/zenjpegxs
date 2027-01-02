//! Decoder.c: two-phase slice unpacking and independent row reconstruction.
use crate::{
    aligned::Aligned,
    error::{Error, Result},
    header::{self, HeaderConst, HeaderDynamic},
    idwt::{self, Bands},
    pi::*,
    reader::BitReader,
    types::*,
    unpack::{self, DecPrecinct},
};
use alloc::vec::Vec;
use whereat::ResultAtExt as _;

#[path = "decoder/framer.rs"]
mod framer;
pub use framer::{PacketFramer, PacketKind};
#[path = "decoder/packet.rs"]
mod packet;
pub use packet::PacketDecoder;

#[cfg(not(zenjpegxs_internal_tests))]
#[path = "decoder/planar.rs"]
mod planar;

#[cfg(test)]
#[path = "decoder/reuse_tests.rs"]
mod reuse_tests;

#[cfg(test)]
#[path = "decoder/stream_tests.rs"]
mod stream_tests;

#[cfg(zenjpegxs_internal_tests)]
#[path = "decoder/test_access.rs"]
pub(crate) mod test_access;

/// Decoder output arrangement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecoderOutputFormat {
    /// Planar output in the stream's native component format.
    #[default]
    Planar,
    /// One packed V210 plane for suitable 10-bit 4:2:2 streams.
    PackedV210,
}

/// Decoder output and scheduling configuration.
#[derive(Clone, Copy, Debug, Default)]
pub struct DecoderConfig {
    /// Packed output arrangement. Planar is the default.
    pub output_format: DecoderOutputFormat,
    /// Output resolution.
    pub proxy: ProxyMode,
    /// Maximum workers; zero chooses the available parallelism at construction.
    /// no_std and wasm builds use a single worker.
    pub threads: usize,
    /// Store high-bit-depth samples in the high bits of each u16 on line-based paths.
    /// Whole-frame colour transforms retain the reference decoder's LSB alignment.
    pub msb_aligned: bool,
}

impl DecoderConfig {
    /// Default decoder configuration (planar output, full resolution, automatic threads, LSB alignment).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the packed or planar output arrangement.
    #[must_use]
    pub fn with_output_format(mut self, output_format: DecoderOutputFormat) -> Self {
        self.output_format = output_format;
        self
    }

    /// Set the decoded output resolution proxy mode.
    #[must_use]
    pub fn with_proxy(mut self, proxy: ProxyMode) -> Self {
        self.proxy = proxy;
        self
    }

    /// Set the maximum number of worker threads (`0` selects available parallelism).
    #[must_use]
    pub fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads;
        self
    }

    /// Align high-bit-depth output samples to the most significant bits on line-based paths.
    #[must_use]
    pub fn with_msb_aligned(mut self, msb_aligned: bool) -> Self {
        self.msb_aligned = msb_aligned;
        self
    }
}
/// Geometry and bytes consumed by a decoded frame.
#[derive(Clone, Copy, Debug)]
pub struct DecodedInfo {
    /// Geometry and sample arrangement written to the output planes.
    pub layout: ImageLayout,
    /// Number of compressed input bytes consumed by this frame.
    pub bytes_consumed: usize,
}
/// Decoder retaining the constant configuration across frames.
pub struct Decoder {
    config: DecoderConfig,
    header: HeaderConst,
    pi: Pi,
    layout: ImageLayout,
    rct_precinct: bool,
    scratch: Option<DecodeScratch>,
}

// Each reconstruction job owns complete, disjoint rows. Origins keep IDWT's
// global row indices intact, including the delayed rows at slice boundaries.
struct Output<'a> {
    planes: PlanesMut<'a>,
    first_y: [usize; 4],
}
impl<'a> Output<'a> {
    fn new(planes: PlanesMut<'a>) -> Self {
        Self {
            planes,
            first_y: [0; 4],
        }
    }
}

struct Coefficients {
    first_precinct: usize,
    data: Aligned<u16>,
    nz: Vec<u64>,
    stride: usize,
    offsets: [[usize; 10]; 4],
}
impl Coefficients {
    fn new(pi: &Pi) -> Result<Self> {
        let mut coefficients = Self::metadata(pi)?;
        coefficients.data = Aligned::zeroed(coefficients.stride * pi.precincts_line_num as usize)?;
        coefficients.nz = unpack::zeros(pi.precincts_line_num as usize * 4)?;
        coefficients.nz.fill(!0);
        Ok(coefficients)
    }
    fn metadata(pi: &Pi) -> Result<Self> {
        let mut stride = 0usize;
        let mut offsets = [[0; 10]; 4];
        for c in 0..pi.comps_num as usize {
            for b in 0..pi.components[c].bands_num as usize {
                offsets[c][b] = stride;
                let len = pi.components[c].bands[b].width as usize
                    * pi.components[c].bands[b].height_lines_num as usize;
                stride += len.div_ceil(32) * 32;
            }
        }
        let len = stride
            .checked_mul(pi.precincts_line_num as usize)
            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
        if len > u32::MAX as usize {
            return crate::error::located(Error::InvalidBitstream);
        }
        Ok(Self {
            first_precinct: 0,
            data: Aligned::default(),
            nz: Vec::new(),
            stride,
            offsets,
        })
    }
    fn bands(&self, pi: &Pi, c: usize, idx: usize) -> Bands<'_> {
        core::array::from_fn(|b| {
            if b >= pi.components[c].bands_num as usize {
                return &[][..];
            }
            let at = (idx - self.first_precinct) * self.stride + self.offsets[c][b];
            let len = pi.components[c].bands[b].width as usize
                * pi.components[c].bands[b].height_lines_num as usize;
            &self.data[at..at + len]
        })
    }

    fn nz(&self, c: usize, idx: usize) -> u64 {
        if idx < self.first_precinct {
            return !0;
        }
        self.nz
            .get((idx - self.first_precinct) * 4 + c)
            .copied()
            .unwrap_or(!0)
    }
}
struct TransformBuffers {
    rct_rows: [Aligned<i32>; 3],
    v210_rows: [Aligned<u16>; 3],
    ring: [Aligned<i32>; 4],
    tmp: [Aligned<i32>; 4],
}
impl TransformBuffers {
    fn new(pi: &Pi, shared: bool, rct: bool, v210: bool) -> Result<Self> {
        let mut s = Self {
            v210_rows: if v210 {
                let w = pi.width as usize;
                [
                    Aligned::zeroed(w)?,
                    Aligned::zeroed(w / 2)?,
                    Aligned::zeroed(w / 2)?,
                ]
            } else {
                Default::default()
            },
            rct_rows: if rct {
                let w = pi.width as usize;
                [
                    Aligned::zeroed(w)?,
                    Aligned::zeroed(w)?,
                    Aligned::zeroed(w)?,
                ]
            } else {
                Default::default()
            },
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
            s.ring[c] = Aligned::zeroed(w * (1 << (v + 1)).max(1) as usize)?;
            s.tmp[c] = Aligned::zeroed(match v {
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
            if idx > 1 { coeff.nz(c, idx - 2) } else { !0 },
            coeff.nz(c, idx - 1),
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
            coeff.nz(c, idx),
            if idx > 0 { coeff.nz(c, idx - 1) } else { !0 },
        )
    }
}

// Frame arenas are retained even after a malformed frame. Borrowed jobs are
// described by disjoint slices, so no lifetime-bearing job vectors are needed.
struct DecodeScratch {
    workers: crate::execution::Workers,
    coeff: Coefficients,
    ranges: Vec<(core::ops::Range<usize>, usize)>,
    unpack: Vec<Vec<DecPrecinct>>,
    transforms: Vec<Reconstruction>,
    whole: [Vec<i32>; 4],
}
impl DecodeScratch {
    fn new(pi: &Pi) -> Result<Self> {
        let mut ranges = Vec::new();
        ranges
            .try_reserve_exact(pi.slice_num as usize)
            .map_err(|_| whereat::at!(Error::OutOfMemory))?;
        Ok(Self {
            workers: Default::default(),
            coeff: Coefficients::new(pi)?,
            ranges,
            unpack: Vec::new(),
            transforms: Vec::new(),
            whole: Default::default(),
        })
    }
}
struct Reconstruction {
    inside: TransformBuffers,
    overlap: TransformBuffers,
}
impl Reconstruction {
    fn new(pi: &Pi, rct: bool, v210: bool) -> Result<Self> {
        Ok(Self {
            inside: TransformBuffers::new(pi, false, rct, v210)?,
            overlap: TransformBuffers::new(pi, true, rct, v210)?,
        })
    }
    fn reset(&mut self) {
        // Preserve the previous fresh-context semantics, including after errors.
        // RCT rows are fully overwritten before use and need no clearing.
        for buffers in [&mut self.inside, &mut self.overlap] {
            for data in buffers.ring.iter_mut().chain(buffers.tmp.iter_mut()) {
                data.fill(0);
            }
        }
    }
}

impl Decoder {
    /// Parse a frame header and prepare its output layout.
    pub fn new(bitstream: &[u8], mut config: DecoderConfig) -> Result<Self> {
        #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
        if config.threads == 0 {
            config.threads = std::thread::available_parallelism().map_or(1, usize::from);
        }
        #[cfg(any(not(feature = "std"), target_arch = "wasm32"))]
        {
            config.threads = 1;
        }
        let mut h = HeaderConst::default();
        let mut d = HeaderDynamic::default();
        header::get_header(&mut BitReader::new(bitstream), &mut h, &mut d).at()?;
        Self::from_header(h, config).at()
    }

    fn from_header(h: HeaderConst, config: DecoderConfig) -> Result<Self> {
        // The public C frame scan rejects a frame with no decomposed component.
        if h.sd >= h.comps_num as i32 {
            return crate::error::located(Error::InvalidBitstream);
        }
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
                .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?,
        )?;
        if pi.precincts_col_num >= 130 {
            return crate::error::located(Error::InvalidBitstream);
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
        // Match C's construction-time bounds before any frame-sized storage
        // is allocated. Reuse the actual coefficient layout calculation.
        Coefficients::metadata(&pi)?;
        let pixel_size = if h.bit_depth[0] <= 8 { 1u64 } else { 2 };
        for component in &pi.components[..pi.comps_num as usize] {
            let bytes = u64::from(component.width) * u64::from(component.height) * pixel_size;
            if bytes > u64::from(u32::MAX) {
                return crate::error::located(Error::InvalidBitstream);
            }
        }
        let format = header::rgb_format(
            header::format_from_params(pi.comps_num, &h.sx, &h.sy),
            h.cpih,
        )
        .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
        let output_v210 = config.output_format == DecoderOutputFormat::PackedV210;
        if output_v210 {
            let mut ok = format == ColourFormat::Yuv422
                && pi.comps_num == 3
                && pi.sd == 0
                && h.cpih == 0
                && !config.msb_aligned
                && pi.components[0].width.is_multiple_of(2);
            for c in 0..3 {
                let comp = pi.components[c];
                ok &= h.bit_depth[c] == 10
                    && comp.height == pi.components[0].height
                    && comp.decom_v == pi.components[0].decom_v
                    && comp.precinct_height == pi.components[0].precinct_height
                    && comp.width
                        == if c == 0 {
                            pi.components[0].width
                        } else {
                            pi.components[0].width / 2
                        };
            }
            if !ok {
                return crate::error::located(Error::BadParameter);
            }
        }
        let mut layout = ImageLayout {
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
        if output_v210 {
            layout.format = ColourFormat::PackedV210;
            layout.plane_count = 1;
            layout.planes[1..].fill(PlaneLayout::default());
        }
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
            scratch: None,
        })
    }
    /// Output buffer dimensions.
    pub fn layout(&self) -> ImageLayout {
        self.layout
    }

    /// Decode to V210 using a decoder configured for packed V210 output.
    pub fn decode_v210(
        &mut self,
        bitstream: &[u8],
        bytes: &mut [u8],
        stride: usize,
    ) -> Result<DecodedInfo> {
        self.decode_raw(bitstream, PlanesMut::V210((bytes, stride)))
    }

    /// Decode using the reference output-scaling contract. Mixed declared
    /// component depths are scaled to the first component's depth.
    /// Use the typed decode entry points for precise component formats.
    pub fn decode_raw(&mut self, bitstream: &[u8], output: PlanesMut<'_>) -> Result<DecodedInfo> {
        let pi = &self.pi;
        let output_v210 = self.output_v210();
        if output_v210 {
            output.check_v210(pi.width, pi.height)?;
        } else {
            for c in 0..pi.comps_num as usize {
                output.check(c, pi.components[c].width, pi.components[c].height)?;
            }
        }
        let storage_ok = if output_v210 {
            matches!(&output, PlanesMut::V210(_))
        } else {
            matches!(&output, PlanesMut::U8(_)) == (self.layout.bit_depth <= 8)
                && !matches!(&output, PlanesMut::V210(_))
        };
        if !storage_ok {
            return crate::error::located(Error::BadParameter);
        }
        let mut r = BitReader::new(bitstream);
        let mut h = HeaderConst::default();
        let mut d = HeaderDynamic::default();
        header::get_header(&mut r, &mut h, &mut d)?;
        if h != self.header {
            return crate::error::located(Error::ConfigChange);
        }
        let mut scratch = match self.scratch.take() {
            Some(scratch) => scratch,
            None => DecodeScratch::new(pi)?,
        };
        let mut output = Output::new(output);
        let result = self
            .decode_frame(bitstream, &mut r, &d, &mut output, &mut scratch)
            .at();
        self.scratch = Some(scratch);
        result
    }
    fn decode_frame(
        &self,
        bitstream: &[u8],
        r: &mut BitReader<'_>,
        d: &HeaderDynamic,
        output: &mut Output<'_>,
        scratch: &mut DecodeScratch,
    ) -> Result<DecodedInfo> {
        let pi = &self.pi;
        let DecodeScratch {
            workers: executor,
            coeff,
            ranges,
            unpack,
            transforms,
            whole,
        } = scratch;
        coeff.data.fill(0);
        coeff.nz.fill(!0);
        ranges.clear();
        for slice in 0..pi.slice_num as usize {
            let start = r.offset as usize;
            if header::get_slice_header(r)? as usize != slice {
                return crate::error::located(Error::InvalidBitstream);
            }
            let count = (pi.precincts_line_num as usize - slice * pi.precincts_per_slice as usize)
                .min(pi.precincts_per_slice as usize);
            let header_bytes = 5 + (pi.bands_num_exists * 2).div_ceil(8);
            for _ in 0..count * pi.precincts_col_num as usize {
                if !r.enough_bytes(header_bytes) {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                let len = r.u24();
                if len > header::PRECINCT_MAX_BYTES {
                    return crate::error::located(Error::InvalidBitstream);
                }
                r.add_padding(header_bytes - 3);
                if !r.enough_bytes(len) {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                r.add_padding(len);
            }
            ranges.push((start..r.offset as usize, count));
        }
        if !r.enough_bytes(2) {
            return crate::error::located(Error::BitstreamTooShort);
        }
        if r.u16() != header::EOC {
            return crate::error::located(Error::InvalidBitstream);
        }
        let limit = self.workers();
        let workers = limit.min(pi.slice_num as usize);
        let component_workers = if self.header.cpih == 0 && !self.output_v210() {
            limit.min(pi.comps_num as usize)
        } else {
            1
        };
        // Use one pool size across unpacking and reconstruction. Tiny frames
        // may have fewer slices than independent components.
        let pool_threads = workers.max(component_workers);
        while unpack.len() < workers {
            let mut precincts = Vec::new();
            precincts
                .try_reserve_exact(pi.precincts_col_num as usize + 1)
                .map_err(|_| whereat::at!(Error::OutOfMemory))?;
            for _ in 0..=pi.precincts_col_num {
                precincts.push(DecPrecinct::new(pi)?);
            }
            unpack
                .try_reserve(1)
                .map_err(|_| whereat::at!(Error::OutOfMemory))?;
            unpack.push(precincts);
        }
        executor.run(pool_threads, Error::InvalidBitstream, || {
            unpack_jobs(
                pi,
                d,
                bitstream,
                0,
                ranges,
                &mut coeff.data,
                &mut coeff.nz,
                coeff.stride,
                &coeff.offsets,
                &mut unpack[..workers],
            )
        })?;
        let parallel_slices = (self.rct_precinct || self.output_v210()) && workers > 1;
        let contexts = if parallel_slices {
            workers
        } else if component_workers > 1 {
            pi.comps_num as usize
        } else {
            1
        };
        while transforms.len() < contexts {
            transforms
                .try_reserve(1)
                .map_err(|_| whereat::at!(Error::OutOfMemory))?;
            transforms.push(Reconstruction::new(
                pi,
                self.rct_precinct,
                self.output_v210(),
            )?);
        }
        for state in &mut transforms[..contexts] {
            state.reset();
        }
        if self.header.cpih != 0 && !self.rct_precinct {
            self.whole_frame(coeff, d, output, &mut transforms[0].overlap, whole)?;
        } else {
            self.slices(
                coeff,
                d,
                output,
                &mut transforms[..contexts],
                executor,
                pool_threads,
                parallel_slices,
            )?;
        }
        Ok(DecodedInfo {
            layout: self.layout,
            bytes_consumed: r.offset as usize,
        })
    }
    fn workers(&self) -> usize {
        self.config.threads.max(1)
    }
    pub(crate) fn output_v210(&self) -> bool {
        self.config.output_format == DecoderOutputFormat::PackedV210
    }
    fn write_v210_line(
        &self,
        y: usize,
        y_row: &[i32],
        cb_row: &[i32],
        cr_row: &[i32],
        scratch: &mut [Aligned<u16>; 3],
        d: &HeaderDynamic,
        output: &mut Output<'_>,
    ) -> Result<()> {
        let width = self.pi.width as usize;
        if y >= self.pi.height as usize {
            return crate::error::located(Error::InvalidBitstream);
        }
        let y = y
            .checked_sub(output.first_y[0])
            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
        let depth = self.layout.bit_depth;
        let row_bytes = crate::v210::line_bytes(self.pi.width);
        let PlanesMut::V210((data, stride)) = &mut output.planes else {
            return crate::error::located(Error::BadParameter);
        };
        let at = y
            .checked_mul(*stride)
            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
        let row = data
            .get_mut(at..at + row_bytes)
            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
        if d.tnlt == 0 {
            if depth == 0 || depth > 16 || d.bw >= 31 || d.bw < depth {
                return crate::error::located(Error::InvalidBitstream);
            }
            let shift = (d.bw - depth) as u32;
            let offset = 1i32 << (d.bw - 1);
            let round = (1i64 << shift) >> 1;
            let max = (1i64 << depth) - 1;
            let chroma_width = width / 2;
            crate::kernels::scale_out_16(
                y_row,
                &mut scratch[0][..width],
                offset,
                round as i32,
                shift,
                max as i32,
                0,
            );
            crate::kernels::scale_out_16(
                cb_row,
                &mut scratch[1][..chroma_width],
                offset,
                round as i32,
                shift,
                max as i32,
                0,
            );
            crate::kernels::scale_out_16(
                cr_row,
                &mut scratch[2][..chroma_width],
                offset,
                round as i32,
                shift,
                max as i32,
                0,
            );
            for group in 0..width.div_ceil(crate::v210::PIXELS_PER_GROUP) {
                let first = group * crate::v210::PIXELS_PER_GROUP;
                let pixels = (width - first).min(crate::v210::PIXELS_PER_GROUP);
                let mut gy = [0u16; crate::v210::PIXELS_PER_GROUP];
                let mut gcb = [0u16; 3];
                let mut gcr = [0u16; 3];
                gy[..pixels].copy_from_slice(&scratch[0][first..first + pixels]);
                let chroma = pixels / 2;
                let cfirst = group * 3;
                gcb[..chroma].copy_from_slice(&scratch[1][cfirst..cfirst + chroma]);
                gcr[..chroma].copy_from_slice(&scratch[2][cfirst..cfirst + chroma]);
                crate::v210::pack_group(&gy, &gcb, &gcr, group, row);
            }
            return Ok(());
        }
        for group in 0..width.div_ceil(crate::v210::PIXELS_PER_GROUP) {
            let first = group * crate::v210::PIXELS_PER_GROUP;
            let pixels = (width - first).min(crate::v210::PIXELS_PER_GROUP);
            let mut gy = [0u16; crate::v210::PIXELS_PER_GROUP];
            let mut gcb = [0u16; 3];
            let mut gcr = [0u16; 3];
            for i in 0..pixels {
                gy[i] = crate::nlt::sample(y_row[first + i], depth, d)?;
            }
            for i in 0..pixels / 2 {
                let at = group * 3 + i;
                gcb[i] = crate::nlt::sample(cb_row[at], depth, d)?;
                gcr[i] = crate::nlt::sample(cr_row[at], depth, d)?;
            }
            crate::v210::pack_group(&gy, &gcb, &gcr, group, row);
        }
        Ok(())
    }

    fn write_line(
        &self,
        c: usize,
        y: usize,
        input: &[i32],
        d: &HeaderDynamic,
        output: &mut Output<'_>,
    ) -> Result<()> {
        let w = self.pi.components[c].width as usize;
        if y >= self.pi.components[c].height as usize {
            return crate::error::located(Error::InvalidBitstream);
        }
        let y = y
            .checked_sub(output.first_y[c])
            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
        let depth = self.layout.bit_depth;
        let msb = self.config.msb_aligned && (self.header.cpih == 0 || self.rct_precinct);
        if d.tnlt == 0 {
            if depth == 0 || depth > 16 || d.bw >= 31 || d.bw < depth {
                return crate::error::located(Error::InvalidBitstream);
            }
            let shift = (d.bw - depth) as u32;
            let offset = 1 << (d.bw - 1);
            let round = (1 << shift) >> 1;
            let max = (1 << depth) - 1;
            match &mut output.planes {
                PlanesMut::U8(p) => {
                    let (data, stride) = &mut p[c];
                    crate::kernels::scale_out_8(
                        input,
                        data.get_mut(y * *stride..y * *stride + w)
                            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?,
                        offset,
                        round,
                        shift,
                        max,
                    );
                }
                PlanesMut::U16(p) => {
                    let (data, stride) = &mut p[c];
                    crate::kernels::scale_out_16(
                        input,
                        data.get_mut(y * *stride..y * *stride + w)
                            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?,
                        offset,
                        round,
                        shift,
                        max,
                        if msb { 16 - depth as u32 } else { 0 },
                    );
                }
                PlanesMut::V210(_) => return crate::error::located(Error::BadParameter),
            }
            return Ok(());
        }
        match &mut output.planes {
            PlanesMut::U8(p) => {
                let (data, stride) = &mut p[c];
                let row = data
                    .get_mut(y * *stride..y * *stride + w)
                    .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                for x in 0..w {
                    row[x] = crate::nlt::sample(input[x], self.layout.bit_depth, d)? as u8;
                }
            }
            PlanesMut::U16(p) => {
                let (data, stride) = &mut p[c];
                let row = data
                    .get_mut(y * *stride..y * *stride + w)
                    .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                for x in 0..w {
                    let v = crate::nlt::sample(input[x], self.layout.bit_depth, d)?;
                    row[x] = v
                        << if self.config.msb_aligned
                            && (self.header.cpih == 0 || self.rct_precinct)
                        {
                            16 - self.layout.bit_depth
                        } else {
                            0
                        };
                }
            }
            PlanesMut::V210(_) => return crate::error::located(Error::BadParameter),
        }
        Ok(())
    }
    fn write_inverse_rct_line(
        &self,
        y: usize,
        inputs: [&[i32]; 3],
        d: &HeaderDynamic,
        output: &mut Output<'_>,
    ) -> Result<()> {
        let width = self.pi.width as usize;
        if y >= self.pi.height as usize || d.tnlt != 0 {
            return crate::error::located(Error::InvalidBitstream);
        }
        let depth = self.layout.bit_depth;
        if depth == 0 || depth > 16 || d.bw >= 31 || d.bw < depth {
            return crate::error::located(Error::InvalidBitstream);
        }
        let shift = (d.bw - depth) as u32;
        let offset = 1 << (d.bw - 1);
        let round = (1 << shift) >> 1;
        let max = (1 << depth) - 1;
        let msb = self.config.msb_aligned && (self.header.cpih == 0 || self.rct_precinct);
        match &mut output.planes {
            PlanesMut::U8(planes) => {
                let local_y = y
                    .checked_sub(output.first_y[0])
                    .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                let [p0, p1, p2, _] = planes.each_mut();
                let out0 =
                    p0.0.get_mut(local_y * p0.1..local_y * p0.1 + width)
                        .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                let out1 =
                    p1.0.get_mut(local_y * p1.1..local_y * p1.1 + width)
                        .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                let out2 =
                    p2.0.get_mut(local_y * p2.1..local_y * p2.1 + width)
                        .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                crate::kernels::inverse_rct_scale_out_8(
                    inputs[0], inputs[1], inputs[2], out0, out1, out2, offset, round, shift, max,
                );
            }
            PlanesMut::U16(planes) => {
                let local_y = y
                    .checked_sub(output.first_y[0])
                    .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                let [p0, p1, p2, _] = planes.each_mut();
                let out0 =
                    p0.0.get_mut(local_y * p0.1..local_y * p0.1 + width)
                        .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                let out1 =
                    p1.0.get_mut(local_y * p1.1..local_y * p1.1 + width)
                        .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                let out2 =
                    p2.0.get_mut(local_y * p2.1..local_y * p2.1 + width)
                        .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
                crate::kernels::inverse_rct_scale_out_16(
                    inputs[0],
                    inputs[1],
                    inputs[2],
                    out0,
                    out1,
                    out2,
                    offset,
                    round,
                    shift,
                    max,
                    if msb { 16 - depth as u32 } else { 0 },
                );
            }
            PlanesMut::V210(_) => return crate::error::located(Error::BadParameter),
        }
        Ok(())
    }

    fn transform_component(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        buffers: &mut TransformBuffers,
        c: usize,
        slot: usize,
        idx: usize,
        output: &mut Output<'_>,
    ) -> Result<()> {
        let pi = &self.pi;
        let comp = &pi.components[c];
        let w = comp.width as usize;
        if c >= (pi.comps_num - pi.sd) as usize {
            // No IDWT is needed, but the precinct still contains every raw row.
            let first_y = idx * comp.precinct_height as usize;
            let rows =
                (comp.precinct_height as usize).min((comp.height as usize).saturating_sub(first_y));
            let input = coeff.bands(pi, c, idx);
            for row in 0..rows {
                for (x, value) in buffers.ring[slot][..w].iter_mut().enumerate() {
                    *value = (input[0][row * w + x] as i16 as i32).wrapping_shl(d.fq as u32);
                }
                self.write_line(c, first_y + row, &buffers.ring[slot][..w], d, output)?;
            }
            return Ok(());
        }
        let lines = buffers.transform(pi, coeff, c, slot, idx, d.fq as u32);
        let first_y = (idx * comp.precinct_height as usize) as i32 + lines.delta;
        for (y, line) in (first_y..).zip(lines.start..=lines.stop) {
            let at = lines.offsets[line];
            self.write_line(c, y as usize, &buffers.ring[slot][at..at + w], d, output)?;
        }
        Ok(())
    }
    fn transform_v210(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        buffers: &mut TransformBuffers,
        idx: usize,
        output: &mut Output<'_>,
    ) -> Result<()> {
        let pi = &self.pi;
        let lines: [idwt::Lines; 3] =
            core::array::from_fn(|c| buffers.transform(pi, coeff, c, c, idx, d.fq as u32));
        for line in &lines[1..] {
            if line.start != lines[0].start
                || line.stop != lines[0].stop
                || line.delta != lines[0].delta
            {
                return crate::error::located(Error::InvalidBitstream);
            }
        }
        let first_y = (idx * pi.components[0].precinct_height as usize) as i32 + lines[0].delta;
        for (y, line) in (first_y..).zip(lines[0].start..=lines[0].stop) {
            let at0 = lines[0].offsets[line];
            let at1 = lines[1].offsets[line];
            let at2 = lines[2].offsets[line];
            let w0 = pi.components[0].width as usize;
            let w1 = pi.components[1].width as usize;
            let w2 = pi.components[2].width as usize;
            self.write_v210_line(
                y as usize,
                &buffers.ring[0][at0..at0 + w0],
                &buffers.ring[1][at1..at1 + w1],
                &buffers.ring[2][at2..at2 + w2],
                &mut buffers.v210_rows,
                d,
                output,
            )?;
        }
        Ok(())
    }

    fn transform_all(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        buffers: &mut TransformBuffers,
        idx: usize,
        output: &mut Output<'_>,
    ) -> Result<()> {
        let pi = &self.pi;
        if matches!(&output.planes, PlanesMut::V210(_)) {
            return self.transform_v210(coeff, d, buffers, idx, output);
        }
        let mut c = 0;
        if self.rct_precinct {
            let lines: [idwt::Lines; 3] =
                core::array::from_fn(|c| buffers.transform(pi, coeff, c, c, idx, d.fq as u32));
            let w = pi.width as usize;
            let first_y = (idx * pi.components[0].precinct_height as usize) as i32 + lines[0].delta;
            for (y, line) in (first_y..).zip(lines[0].start..=lines[0].stop) {
                if d.tnlt == 0 {
                    let rows = core::array::from_fn::<_, 3, _>(|c| {
                        let at = lines[c].offsets[line];
                        &buffers.ring[c][at..at + w]
                    });
                    self.write_inverse_rct_line(y as usize, rows, d, output)?;
                } else {
                    for c in 0..3 {
                        let at = lines[c].offsets[line];
                        buffers.rct_rows[c].copy_from_slice(&buffers.ring[c][at..at + w]);
                    }
                    let [r, g, b] = &mut buffers.rct_rows;
                    crate::kernels::inverse_rct(r, g, b);
                    for c in 0..3 {
                        self.write_line(c, y as usize, &buffers.rct_rows[c], d, output)?;
                    }
                }
            }
            c = 3;
        }
        for c in c..pi.comps_num as usize {
            self.transform_component(coeff, d, buffers, c, c, idx, output)?;
        }
        Ok(())
    }
    fn slices(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        output: &mut Output<'_>,
        states: &mut [Reconstruction],
        executor: &mut crate::execution::Workers,
        threads: usize,
        parallel_slices: bool,
    ) -> Result<()> {
        #[cfg(feature = "std")]
        if parallel_slices {
            return executor.run(threads, Error::InvalidBitstream, || {
                match &mut output.planes {
                    PlanesMut::U8(planes) => self.slice_jobs(
                        coeff,
                        d,
                        0,
                        self.pi.slice_num as usize,
                        core::mem::take(planes),
                        [0; 4],
                        states,
                        byte_output,
                    ),
                    PlanesMut::U16(planes) => self.slice_jobs(
                        coeff,
                        d,
                        0,
                        self.pi.slice_num as usize,
                        core::mem::take(planes),
                        [0; 4],
                        states,
                        word_output,
                    ),
                    PlanesMut::V210(plane) => {
                        let mut planes = core::array::from_fn(|_| (&mut [][..], 0));
                        planes[0] = core::mem::take(plane);
                        self.slice_jobs(
                            coeff,
                            d,
                            0,
                            self.pi.slice_num as usize,
                            planes,
                            [0; 4],
                            states,
                            v210_output,
                        )
                    }
                }
            });
        }
        #[cfg(feature = "std")]
        if !self.rct_precinct && threads > 1 {
            return executor.run(threads, Error::InvalidBitstream, || {
                let count = self.pi.comps_num as usize;
                match &mut output.planes {
                    PlanesMut::U8(planes) => {
                        self.component_jobs(coeff, d, 0, &mut planes[..count], states, byte_output)
                    }
                    PlanesMut::U16(planes) => {
                        self.component_jobs(coeff, d, 0, &mut planes[..count], states, word_output)
                    }
                    PlanesMut::V210(_) => crate::error::located(Error::BadParameter),
                }
            });
        }
        #[cfg(not(feature = "std"))]
        let _ = (executor, threads, parallel_slices);
        self.slices_range(
            coeff,
            d,
            0,
            self.pi.slice_num as usize,
            output,
            &mut states[0],
        )
    }
    fn slices_range(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        first_slice: usize,
        end_slice: usize,
        output: &mut Output<'_>,
        state: &mut Reconstruction,
    ) -> Result<()> {
        let pi = &self.pi;
        // C worker context and final overlap context have distinct, persistent buffers.
        let Reconstruction { inside, overlap } = state;
        for slice in first_slice..end_slice {
            let first = slice * pi.precincts_per_slice as usize;
            let count =
                (pi.precincts_line_num as usize - first).min(pi.precincts_per_slice as usize);
            for line in 0..count {
                let idx = first + line;
                if pi.decom_v == 0 {
                    self.transform_all(coeff, d, inside, idx, output)?;
                } else if count > 2 {
                    if line == 0 && slice != 0 {
                        continue;
                    }
                    if line == 1 && slice != 0 {
                        for c in 0..pi.comps_num as usize {
                            inside.initialize(pi, coeff, c, c, idx + 1, d.fq as u32);
                        }
                    } else {
                        self.transform_all(coeff, d, inside, idx, output)?;
                    }
                }
            }
            if (slice == 0 && count > 2) || pi.decom_v == 0 {
                continue;
            }
            if self.rct_precinct || self.output_v210() {
                for c in 0..pi.comps_num as usize {
                    overlap.initialize(pi, coeff, c, c, first, d.fq as u32);
                }
                for line in 0..count.min(2) {
                    self.transform_all(coeff, d, overlap, first + line, output)?;
                }
            } else {
                // In the oracle all components reuse slot zero on the final path.
                for c in 0..pi.comps_num as usize {
                    overlap.initialize(pi, coeff, c, 0, first, d.fq as u32);
                    for line in 0..count.min(2) {
                        let idx = first + line;
                        self.transform_component(coeff, d, overlap, c, 0, idx, output)?;
                    }
                }
            }
        }
        Ok(())
    }
    // V1 emits one delayed row; V2 emits three. Split at the first row
    // actually emitted by the next slice, rather than its coefficient boundary.
    fn slice_output_start(&self, c: usize, slice: usize) -> usize {
        let comp = &self.pi.components[c];
        let lag = (1usize << comp.decom_v) - 1;
        (slice * self.pi.precincts_per_slice as usize * comp.precinct_height as usize)
            .saturating_sub(lag)
    }
    #[cfg(feature = "std")]
    fn slice_jobs<T: Send + 'static>(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        first: usize,
        end: usize,
        mut planes: [(&mut [T], usize); 4],
        origins: [usize; 4],
        states: &mut [Reconstruction],
        make: PlaneFactory<T>,
    ) -> Result<()> {
        if states.len() == 1 {
            let mut output = make(planes);
            output.first_y = origins;
            return self.slices_range(coeff, d, first, end, &mut output, &mut states[0]);
        }
        let mid_states = states.len() / 2;
        let mid = first + (end - first) * mid_states / states.len();
        let mut left = core::array::from_fn(|_| (&mut [][..], 0));
        let mut right = core::array::from_fn(|_| (&mut [][..], 0));
        let mut right_origins = origins;
        for c in 0..self.pi.comps_num as usize {
            let y = self.slice_output_start(c, mid);
            let (data, stride) = core::mem::take(&mut planes[c]);
            let at = y
                .checked_sub(origins[c])
                .and_then(|rows| rows.checked_mul(stride))
                .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
            if at > data.len() {
                return crate::error::located(Error::InvalidBitstream);
            }
            let (a, b) = data.split_at_mut(at);
            left[c] = (a, stride);
            right[c] = (b, stride);
            right_origins[c] = y;
        }
        let (left_states, right_states) = states.split_at_mut(mid_states);
        let (a, b) = crate::execution::join(
            || self.slice_jobs(coeff, d, first, mid, left, origins, left_states, make),
            || self.slice_jobs(coeff, d, mid, end, right, right_origins, right_states, make),
        );
        a?;
        b
    }
    #[cfg(feature = "std")]
    fn component_jobs<T: Send + 'static>(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        first: usize,
        planes: &mut [(&mut [T], usize)],
        states: &mut [Reconstruction],
        make: PlaneFactory<T>,
    ) -> Result<()> {
        if planes.len() == 1 {
            let mut views = core::array::from_fn(|_| (&mut [][..], 0));
            views[first] = core::mem::take(&mut planes[0]);
            return self.slices_component(coeff, d, first, &mut make(views), &mut states[0]);
        }
        let mid = planes.len() / 2;
        let (left, right) = planes.split_at_mut(mid);
        let (left_states, right_states) = states.split_at_mut(mid);
        let (a, b) = crate::execution::join(
            || self.component_jobs(coeff, d, first, left, left_states, make),
            || self.component_jobs(coeff, d, first + mid, right, right_states, make),
        );
        a?;
        b
    }
    #[cfg(feature = "std")]
    fn slices_component(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        c: usize,
        output: &mut Output<'_>,
        state: &mut Reconstruction,
    ) -> Result<()> {
        let pi = &self.pi;
        let Reconstruction { inside, overlap } = state;
        let emit = |buffers: &mut TransformBuffers,
                    slot: usize,
                    idx: usize,
                    output: &mut Output<'_>|
         -> Result<()> {
            self.transform_component(coeff, d, buffers, c, slot, idx, output)
        };
        for slice in 0..pi.slice_num as usize {
            let first = slice * pi.precincts_per_slice as usize;
            let count =
                (pi.precincts_line_num as usize - first).min(pi.precincts_per_slice as usize);
            for line in 0..count {
                let idx = first + line;
                if pi.decom_v == 0 {
                    emit(inside, c, idx, output)?;
                } else if count > 2 {
                    if line == 0 && slice != 0 {
                        continue;
                    }
                    if line == 1 && slice != 0 {
                        inside.initialize(pi, coeff, c, c, idx + 1, d.fq as u32);
                    } else {
                        emit(inside, c, idx, output)?;
                    }
                }
            }
            if (slice == 0 && count > 2) || pi.decom_v == 0 {
                continue;
            }
            overlap.initialize(pi, coeff, c, 0, first, d.fq as u32);
            for line in 0..count.min(2) {
                emit(overlap, 0, first + line, output)?;
            }
        }
        Ok(())
    }
    fn whole_frame(
        &self,
        coeff: &Coefficients,
        d: &HeaderDynamic,
        output: &mut Output<'_>,
        buffers: &mut TransformBuffers,
        planes: &mut [Vec<i32>; 4],
    ) -> Result<()> {
        let pi = &self.pi;
        for c in 0..pi.comps_num as usize {
            let length = pi.width as usize * pi.height as usize;
            let additional = length.saturating_sub(planes[c].len());
            planes[c]
                .try_reserve_exact(additional)
                .map_err(|_| whereat::at!(Error::OutOfMemory))?;
            planes[c].resize(length, 0);
            planes[c].fill(0);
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
                    coeff.nz(c, idx),
                    if idx > 0 { coeff.nz(c, idx - 1) } else { !0 },
                );
            }
        }
        for c in (pi.comps_num - pi.sd) as usize..pi.comps_num as usize {
            let comp = &pi.components[c];
            let w = comp.width as usize;
            for idx in 0..pi.precincts_line_num as usize {
                let input = coeff.bands(pi, c, idx);
                let first_row = idx * comp.precinct_height as usize;
                let rows = (comp.precinct_height as usize)
                    .min((comp.height as usize).saturating_sub(first_row));
                let at = first_row * w;
                for i in 0..rows * w {
                    planes[c][at + i] = (input[0][i] as i16 as i32).wrapping_shl(d.fq as u32);
                }
            }
        }
        match self.header.cpih {
            1 => {
                let [r, g, b, _] = planes;
                crate::kernels::inverse_rct(r, g, b);
            }
            3 => crate::mct::inverse_star(planes, pi.width as usize, pi.height as usize, d)?,
            _ => return crate::error::located(Error::InvalidBitstream),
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

#[cfg(feature = "std")]
type PlaneFactory<T> = for<'a> fn([(&'a mut [T], usize); 4]) -> Output<'a>;

#[cfg(feature = "std")]
fn byte_output<'a>(planes: [(&'a mut [u8], usize); 4]) -> Output<'a> {
    Output::new(PlanesMut::U8(planes))
}
#[cfg(feature = "std")]
fn word_output<'a>(planes: [(&'a mut [u16], usize); 4]) -> Output<'a> {
    Output::new(PlanesMut::U16(planes))
}
#[cfg(feature = "std")]
fn v210_output<'a>(planes: [(&'a mut [u8], usize); 4]) -> Output<'a> {
    let [plane, _, _, _] = planes;
    Output::new(PlanesMut::V210(plane))
}

// Divide contiguous slice ranges and entropy states without allocating jobs.
fn unpack_jobs(
    pi: &Pi,
    d: &HeaderDynamic,
    bitstream: &[u8],
    first: usize,
    ranges: &[(core::ops::Range<usize>, usize)],
    out: &mut [u16],
    nz: &mut [u64],
    stride: usize,
    offsets: &[[usize; 10]; 4],
    contexts: &mut [Vec<DecPrecinct>],
) -> Result<()> {
    if contexts.len() == 1 {
        let mut remaining = out;
        let mut remaining_nz = nz;
        for (i, (range, count)) in ranges.iter().enumerate() {
            let (current, rest) = remaining.split_at_mut(count * stride);
            let (current_nz, rest_nz) = remaining_nz.split_at_mut(count * 4);
            remaining = rest;
            remaining_nz = rest_nz;
            unpack_slice(
                pi,
                d,
                first + i,
                &bitstream[range.clone()],
                current,
                current_nz,
                stride,
                offsets,
                &mut contexts[0],
            )?;
        }
        return Ok(());
    }
    let mid = contexts.len() / 2;
    let count = ranges.len() / contexts.len() * mid + mid.min(ranges.len() % contexts.len());
    let (left_jobs, right_jobs) = ranges.split_at(count);
    let split = left_jobs.iter().map(|(_, n)| n * stride).sum();
    let nz_split = left_jobs.iter().map(|(_, n)| n * 4).sum();
    let (left, right) = out.split_at_mut(split);
    let (left_nz, right_nz) = nz.split_at_mut(nz_split);
    let (left_contexts, right_contexts) = contexts.split_at_mut(mid);
    let (a, b) = crate::execution::join(
        || {
            unpack_jobs(
                pi,
                d,
                bitstream,
                first,
                left_jobs,
                left,
                left_nz,
                stride,
                offsets,
                left_contexts,
            )
        },
        || {
            unpack_jobs(
                pi,
                d,
                bitstream,
                first + count,
                right_jobs,
                right,
                right_nz,
                stride,
                offsets,
                right_contexts,
            )
        },
    );
    a?;
    b
}

// Each call owns a disjoint slice of the coefficient frame. Ring state is worker-local.
fn unpack_slice(
    pi: &Pi,
    d: &HeaderDynamic,
    slice: usize,
    stream: &[u8],
    out: &mut [u16],
    nz: &mut [u64],
    stride: usize,
    offsets: &[[usize; 10]; 4],
    precincts: &mut [DecPrecinct],
) -> Result<()> {
    let mut r = BitReader::new(stream);
    if header::get_slice_header(&mut r)? as usize != slice {
        return crate::error::located(Error::InvalidBitstream);
    }
    let cols = pi.precincts_col_num as usize;
    let lines = (pi.precincts_line_num as usize - slice * pi.precincts_per_slice as usize)
        .min(pi.precincts_per_slice as usize);
    for line in 0..lines {
        nz.get_mut(line * 4..line * 4 + 4)
            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?
            .fill(0);
        for column in 0..cols {
            let idx = slice * pi.precincts_per_slice as usize + line;
            let info_idx = usize::from(idx == pi.precincts_line_num as usize - 1) * 2
                + usize::from(column == cols - 1);
            let info = &pi.p_info[info_idx];
            let mut coefficients = unpack::CoefficientView {
                frame_line: out
                    .get_mut(line * stride..(line + 1) * stride)
                    .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?,
                offsets,
                column,
            };
            let (top, current) = precincts.split_at_mut(cols);
            unpack::unpack_precinct(
                &mut r,
                &mut current[0],
                &mut coefficients,
                if line == 0 { None } else { Some(&top[column]) },
                pi,
                info,
                d,
            )?;
            unpack::reconstruct_coefficients(
                &mut current[0],
                &mut coefficients,
                pi,
                info,
                d.qpih != 0,
                d.qpih == 0,
            )?;
            for c in 0..pi.comps_num as usize {
                nz[line * 4 + c] |= current[0].band_nz[c];
            }
            precincts.swap(column, cols);
        }
    }
    if r.offset as usize != stream.len() {
        return crate::error::located(Error::InvalidBitstream);
    }
    Ok(())
}
