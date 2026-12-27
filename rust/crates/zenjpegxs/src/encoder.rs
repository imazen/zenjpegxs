//! EncHandle.c, PackStageProcess.c and FinalStageProcess.c.
use crate::{
    dwt::{DwtContext, LowCpuContext},
    error::{Error, Result},
    header::{self, HeaderConst, HeaderDynamic},
    pi::*,
    pi_enc::PiEnc,
    rc::{self, Precinct},
    types::*,
    unpack::{resize, zeros},
    writer::BitWriter,
};
use alloc::vec::Vec;

#[path = "encoder/packet.rs"]
mod packet;
use core::ops::Range;
pub use packet::PacketEncoder;

#[cfg(test)]
#[path = "encoder/reuse_tests.rs"]
mod reuse_tests;

#[cfg(test)]
#[path = "encoder/wide_tests.rs"]
mod wide_tests;

#[cfg(test)]
#[path = "encoder/stream_tests.rs"]
mod stream_tests;
/// Low-level fixed-shape session parameters corresponding to the SVT interface.
///
/// Prefer [`crate::EncoderConfig::encode`] for typed inputs and external frame context.
#[derive(Clone, Debug)]
pub struct EncoderSessionConfig {
    /// Luma width in pixels, from 4 through 65535. Subsampled formats require an even width.
    pub width: u32,
    /// Luma height in pixels, from 1 through 65535. YUV420 requires an even height.
    pub height: u32,
    /// Sample precision, from 8 through 14 bits. Use u16 planes above 8 bits.
    pub bit_depth: u8,
    /// Input plane arrangement and sampling; grayscale encoding is unsupported.
    pub format: ColourFormat,
    /// Numerator of the target compressed bits per luma pixel; ignored in lossless mode.
    pub bpp_numerator: u32,
    /// Nonzero denominator of the rate target; ignored in lossless mode.
    pub bpp_denominator: u32,
    /// Vertical wavelet levels, from 0 through 2; YUV420 requires at least one.
    pub decom_v: u8,
    /// Horizontal wavelet levels, from 1 through 5 and at least `decom_v`.
    pub decom_h: u8,
    /// Maximum slice height in luma rows. Interior slices require a multiple of 2^decom_v.
    pub slice_height: u32,
    /// Coefficient quantizer for lossy encoding.
    pub quantization: QuantType,
    /// Distribution of the rate budget across precincts and slices.
    pub rate_control: RateControl,
    /// Placement and rate estimation of coefficient signs.
    pub signs: SignHandling,
    /// Enable significance-group coding.
    pub significance: bool,
    /// Prediction of bit-plane counts from the previous precinct.
    pub vertical_prediction: VerticalPrediction,
    /// Disable raw packet coding for compatibility with decoders that lack it.
    pub raw_mode_disabled: bool,
    /// Emit an empty CAP marker when no capability bit is required.
    pub cap_compat: bool,
    /// Preserve input samples exactly, using variable frame sizes instead of the rate target.
    pub lossless: bool,
    /// Read high-bit-depth input from the high bits of each u16; rejected in lossless mode.
    pub msb_aligned: bool,
    /// Apply reversible RGB colour decorrelation; requires RGB and the LowLatency profile.
    pub color_transform: bool,
    /// EncoderSession work scheduling. Zero vertical levels select LowLatency internally.
    pub cpu_profile: CpuProfile,
    /// Worker budget; zero chooses available native parallelism. no_std and wasm use one.
    pub threads: usize,
    /// Return header/slice packet ranges in the completed frame; rejected in lossless mode.
    /// Encoding still completes the whole frame before returning.
    pub slice_packetization: bool,
    /// PIH profile codeword; zero derives it from the input configuration.
    pub profile_override: u16,
    /// PIH level/sublevel codeword; 0xffff derives it, while zero means unrestricted.
    pub level_override: u16,
}
impl Default for EncoderSessionConfig {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            bit_depth: 0,
            format: ColourFormat::Yuv444,
            bpp_numerator: 0,
            bpp_denominator: 1,
            decom_v: 2,
            decom_h: 5,
            slice_height: 16,
            quantization: QuantType::Deadzone,
            rate_control: RateControl::PerPrecinctMovePadding,
            signs: SignHandling::Off,
            significance: true,
            vertical_prediction: VerticalPrediction::Disabled,
            raw_mode_disabled: false,
            cap_compat: false,
            lossless: false,
            msb_aligned: false,
            color_transform: false,
            cpu_profile: CpuProfile::LowLatency,
            threads: 0,
            slice_packetization: false,
            profile_override: 0,
            level_override: 0xffff,
        }
    }
}
/// Encoded frame with optional packet boundaries (header, then slices).
#[derive(Debug, Default)]
pub struct EncodedFrame {
    /// Complete codestream, from SOC through EOC.
    pub data: Vec<u8>,
    /// Header/slice byte ranges into `data` when slice packetization is enabled;
    /// otherwise a single range covers the complete codestream.
    /// These ranges borrow no encoder storage and remain valid with this frame's bytes.
    pub packets: Vec<Range<usize>>,
}
/// Fixed-shape native session with validated, reusable configuration.
/// Prefer [`crate::Encoder`] to bind geometry from each admitted image.
pub struct EncoderSession {
    config: EncoderSessionConfig,
    // Raw sessions consume the full MSB word, as the C encoder does.
    typed_msb_shift: u8,
    interleaved_channels: u8,
    pi: Pi,
    pe: PiEnc,
    header: Vec<u8>,
    lcod_at: usize,
    dynamic: HeaderDynamic,
    slice_sizes: Vec<u32>,
    layout: ImageLayout,
    scratch: Option<EncoderScratch>,
    frame_tag: u64,
    packet_scratch: Vec<u8>,
}
struct EncodeWorker {
    dwt: Option<DwtContext>,
    precincts: Vec<Precinct>,
    budgets: Vec<u32>,
}
impl EncodeWorker {
    fn new(pi: &Pi, config: &EncoderSessionConfig) -> Result<Self> {
        let latency = config.cpu_profile == CpuProfile::LowLatency;
        Ok(Self {
            dwt: if latency {
                Some(DwtContext::new(pi, config.color_transform, false)?)
            } else {
                None
            },
            precincts: Vec::new(),
            budgets: Vec::new(),
        })
    }
}
struct EncoderScratch {
    workers: crate::execution::Workers,
    contexts: Vec<EncodeWorker>,
    low_cpu: Vec<LowCpuContext>,
    low_coeff: Option<ComponentCoefficients>,
    lengths: Vec<usize>,
}
impl EncoderScratch {
    fn new(pi: &Pi) -> Result<Self> {
        Ok(Self {
            workers: Default::default(),
            contexts: Vec::new(),
            low_cpu: Vec::new(),
            low_coeff: None,
            lengths: zeros(pi.slice_num as usize)?,
        })
    }
}
// Component-major coefficients keep LowCpu DWT writes contiguous. Rate-control
// metadata stays bounded by the slice workers rather than scaling per frame row.
struct ComponentCoefficients {
    data: Vec<u16>,
    offsets: [usize; 4],
    strides: [usize; 4],
}
impl ComponentCoefficients {
    fn new(pi: &Pi, pe: &PiEnc) -> Result<Self> {
        let mut total = 0usize;
        let mut offsets = [0; 4];
        for (c, offset) in offsets.iter_mut().enumerate().take(pi.comps_num as usize) {
            *offset = total;
            total = total
                .checked_add(
                    pe.coeff_size[c]
                        .checked_mul(pi.precincts_line_num as usize)
                        .ok_or_else(|| whereat::at!(Error::OutOfMemory))?,
                )
                .ok_or_else(|| whereat::at!(Error::OutOfMemory))?;
        }
        Ok(Self {
            data: zeros(total)?,
            offsets,
            strides: pe.coeff_size,
        })
    }
    fn component(&self, c: usize, idx: usize) -> &[u16] {
        let at = self.offsets[c] + idx * self.strides[c];
        &self.data[at..at + self.strides[c]]
    }
}
fn worst_case(pi: &Pi, raw: bool) -> u64 {
    let gc = if raw { 4 } else { 16 };
    let group = 16 * pi.coeff_group_size as u64 + gc;
    let mut max = 0;
    for info in &pi.p_info {
        if info.packets_exist_num < 0 {
            continue;
        }
        let mut bytes =
            (40 + pi.bands_num_exists as u64 * 2).div_ceil(8) + 7 * info.packets_exist_num as u64;
        for pkt in &pi.packets[..pi.packets_num as usize] {
            let mut bits = 0;
            for idx in pkt.band_start as usize..pkt.band_stop as usize {
                let g = pi.global_band_info[idx];
                let bi = info.b_info[g.comp_id as usize][g.band_id as usize];
                if pkt.line_idx < bi.height {
                    bits += bi.gcli_width as u64 * group;
                }
            }
            bytes += bits.div_ceil(8) + 4;
        }
        max = max.max(bytes);
    }
    max * pi.precincts_line_num as u64 * pi.precincts_col_num as u64
        + 256
        + 6 * pi.slice_num as u64
        + 2
}
impl EncoderSession {
    /// Validate parameters and construct the codestream's fixed header.
    pub fn new(config: EncoderSessionConfig) -> Result<Self> {
        use whereat::ResultAtExt as _;
        Self::new_resolved(config, None, None).at()
    }
    /// Construct with exact PIH declarations, including explicit unrestricted zero.
    ///
    /// This is a compatibility hook for the CLI. New applications should use
    /// [`crate::EncoderConfig`], whose checked selections resolve these values.
    #[doc(hidden)]
    pub fn new_with_stream_declarations(
        config: EncoderSessionConfig,
        profile: u16,
        level: u16,
    ) -> Result<Self> {
        use whereat::ResultAtExt as _;
        Self::new_resolved(config, None, Some((profile, level))).at()
    }
    pub(crate) fn new_resolved(
        mut config: EncoderSessionConfig,
        frame_bytes: Option<u32>,
        declarations: Option<(u16, u16)>,
    ) -> Result<Self> {
        let c = &mut config;
        if c.width < 4
            || c.width > 65535
            || c.height == 0
            || c.height > 65535
            || !(8..=14).contains(&c.bit_depth)
        {
            return crate::error::located(Error::BadParameter);
        }
        if c.lossless && c.color_transform && c.bit_depth > 12 {
            return crate::error::located(Error::BadParameter);
        }
        let (num, sx, sy) = c.format.sampling()?;
        if c.format == ColourFormat::Gray
            || c.decom_v > 2
            || c.decom_h > 5
            || c.decom_h < c.decom_v
            || c.decom_h == 0
        {
            return crate::error::located(Error::BadParameter);
        }
        if c.format == ColourFormat::Yuv420 && c.decom_v == 0 {
            return crate::error::located(Error::BadParameter);
        }
        if c.slice_height == 0 {
            return crate::error::located(Error::BadParameter);
        }
        if c.slice_height >= c.height {
            c.slice_height = c.height;
        } else if !c.slice_height.is_multiple_of(1 << c.decom_v) {
            return crate::error::located(Error::BadParameter);
        }
        let mut bytes = 0u64;
        if !c.lossless {
            if frame_bytes.is_none() && (c.bpp_denominator == 0 || c.bpp_numerator == 0) {
                return crate::error::located(Error::BadParameter);
            }
            bytes = if let Some(n) = frame_bytes {
                u64::from(n)
            } else {
                (c.width as u64 * c.height as u64 * c.bpp_numerator as u64
                    / c.bpp_denominator as u64)
                    .div_ceil(8)
            };
            if bytes == 0 || bytes > u32::MAX as u64 {
                return crate::error::located(Error::BadParameter);
            }
        }
        if c.lossless {
            c.rate_control = RateControl::PerPrecinct;
            if c.msb_aligned || c.slice_packetization {
                return crate::error::located(Error::BadParameter);
            }
        }
        let original_profile = c.cpu_profile;
        if c.decom_v == 0 {
            c.cpu_profile = CpuProfile::LowLatency;
        }
        if matches!(
            c.format,
            ColourFormat::Yuv422
                | ColourFormat::Yuv420
                | ColourFormat::Yuv422Alpha
                | ColourFormat::PackedV210
        ) && !c.width.is_multiple_of(2)
        {
            return crate::error::located(Error::BadParameter);
        }
        if c.format == ColourFormat::Yuv420 && !c.height.is_multiple_of(2) {
            return crate::error::located(Error::BadParameter);
        }
        if c.format == ColourFormat::PackedYuv444OrRgb && c.cpu_profile == CpuProfile::LowCpu {
            return crate::error::located(Error::BadParameter);
        }
        if c.format == ColourFormat::PackedV210
            && (c.bit_depth != 10 || c.cpu_profile == CpuProfile::LowCpu || c.msb_aligned)
        {
            return crate::error::located(Error::BadParameter);
        }
        if c.color_transform
            && (original_profile != CpuProfile::LowLatency || c.format != ColourFormat::Rgb)
        {
            return crate::error::located(Error::BadParameter);
        }
        let mut pi = Pi::compute(
            true,
            num,
            GROUP_SIZE,
            SIGNIFICANCE_GROUP_SIZE,
            c.width,
            c.height,
            c.decom_h as u32,
            c.decom_v as u32,
            0,
            &sx,
            &sy,
            0,
            c.slice_height,
        )?;
        // V0 packets can contain a full component line. Force the longer
        // length fields before rate allocation computes packet overhead.
        if pi.decom_v == 0 && pi.width * pi.comps_num >= 16376 {
            pi.use_short_header = false;
        }
        if c.lossless {
            bytes = worst_case(&pi, !c.raw_mode_disabled);
            if bytes > u32::MAX as u64 {
                return crate::error::located(Error::BadParameter);
            }
        }
        crate::weights::calculate(&mut pi, c.format)?;
        let pe = PiEnc::new(&pi);
        let h = HeaderConst {
            ppih: if let Some((profile, _)) = declarations {
                profile as u32
            } else if c.profile_override != 0 {
                c.profile_override as u32
            } else {
                crate::profile::profile(c.format, c.bit_depth, c.lossless) as u32
            },
            plev: if let Some((_, level)) = declarations {
                level as u32
            } else if c.level_override != 0xffff {
                c.level_override as u32
            } else {
                crate::profile::level(
                    c.width,
                    c.height,
                    c.bpp_numerator,
                    c.bpp_denominator,
                    c.lossless,
                ) as u32
            },
            cpih: c.color_transform as u8,
            bit_depth: [c.bit_depth; 4],
            ..Default::default()
        };
        let d = HeaderDynamic {
            lcod: bytes as u32,
            bw: if c.lossless { c.bit_depth } else { 20 },
            fq: if c.lossless { 0 } else { 8 },
            rl: (!c.raw_mode_disabled) as u8,
            qpih: (c.quantization == QuantType::Uniform) as u8,
            fs: (c.signs != SignHandling::Off) as u8,
            rm: (c.vertical_prediction == VerticalPrediction::ZeroCoefficients) as u8,
            ..Default::default()
        };
        let mut header = zeros(256)?;
        let mut w = BitWriter::new(&mut header);
        let lcod_at = header::write_header(&mut w, &pi, &h, &d, c.lossless, c.cap_compat) as usize;
        let size = w.offset as usize;
        header.truncate(size);
        let overhead = size as u32 + 2 + 6 * pi.slice_num;
        if overhead >= d.lcod {
            return crate::error::located(if frame_bytes.is_some() {
                Error::ImpossibleCompression
            } else {
                Error::BadParameter
            });
        }
        let all = d.lcod - overhead;
        let last_count = pi.precincts_line_num - (pi.slice_num - 1) * pi.precincts_per_slice;
        let base = all / pi.precincts_line_num;
        let mut regular = base * pi.precincts_per_slice;
        let mut last = base * last_count;
        let left = all - last - regular * (pi.slice_num - 1);
        if pi.slice_num > 1 {
            regular += ((left
                .wrapping_mul(pi.slice_num - 1)
                .wrapping_mul(pi.precincts_per_slice))
                / pi.precincts_line_num)
                / (pi.slice_num - 1);
        }
        last += left.wrapping_mul(last_count) / pi.precincts_line_num;
        let left = all - last - regular * (pi.slice_num - 1);
        let mut slice_sizes = Vec::new();
        slice_sizes
            .try_reserve_exact(pi.slice_num as usize)
            .map_err(|_| whereat::at!(Error::OutOfMemory))?;
        let mut rest = d.lcod - size as u32;
        for i in 0..pi.slice_num {
            let size = if i == pi.slice_num - 1 {
                rest
            } else {
                regular + u32::from(i < left) + 6
            };
            slice_sizes.push(size);
            rest -= size;
        }
        let layout = ImageLayout {
            width: c.width,
            height: c.height,
            bit_depth: c.bit_depth,
            format: c.format,
            plane_count: if matches!(
                c.format,
                ColourFormat::PackedYuv444OrRgb | ColourFormat::PackedV210
            ) {
                1
            } else {
                num as u8
            },
            planes: core::array::from_fn(|i| PlaneLayout {
                width: pi.components[i].width,
                height: pi.components[i].height,
            }),
        };
        #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
        if config.threads == 0 {
            config.threads = std::thread::available_parallelism().map_or(1, usize::from);
        }
        #[cfg(any(not(feature = "std"), target_arch = "wasm32"))]
        {
            config.threads = 1;
        }
        let interleaved_channels = if config.format == ColourFormat::PackedYuv444OrRgb {
            3
        } else {
            0
        };
        Ok(Self {
            config,
            typed_msb_shift: 0,
            interleaved_channels,
            pi,
            pe,
            header,
            lcod_at,
            dynamic: d,
            slice_sizes,
            layout,
            scratch: None,
            frame_tag: 0,
            packet_scratch: Vec::new(),
        })
    }
    pub(crate) fn msb_aligned(&self) -> bool {
        self.config.msb_aligned
    }
    pub(crate) fn set_input_storage(&mut self, shift: u8, interleaved_channels: u8) {
        self.typed_msb_shift = shift;
        self.interleaved_channels = interleaved_channels;
    }
    /// Required input geometry.
    pub fn layout(&self) -> ImageLayout {
        self.layout
    }
    /// Start ordered header/slice packet encoding from strided frame planes.
    ///
    /// [`PacketEncoder::next_packet`] computes bounded batches of at most one
    /// slice per configured worker. Lossless framing is rejected, matching the C packet API.
    /// The session borrows this encoder until it completes or is dropped.
    pub fn packets<'a>(&'a mut self, input: PlanesRef<'a>) -> Result<PacketEncoder<'a>> {
        use whereat::ResultAtExt as _;
        PacketEncoder::new(self, input).at()
    }
    /// Encode a frame from strided input planes.
    pub fn encode(&mut self, input: PlanesRef<'_>) -> Result<EncodedFrame> {
        let mut output = EncodedFrame {
            data: Vec::new(),
            packets: Vec::new(),
        };
        use whereat::ResultAtExt as _;
        self.encode_into(input, &mut output).at()?;
        Ok(output)
    }
    /// Encode into reusable frame buffers, growing capacities fallibly as needed.
    ///
    /// The input may use strided rows. The bytes and packet ranges are identical
    /// to [`Self::encode`]. Reusing an output with sufficient capacity avoids
    /// allocating new output vectors for each frame.
    ///
    /// On error both vector lengths are zero; their capacities remain reusable.
    pub fn encode_into(&mut self, input: PlanesRef<'_>, output: &mut EncodedFrame) -> Result<()> {
        output.packets.clear();
        // Retain initialized bytes until the writer replaces them. Clearing the
        // length here would make resize zero the entire output on every frame.
        use whereat::ResultAtExt as _;
        let result = self.encode_frame_into(input, output).at();
        if result.is_err() {
            output.data.clear();
            output.packets.clear();
        }
        result
    }
    fn check_input_planes(&self, input: PlanesRef<'_>) -> Result<()> {
        let packed = self.interleaved_channels != 0;
        let v210 = self.config.format == ColourFormat::PackedV210;
        let storage_ok = if v210 {
            matches!(input, PlanesRef::V210(_))
        } else {
            matches!(input, PlanesRef::U8(_)) == (self.config.bit_depth <= 8)
                && !matches!(input, PlanesRef::V210(_))
        };
        if !storage_ok {
            return crate::error::located(Error::BadParameter);
        }
        if v210 {
            return input.check_v210(self.pi.width, self.pi.height);
        }
        for c in 0..if packed {
            1
        } else {
            self.pi.comps_num as usize
        } {
            input.check(
                c,
                self.pi.components[c].width,
                self.pi.components[c].height,
                self.interleaved_channels.max(1),
            )?;
        }
        Ok(())
    }

    fn encode_frame_into(&mut self, input: PlanesRef<'_>, output: &mut EncodedFrame) -> Result<()> {
        self.check_input_planes(input)?;
        let workers = self.config.threads.max(1).min(self.pi.slice_num as usize);
        let mut scratch = match self.scratch.take() {
            Some(scratch) => scratch,
            None => EncoderScratch::new(&self.pi)?,
        };
        self.frame_tag = self.frame_tag.wrapping_add(1);
        let result = self.encode_workers(input, workers, &mut scratch, output);
        self.scratch = Some(scratch);
        result
    }
    fn encode_workers(
        &self,
        input: PlanesRef<'_>,
        count: usize,
        scratch: &mut EncoderScratch,
        output: &mut EncodedFrame,
    ) -> Result<()> {
        let EncoderScratch {
            workers,
            contexts,
            low_cpu,
            low_coeff,
            lengths,
        } = scratch;
        while contexts.len() < count {
            contexts
                .try_reserve(1)
                .map_err(|_| whereat::at!(Error::OutOfMemory))?;
            contexts.push(EncodeWorker::new(&self.pi, &self.config)?);
        }
        for context in contexts.iter_mut() {
            if let Some(dwt) = &mut context.dwt {
                dwt.begin_frame(
                    self.frame_tag,
                    self.typed_msb_shift,
                    self.interleaved_channels,
                );
            }
        }
        let EncodedFrame { data, packets } = output;
        resize(data, self.dynamic.lcod as usize)?;
        data.fill(0);
        data[..self.header.len()].copy_from_slice(&self.header);
        let pool_threads = count.max(if self.config.cpu_profile == CpuProfile::LowCpu {
            self.config.threads.min(self.pi.comps_num as usize)
        } else {
            1
        });
        if self.config.cpu_profile == CpuProfile::LowCpu {
            while low_cpu.len() < self.pi.comps_num as usize {
                low_cpu
                    .try_reserve(1)
                    .map_err(|_| whereat::at!(Error::OutOfMemory))?;
                low_cpu.push(LowCpuContext::new(&self.pi)?);
            }
            if low_coeff.is_none() {
                *low_coeff = Some(ComponentCoefficients::new(&self.pi, &self.pe)?);
            }
            let frame = low_coeff.as_mut().unwrap();
            workers.run(pool_threads, Error::EncodeFrame, || {
                self.dwt_components(&input, 0, low_cpu, &mut frame.data, pool_threads > 1)
            })?;
        }
        lengths.fill(0);
        workers.run(pool_threads, Error::EncodeFrame, || {
            self.encode_jobs(
                &input,
                0,
                &mut data[self.header.len()..],
                lengths,
                &mut contexts[..count],
                low_coeff.as_ref(),
            )
        })?;
        packets.clear();
        packets
            .try_reserve_exact(if self.config.slice_packetization {
                self.pi.slice_num as usize + 1
            } else {
                1
            })
            .map_err(|_| whereat::at!(Error::OutOfMemory))?;
        if self.config.slice_packetization {
            packets.push(0..self.header.len());
        }
        let mut source = self.header.len();
        let mut at = source;
        for (slice, &window) in self.slice_sizes.iter().enumerate() {
            let actual = lengths[slice];
            if self.config.lossless {
                data.copy_within(source..source + actual, at);
            }
            if self.config.slice_packetization {
                packets.push(at..at + actual);
            }
            at += actual;
            source += window as usize;
        }
        data.truncate(at);
        if self.config.lossless {
            data[self.lcod_at..self.lcod_at + 4].copy_from_slice(&(at as u32).to_be_bytes());
        }
        if !self.config.slice_packetization {
            packets.push(0..data.len());
        }
        Ok(())
    }
    fn dwt_components(
        &self,
        input: &PlanesRef<'_>,
        first: usize,
        contexts: &mut [LowCpuContext],
        mut out: &mut [u16],
        parallel: bool,
    ) -> Result<()> {
        if contexts.len() == 1 || !parallel {
            for (i, context) in contexts.iter_mut().enumerate() {
                context.begin_frame(
                    self.frame_tag,
                    self.typed_msb_shift,
                    self.interleaved_channels,
                );
                let c = first + i;
                let stride = self.pe.coeff_size[c];
                let (current, rest) =
                    out.split_at_mut(stride * self.pi.precincts_line_num as usize);
                out = rest;
                for (idx, coefficients) in current.chunks_exact_mut(stride).enumerate() {
                    context.calculate(
                        &self.pi,
                        &self.pe,
                        &self.config,
                        input,
                        c,
                        idx,
                        self.dynamic.bw,
                        self.dynamic.fq,
                        coefficients,
                    )?;
                }
            }
            return Ok(());
        }
        let mid = contexts.len() / 2;
        let split = self.pe.coeff_size[first..first + mid].iter().sum::<usize>()
            * self.pi.precincts_line_num as usize;
        let (left, right) = out.split_at_mut(split);
        let (left_contexts, right_contexts) = contexts.split_at_mut(mid);
        let (a, b) = crate::execution::join(
            || self.dwt_components(input, first, left_contexts, left, parallel),
            || self.dwt_components(input, first + mid, right_contexts, right, parallel),
        );
        a?;
        b
    }
    fn encode_jobs(
        &self,
        input: &PlanesRef<'_>,
        first: usize,
        mut data: &mut [u8],
        lengths: &mut [usize],
        contexts: &mut [EncodeWorker],
        precomputed: Option<&ComponentCoefficients>,
    ) -> Result<()> {
        if contexts.len() == 1 {
            for (i, length) in lengths.iter_mut().enumerate() {
                let slice = first + i;
                let (window, rest) = data.split_at_mut(self.slice_sizes[slice] as usize);
                data = rest;
                *length = self.encode_slice(input, slice, window, precomputed, &mut contexts[0])?;
            }
            return Ok(());
        }
        let mid = contexts.len() / 2;
        let slices = lengths.len() / contexts.len() * mid + mid.min(lengths.len() % contexts.len());
        let bytes = self.slice_sizes[first..first + slices]
            .iter()
            .map(|&n| n as usize)
            .sum();
        let (left_data, right_data) = data.split_at_mut(bytes);
        let (left_lengths, right_lengths) = lengths.split_at_mut(slices);
        let (left_contexts, right_contexts) = contexts.split_at_mut(mid);
        let (a, b) = crate::execution::join(
            || {
                self.encode_jobs(
                    input,
                    first,
                    left_data,
                    left_lengths,
                    left_contexts,
                    precomputed,
                )
            },
            || {
                self.encode_jobs(
                    input,
                    first + slices,
                    right_data,
                    right_lengths,
                    right_contexts,
                    precomputed,
                )
            },
        );
        a?;
        b
    }
    fn encode_slice(
        &self,
        input: &PlanesRef<'_>,
        slice: usize,
        window: &mut [u8],
        precomputed: Option<&ComponentCoefficients>,
        context: &mut EncodeWorker,
    ) -> Result<usize> {
        let last = slice + 1 == self.pi.slice_num as usize;
        let first = slice * self.pi.precincts_per_slice as usize;
        let count =
            (self.pi.precincts_line_num as usize - first).min(self.pi.precincts_per_slice as usize);
        let EncodeWorker {
            dwt,
            precincts,
            budgets,
        } = context;
        let per_precinct = matches!(
            self.config.rate_control,
            RateControl::PerPrecinct | RateControl::PerPrecinctMovePadding
        );
        let prediction = self.config.vertical_prediction != VerticalPrediction::Disabled;
        let retained = if per_precinct {
            count.min(if prediction { 2 } else { 1 })
        } else {
            count
        };
        precincts
            .try_reserve_exact(retained.saturating_sub(precincts.len()))
            .map_err(|_| whereat::at!(Error::OutOfMemory))?;
        while precincts.len() < retained {
            let idx = first + precincts.len();
            precincts.push(Precinct::new(&self.pi, &self.pe, idx, prediction)?);
        }
        let capacity = window.len();
        let mut w = BitWriter::new(window);
        let available = (capacity - 6 - if last { 2 } else { 0 }) as u32;
        if per_precinct {
            // C's per-precinct flow interleaves DWT, RC and packing while only
            // retaining the preceding precinct needed by vertical prediction.
            header::write_slice_header(&mut w, slice as u16);
            let mut padding = 0;
            for (i, budget) in self.precinct_budgets(available, count).enumerate() {
                let (p, top) = if prediction && i > 0 {
                    let slot = i & 1;
                    let [p, top] = precincts
                        .get_disjoint_mut([slot, slot ^ 1])
                        .map_err(|_| whereat::at!(Error::EncodeFrame))?;
                    (p, Some(top))
                } else {
                    (&mut precincts[0], None)
                };
                self.prepare_precinct(input, precomputed, first + i, i == 0, dwt, p)?;
                padding = self.pack_precinct(
                    &mut w,
                    p,
                    top,
                    budget + padding,
                    self.config.rate_control != RateControl::PerPrecinct && i + 1 < count,
                )?;
            }
        } else {
            for (i, p) in precincts[..count].iter_mut().enumerate() {
                self.prepare_precinct(input, precomputed, first + i, i == 0, dwt, p)?;
            }
            resize(budgets, count)?;
            budgets.fill(0);
            self.pack_slice(slice, &mut precincts[..count], available, &mut w, budgets)?;
        }
        let actual = w.offset as usize;
        let available = capacity - if last { 2 } else { 0 };
        if (self.config.lossless && actual > available)
            || (!self.config.lossless && actual != available)
        {
            return crate::error::located(Error::EncodeFrame);
        }
        if last {
            w.u16(header::EOC);
        }
        Ok(w.offset as usize)
    }
    fn prepare_precinct(
        &self,
        input: &PlanesRef<'_>,
        precomputed: Option<&ComponentCoefficients>,
        index: usize,
        first: bool,
        dwt: &mut Option<DwtContext>,
        precinct: &mut Precinct,
    ) -> Result<()> {
        precinct.reuse(&self.pi, index);
        if let Some(frame) = precomputed {
            for c in 0..self.pi.comps_num as usize {
                DwtContext::store(&self.pi, c, frame.component(c, index), precinct)?;
            }
        } else {
            dwt.as_mut()
                .ok_or_else(|| whereat::at!(Error::EncodeFrame))?
                .calculate(
                    &self.pi,
                    &self.pe,
                    &self.config,
                    input,
                    index,
                    first,
                    self.dynamic.bw,
                    self.dynamic.fq,
                    precinct,
                )?;
        }
        precinct.prepare_costs(&self.pi, &self.config);
        Ok(())
    }
    fn precinct_budgets(&self, available: u32, count: usize) -> impl Iterator<Item = u32> {
        let mut base = available / count as u32;
        let mut left = available - base * count as u32;
        let mut first = base;
        if self.config.rate_control == RateControl::PerPrecinctMovePadding {
            let percent = if self.config.signs == SignHandling::Fast {
                20
            } else {
                10
            };
            first = (first * (100 + percent) / 100).min(available);
            if count > 1 {
                base = (available - first) / (count as u32 - 1);
                left = available - base * (count as u32 - 1) - first;
            } else {
                left = 0;
            }
        }
        (0..count).map(move |i| (if i == 0 { first } else { base }) + u32::from((i as u32) < left))
    }
    fn pack_precinct(
        &self,
        w: &mut BitWriter<'_>,
        p: &mut Precinct,
        top: Option<&mut Precinct>,
        available: u32,
        move_padding: bool,
    ) -> Result<u32> {
        rc::precinct(p, top, &self.pi, &self.pe, &self.config, available)?;
        let mut padding = 0;
        if move_padding {
            padding = p.padding;
            p.total -= p.padding;
            p.padding = 0;
            p.cut = self.config.signs == SignHandling::Fast;
        }
        let fused_deadzone = self.config.quantization == QuantType::Deadzone
            && self.config.signs == SignHandling::Off;
        if !fused_deadzone {
            crate::pack::quantize(p, &self.pi, self.config.quantization)?;
        }
        crate::pack::precinct(w, p, &self.pi, self.config.signs, fused_deadzone)?;
        if move_padding && self.config.signs == SignHandling::Fast {
            padding += p.retrieved;
        }
        Ok(padding)
    }
    fn pack_slice(
        &self,
        slice: usize,
        ps: &mut [Precinct],
        available: u32,
        w: &mut BitWriter<'_>,
        budgets: &mut [u32],
    ) -> Result<()> {
        let pi = &self.pi;
        let pe = &self.pe;
        let cfg = &self.config;
        let count = ps.len();
        let percent = if cfg.signs == SignHandling::Fast {
            20
        } else {
            10
        };
        if matches!(
            cfg.rate_control,
            RateControl::PerSlice | RateControl::PerSliceMaxRate
        ) {
            rc::slice(ps, pi, pe, cfg, available)?;
            if cfg.rate_control == RateControl::PerSliceMaxRate {
                let max = ps.iter().map(|p| p.total - p.padding).max().unwrap_or(0);
                let min = max / 4;
                let mut needed = 0;
                for p in ps.iter_mut() {
                    let size = p.total - p.padding;
                    if size < min {
                        p.total += min - size;
                        needed += min - size;
                    }
                }
                let take = needed.min(ps[count - 1].padding);
                ps[count - 1].padding -= take;
                ps[count - 1].total -= take;
                needed -= take;
                while needed != 0 {
                    for p in ps.iter_mut() {
                        if needed == 0 {
                            break;
                        }
                        p.total = p
                            .total
                            .checked_sub(1)
                            .ok_or_else(|| whereat::at!(Error::EncodeFrame))?;
                        needed -= 1;
                    }
                }
            }
            if ps[count - 1].padding > 0 {
                let add = (ps[0].total * percent / 100).min(ps[count - 1].padding);
                ps[count - 1].padding -= add;
                ps[count - 1].total -= add;
                ps[0].total += add;
                let left = ps[count - 1].padding;
                ps[count - 1].total -= left;
                ps[count - 1].padding = 0;
                for (i, p) in ps.iter_mut().enumerate() {
                    p.total += left / count as u32 + u32::from((i as u32) < left % count as u32);
                }
            }
            for (b, p) in budgets.iter_mut().zip(ps.iter()) {
                *b = p.total;
            }
        } else {
            for (b, value) in budgets
                .iter_mut()
                .zip(self.precinct_budgets(available, count))
            {
                *b = value;
            }
        }
        header::write_slice_header(w, slice as u16);
        let mut padding = 0;
        for i in 0..count {
            let (before, rest) = ps.split_at_mut(i);
            let p = &mut rest[0];
            let top = if cfg.vertical_prediction == VerticalPrediction::Disabled {
                None
            } else {
                before.last_mut()
            };
            let move_padding = cfg.rate_control != RateControl::PerPrecinct && i + 1 < count;
            padding = self.pack_precinct(w, p, top, budgets[i] + padding, move_padding)?;
        }
        Ok(())
    }
}
