//! Geometry-free encoder settings, per-operation jobs and retained execution.
use crate::{
    CpuProfile, EncodedFrame, EncoderSession, EncoderSessionConfig, Error, ImageLayout, ImageRef,
    PacketEncoder, QuantType, RateControl, SignHandling, VerticalPrediction,
};

/// Reusable JPEG XS coding settings, independent of image geometry and storage.
///
/// Clone settings to create independent jobs. Dimensions, sampling, precision and
/// strides belong to the [`crate::ImageRef`] passed to encode, not these settings.
/// Defaults select 4 bits per luma pixel, H5/V2 and 16-row slices.
///
/// ```
/// use jpegxs::{ColourFormat, EncoderConfig, ImageRef};
/// let plane = [128u8; 64 * 64];
/// let image = ImageRef::from_u8(64, 64, ColourFormat::Rgb, [
///     (&plane, 64), (&plane, 64), (&plane, 64), (&[], 0),
/// ])?;
/// let settings = EncoderConfig::new().with_threads(1);
/// let mut encoder = settings.job().encoder();
/// let mut output = jpegxs::EncodedFrame::default();
/// encoder.encode_into(image, &mut output)?;
/// assert!(!output.data.is_empty());
/// # Ok::<(), jpegxs::Error>(())
/// ```
#[must_use]
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct EncoderConfig {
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
    /// Apply reversible RGB colour decorrelation; requires RGB and the LowLatency profile.
    pub color_transform: bool,
    /// Encoder work scheduling. Zero vertical levels select LowLatency internally.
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
impl Default for EncoderConfig {
    fn default() -> Self {
        let c = EncoderSessionConfig::default();
        Self {
            bpp_numerator: 4,
            bpp_denominator: c.bpp_denominator,
            decom_v: c.decom_v,
            decom_h: c.decom_h,
            slice_height: c.slice_height,
            quantization: c.quantization,
            rate_control: c.rate_control,
            signs: c.signs,
            significance: c.significance,
            vertical_prediction: c.vertical_prediction,
            raw_mode_disabled: c.raw_mode_disabled,
            cap_compat: c.cap_compat,
            lossless: c.lossless,
            color_transform: c.color_transform,
            cpu_profile: c.cpu_profile,
            threads: c.threads,
            slice_packetization: c.slice_packetization,
            profile_override: c.profile_override,
            level_override: c.level_override,
        }
    }
}
impl EncoderConfig {
    /// Default reusable settings. No input dimensions or storage are required.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the target compressed bits per luma pixel, for example `4.0` or `2.5`.
    ///
    /// Rounded to the nearest millionth of a bit, then reduced to a u32 ratio.
    /// Nonpositive, nonfinite or unrepresentable targets are rejected during
    /// lossy encoding, as are targets that round to zero. Lossless ignores BPP.
    /// Use [`Self::with_target_bits_per_pixel_ratio`] for an exact rational rate.
    pub fn with_target_bits_per_pixel(self, bits_per_pixel: f64) -> Self {
        if !bits_per_pixel.is_finite() || bits_per_pixel <= 0.0 || bits_per_pixel > u32::MAX as f64
        {
            return self.with_target_bits_per_pixel_ratio(0, 1);
        }
        const SCALE: u64 = 1_000_000;
        let numerator = (bits_per_pixel * SCALE as f64 + 0.5) as u64;
        let (mut a, mut b) = (numerator, SCALE);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let numerator = numerator / a;
        let denominator = SCALE / a;
        self.with_target_bits_per_pixel_ratio(
            u32::try_from(numerator).unwrap_or(0),
            denominator as u32,
        )
    }

    /// Short alias for [`Self::with_target_bits_per_pixel`], with identical
    /// rounding and validation. For example, `with_bpp(4.0)` targets 4 bits/pixel.
    pub fn with_bpp(self, bits_per_pixel: f64) -> Self {
        self.with_target_bits_per_pixel(bits_per_pixel)
    }

    /// Set an exact rational target in compressed bits per luma pixel.
    /// For example, `(5, 2)` means 2.5 bits/pixel, without floating-point rounding.
    /// Both terms must be nonzero for lossy encoding; checked at execution.
    pub fn with_target_bits_per_pixel_ratio(mut self, numerator: u32, denominator: u32) -> Self {
        self.bpp_numerator = numerator;
        self.bpp_denominator = denominator;
        self
    }
    /// Select exact-sample lossless encoding. The BPP target is ignored.
    pub fn with_lossless(mut self, lossless: bool) -> Self {
        self.lossless = lossless;
        self
    }
    /// Set the worker budget. Zero selects available native parallelism.
    pub fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads;
        self
    }
    /// Select the native work schedule, without changing input geometry.
    pub fn with_cpu_profile(mut self, profile: CpuProfile) -> Self {
        self.cpu_profile = profile;
        self
    }
    /// Enable reversible decorrelation for planar RGB on the LowLatency schedule.
    pub fn with_color_transform(mut self, enabled: bool) -> Self {
        self.color_transform = enabled;
        self
    }
    /// Set horizontal and vertical wavelet levels. Validity depends on the input.
    pub fn with_decomposition(mut self, horizontal: u8, vertical: u8) -> Self {
        self.decom_h = horizontal;
        self.decom_v = vertical;
        self
    }
    /// Maximum rows per slice; smaller images use their actual height.
    pub fn with_slice_height(mut self, rows: u32) -> Self {
        self.slice_height = rows;
        self
    }
    /// Include header/slice ranges in completed output. Lossless mode rejects this.
    pub fn with_slice_packetization(mut self, enabled: bool) -> Self {
        self.slice_packetization = enabled;
        self
    }
    /// Set the coefficient quantizer.
    pub fn with_quantization(mut self, value: QuantType) -> Self {
        self.quantization = value;
        self
    }
    /// Set how the rate budget is distributed across precincts and slices.
    pub fn with_rate_control(mut self, value: RateControl) -> Self {
        self.rate_control = value;
        self
    }
    /// Select sign coding and rate estimation.
    pub fn with_signs(mut self, value: SignHandling) -> Self {
        self.signs = value;
        self
    }
    /// Enable significance-group coding.
    pub fn with_significance(mut self, value: bool) -> Self {
        self.significance = value;
        self
    }
    /// Set prediction of bit-plane counts across precincts.
    pub fn with_vertical_prediction(mut self, value: VerticalPrediction) -> Self {
        self.vertical_prediction = value;
        self
    }
    /// Disable raw packet fallback for decoder compatibility.
    pub fn with_raw_mode_disabled(mut self, value: bool) -> Self {
        self.raw_mode_disabled = value;
        self
    }
    /// Emit an empty CAP marker when no capability bit is needed.
    pub fn with_cap_compat(mut self, value: bool) -> Self {
        self.cap_compat = value;
        self
    }
    /// Set the PIH profile codeword; zero selects native derivation.
    pub fn with_profile_override(mut self, value: u16) -> Self {
        self.profile_override = value;
        self
    }
    /// Set the PIH level/sublevel codeword; 0xffff selects native derivation.
    pub fn with_level_override(mut self, value: u16) -> Self {
        self.level_override = value;
        self
    }
    /// Create an independent operation, consuming these settings.
    pub fn job(self) -> EncodeJob {
        EncodeJob { config: self }
    }

    /// Encode an image with a fresh job. Reuse an [`crate::Encoder`] for video.
    pub fn encode(self, image: ImageRef<'_>) -> Result<EncodedFrame, Error> {
        self.job().encode(image)
    }

    pub(crate) fn bind(&self, image: ImageRef<'_>) -> EncoderSessionConfig {
        let layout = image.layout();
        EncoderSessionConfig {
            width: layout.width,
            height: layout.height,
            bit_depth: layout.bit_depth,
            format: layout.format,
            msb_aligned: image.is_msb_aligned(),
            bpp_numerator: self.bpp_numerator,
            bpp_denominator: self.bpp_denominator,
            decom_v: self.decom_v,
            decom_h: self.decom_h,
            slice_height: self.slice_height,
            quantization: self.quantization,
            rate_control: self.rate_control,
            signs: self.signs,
            significance: self.significance,
            vertical_prediction: self.vertical_prediction,
            raw_mode_disabled: self.raw_mode_disabled,
            cap_compat: self.cap_compat,
            lossless: self.lossless,
            color_transform: self.color_transform,
            cpu_profile: self.cpu_profile,
            threads: self.threads,
            slice_packetization: self.slice_packetization,
            profile_override: self.profile_override,
            level_override: self.level_override,
        }
    }
}

/// Per-operation settings, created by [`crate::EncoderConfig::job`].
///
/// Owns the settings. Creating a job does not allocate image storage, create
/// worker threads or bind geometry. This native job does not yet implement the
/// zencodec metadata, resource-limit or Pulse contracts.
#[must_use]
#[derive(Clone, Debug)]
pub struct EncodeJob {
    config: EncoderConfig,
}
impl EncodeJob {
    /// Create a lazy executor. The first input binds geometry and allocates state.
    pub fn encoder(self) -> Encoder {
        Encoder::new(self.config)
    }
    /// Encode a single image, binding its dimensions and format here.
    pub fn encode(self, image: ImageRef<'_>) -> Result<EncodedFrame, Error> {
        self.encoder().encode(image)
    }
}

/// Lazy, reusable image executor.
///
/// Matching frames retain native transform storage and worker pools. A changed
/// shape/format/precision creates a new native session on admission. Input
/// validation and failed session construction leave the previous session intact.
/// Both complete frames and ordered packet output require a complete borrowed
/// input image; this is not incremental row-input encoding.
pub struct Encoder {
    config: EncoderConfig,
    session: Option<EncoderSession>,
}
impl Encoder {
    /// Create an executor without binding dimensions or allocating image storage.
    pub fn new(config: EncoderConfig) -> Self {
        Self {
            config,
            session: None,
        }
    }

    /// Geometry of the last admitted image, or `None` before the first image.
    pub fn layout(&self) -> Option<ImageLayout> {
        self.session.as_ref().map(EncoderSession::layout)
    }

    fn admit(&mut self, image: ImageRef<'_>) -> Result<&mut EncoderSession, Error> {
        let replace = self.session.as_ref().is_none_or(|s| {
            s.layout() != image.layout() || s.msb_aligned() != image.is_msb_aligned()
        });
        if replace {
            let session = EncoderSession::new(self.config.bind(image))?;
            self.session = Some(session);
        }
        // Admission above either installs a session or returns an error.
        self.session.as_mut().ok_or(Error::BadParameter)
    }
    /// Encode a complete borrowed image, including its geometry and strides.
    pub fn encode(&mut self, image: ImageRef<'_>) -> Result<EncodedFrame, Error> {
        self.admit(image)?.encode(image.planes())
    }
    /// Encode while reusing both output buffers. Every error clears their lengths.
    pub fn encode_into(
        &mut self,
        image: ImageRef<'_>,
        output: &mut EncodedFrame,
    ) -> Result<(), Error> {
        let result = self
            .admit(image)
            .and_then(|s| s.encode_into(image.planes(), output));
        if result.is_err() {
            output.data.clear();
            output.packets.clear();
        }
        result
    }
    /// Release ordered header/slice packets with caller-driven backpressure.
    /// The image and executor stay borrowed until this packet operation is dropped.
    pub fn packets<'a>(&'a mut self, image: ImageRef<'a>) -> Result<PacketEncoder<'a>, Error> {
        self.admit(image)?.packets(image.planes())
    }
}
