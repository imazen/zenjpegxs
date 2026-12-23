//! Geometry-free encoder settings, per-operation jobs and retained execution.
use crate::{
    BitsPerPixel, ColorTransform, CpuProfile, EncodedFrame, EncoderSession, EncoderSessionConfig,
    Error, FrameRate, ImageLayout, ImageRef, LevelSelection, OutputBudget, PacketEncoder,
    ProfileSelection, QuantType, RateControl, SignHandling, VerticalPrediction,
};
use whereat::ResultAtExt as _;
#[cfg(not(zenjpegxs_internal_tests))]
use zenpixels::{ImageView, stream::FrameInfo};

/// Reusable JPEG XS coding settings, independent of image geometry and storage.
///
/// Clone settings to create independent jobs. Dimensions, sampling, precision and
/// strides come from the input's zenpixels view.
/// Defaults select 4 bits per luma pixel, H5/V2 and 16-row slices.
///
/// ```
/// use jpeg_xs::EncoderConfig;
/// use jpeg_xs::zenpixels::{ImageView, PixelFormat, PixelView};
/// let bytes = [128u8; 64 * 64 * 3];
/// let format = PixelFormat::RGB8_SRGB;
/// let pixels = PixelView::new(&bytes, 64, 64, 64 * 3, &format).unwrap();
/// let image = ImageView::from_primary(pixels);
/// let settings = EncoderConfig::new().with_threads(1);
/// let mut encoder = settings.job().encoder()?;
/// let mut output = jpeg_xs::EncodedFrame::default();
/// encoder.encode_into(image, &mut output)?;
/// assert!(!output.data.is_empty());
/// # Ok::<(), jpeg_xs::At<jpeg_xs::Error>>(())
/// ```
#[must_use]
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct EncoderConfig {
    parameters: EncoderSessionConfig,
    budget: OutputBudget,
    rate_error: bool,
    profile: ProfileSelection,
    level: LevelSelection,
    #[cfg(test)]
    native_headers: bool,
}
impl Default for EncoderConfig {
    fn default() -> Self {
        Self {
            parameters: EncoderSessionConfig::default(),
            budget: OutputBudget::Automatic,
            rate_error: false,
            profile: ProfileSelection::Automatic,
            level: LevelSelection::Automatic,
            #[cfg(test)]
            native_headers: false,
        }
    }
}
impl EncoderConfig {
    /// Default reusable settings. No input dimensions or storage are required.
    pub fn new() -> Self {
        Self::default()
    }

    /// Selected output policy. Invalid numeric input is reported, not substituted.
    pub fn output_budget(&self) -> crate::error::Result<OutputBudget> {
        if self.rate_error {
            crate::error::located(Error::BadParameter)
        } else {
            Ok(self.budget)
        }
    }
    /// Replace the sole output-budget policy. The last rate setter wins.
    pub fn with_output_budget(mut self, budget: OutputBudget) -> Self {
        self.budget = budget;
        self.rate_error = false;
        self
    }
    /// Set fixed compressed bits/pixel, rounded to a millionth bit then frame bytes.
    /// This fills the resolved frame budget; it is not a maximum-size request.
    /// Invalid values fail before execution, even when lossless is requested.
    pub fn with_target_bits_per_pixel(mut self, value: f64) -> Self {
        match BitsPerPixel::from_f64(value) {
            Ok(rate) => {
                self.budget = OutputBudget::FixedBitsPerPixel(rate);
                self.rate_error = false;
            }
            Err(_) => self.rate_error = true,
        }
        self
    }
    /// Identical short alias for [`Self::with_target_bits_per_pixel`].
    pub fn with_bpp(self, bits_per_pixel: f64) -> Self {
        self.with_target_bits_per_pixel(bits_per_pixel)
    }
    /// Select an exact rational fixed rate. Both terms must be positive.
    pub fn with_target_bits_per_pixel_ratio(mut self, numerator: u32, denominator: u32) -> Self {
        match BitsPerPixel::from_ratio(numerator, denominator) {
            Ok(rate) => {
                self.budget = OutputBudget::FixedBitsPerPixel(rate);
                self.rate_error = false;
            }
            Err(_) => self.rate_error = true,
        }
        self
    }
    /// Select exactly this many complete codestream bytes, including headers.
    /// Zero and an insufficient header budget are errors, not rounded substitutes.
    pub fn with_fixed_frame_bytes(self, bytes: u32) -> Self {
        self.with_output_budget(OutputBudget::FixedFrameBytes(bytes))
    }
    /// Select actual-size output. Currently supported only for exact lossless.
    pub fn without_rate_target(self) -> Self {
        self.with_output_budget(OutputBudget::Unconstrained)
    }
    /// Require an automatically qualified, unrestricted, or named profile.
    pub fn with_profile(mut self, selection: ProfileSelection) -> Self {
        self.profile = selection;
        self
    }
    /// Select the picture-size/sample-rate level; named levels require job frame rate.
    pub fn with_level(mut self, selection: LevelSelection) -> Self {
        self.level = selection;
        self
    }
    /// Select a supported colour transform without relabelling the input samples.
    pub fn with_transform(mut self, transform: ColorTransform) -> Self {
        self.parameters.color_transform = match transform {
            ColorTransform::None => false,
            ColorTransform::ReversibleRgb => true,
        };
        self
    }
    /// Whether exact sample preservation is required.
    pub fn is_lossless(&self) -> bool {
        self.parameters.lossless
    }
    /// Require exact samples. Automatic budget becomes unconstrained; an explicit
    /// finite budget is preserved and currently refused as unsupported.
    pub fn with_lossless(mut self, lossless: bool) -> Self {
        self.parameters.lossless = lossless;
        self
    }
    /// Set the worker budget. Zero selects available native parallelism.
    pub fn with_threads(mut self, threads: usize) -> Self {
        self.parameters.threads = threads;
        self
    }
    /// Select the native work schedule, without changing input geometry.
    pub fn with_cpu_profile(mut self, profile: CpuProfile) -> Self {
        self.parameters.cpu_profile = profile;
        self
    }
    /// Enable reversible decorrelation for planar RGB on the LowLatency schedule.
    pub fn with_color_transform(mut self, enabled: bool) -> Self {
        self.parameters.color_transform = enabled;
        self
    }
    /// Set horizontal and vertical wavelet levels. Validity depends on the input.
    pub fn with_decomposition(mut self, horizontal: u8, vertical: u8) -> Self {
        self.parameters.decom_h = horizontal;
        self.parameters.decom_v = vertical;
        self
    }
    /// Maximum rows per slice; smaller images use their actual height.
    pub fn with_slice_height(mut self, rows: u32) -> Self {
        self.parameters.slice_height = rows;
        self
    }
    /// Include header/slice ranges in completed output. Lossless mode rejects this.
    pub fn with_slice_packetization(mut self, enabled: bool) -> Self {
        self.parameters.slice_packetization = enabled;
        self
    }
    /// Set the coefficient quantizer.
    pub fn with_quantization(mut self, value: QuantType) -> Self {
        self.parameters.quantization = value;
        self
    }
    /// Set how the rate budget is distributed across precincts and slices.
    pub fn with_rate_control(mut self, value: RateControl) -> Self {
        self.parameters.rate_control = value;
        self
    }
    /// Select sign coding and rate estimation.
    pub fn with_signs(mut self, value: SignHandling) -> Self {
        self.parameters.signs = value;
        self
    }
    /// Enable significance-group coding.
    pub fn with_significance(mut self, value: bool) -> Self {
        self.parameters.significance = value;
        self
    }
    /// Set prediction of bit-plane counts across precincts.
    pub fn with_vertical_prediction(mut self, value: VerticalPrediction) -> Self {
        self.parameters.vertical_prediction = value;
        self
    }
    /// Disable raw packet fallback for decoder compatibility.
    pub fn with_raw_mode_disabled(mut self, value: bool) -> Self {
        self.parameters.raw_mode_disabled = value;
        self
    }
    /// Emit an empty CAP marker when no capability bit is needed.
    pub fn with_cap_compat(mut self, value: bool) -> Self {
        self.parameters.cap_compat = value;
        self
    }
    /// Create an independent operation, consuming these settings.
    pub fn job(self) -> EncodeJob {
        EncodeJob {
            config: self,
            frame_rate: None,
        }
    }

    /// Encode one frame and return its external sample interpretation.
    ///
    /// Persist the frame context alongside the elementary stream to retain color,
    /// HDR metadata and provenance. Use a retained [`crate::Encoder`] for video.
    #[cfg(not(zenjpegxs_internal_tests))]
    pub fn encode(
        self,
        image: ImageView<'_>,
    ) -> crate::error::Result<(EncodedFrame, FrameInfo<'static>)> {
        self.job().encode(image).at()
    }

    #[cfg(any(test, feature = "zencodec"))]
    pub(crate) fn encode_image(self, image: ImageRef<'_>) -> crate::error::Result<EncodedFrame> {
        self.job().encoder().at()?.encode_image(image).at()
    }

    fn validate(&self) -> crate::error::Result<()> {
        let budget = self.output_budget()?;
        if self.parameters.decom_v > 2
            || self.parameters.decom_h == 0
            || self.parameters.decom_h > 5
            || self.parameters.decom_h < self.parameters.decom_v
            || self.parameters.slice_height == 0
            || matches!(budget, OutputBudget::FixedFrameBytes(0))
        {
            return crate::error::located(Error::BadParameter);
        }
        match (self.parameters.lossless, budget) {
            (true, OutputBudget::FixedBitsPerPixel(_) | OutputBudget::FixedFrameBytes(_)) => {
                crate::error::located(Error::UnsupportedConfiguration(
                    "exact lossless with an explicit fixed budget is not implemented",
                ))
            }
            (false, OutputBudget::Unconstrained) => {
                crate::error::located(Error::UnsupportedConfiguration(
                    "unconstrained lossy coding is not implemented; select a fixed budget or exact lossless",
                ))
            }
            _ => Ok(()),
        }
    }
    pub(crate) fn bind(&self, image: ImageRef<'_>) -> crate::error::Result<EncoderSessionConfig> {
        self.validate()?;
        let layout = image.layout();
        let mut config = self.parameters.clone();
        config.width = layout.width;
        config.height = layout.height;
        config.bit_depth = layout.bit_depth;
        config.format = layout.format;
        config.msb_aligned = image.session_msb_alignment(config.lossless);
        let rate = match self.budget {
            OutputBudget::Automatic if !config.lossless => Some(BitsPerPixel::from_ratio(4, 1)?),
            OutputBudget::FixedBitsPerPixel(r) => Some(r),
            _ => None,
        };
        if let Some(r) = rate {
            (config.bpp_numerator, config.bpp_denominator) = r.ratio();
        }
        Ok(config)
    }
    fn frame_bytes(&self, config: &EncoderSessionConfig) -> crate::error::Result<Option<u32>> {
        if config.lossless {
            return Ok(None);
        }
        match self.budget {
            OutputBudget::Automatic => BitsPerPixel::from_ratio(4, 1)?
                .bytes(config.width, config.height)
                .map(Some),
            OutputBudget::FixedBitsPerPixel(r) => r.bytes(config.width, config.height).map(Some),
            OutputBudget::FixedFrameBytes(n) => Ok(Some(n)),
            OutputBudget::Unconstrained => crate::error::located(Error::UnsupportedConfiguration(
                "unconstrained lossy coding is not implemented",
            )),
        }
    }
    #[cfg(test)]
    pub(crate) fn native_headers(mut self) -> Self {
        self.native_headers = true;
        self
    }
    #[cfg(test)]
    pub(crate) fn from_native_for_test(config: EncoderSessionConfig) -> Self {
        let mut result = Self::new().native_headers();
        result.budget = if config.lossless {
            OutputBudget::Automatic
        } else {
            OutputBudget::FixedBitsPerPixel(
                BitsPerPixel::from_ratio(config.bpp_numerator, config.bpp_denominator).unwrap(),
            )
        };
        result.parameters = config;
        result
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
    frame_rate: Option<FrameRate>,
}
impl EncodeJob {
    /// Create a lazy executor. The first input binds geometry and allocates state.
    pub fn encoder(self) -> crate::error::Result<Encoder> {
        self.config.validate().at()?;
        Ok(Encoder {
            config: self.config,
            session: None,
            frame_rate: self.frame_rate,
        })
    }
    /// Declare the sample/field rate for checked level selection. Does not pace I/O.
    pub fn with_frame_rate(mut self, frame_rate: FrameRate) -> Self {
        self.frame_rate = Some(frame_rate);
        self
    }
    /// Encode a single image and return its external sample interpretation.
    #[cfg(not(zenjpegxs_internal_tests))]
    pub fn encode(
        self,
        image: ImageView<'_>,
    ) -> crate::error::Result<(EncodedFrame, FrameInfo<'static>)> {
        self.encoder().at()?.encode(image).at()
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
    frame_rate: Option<FrameRate>,
}
impl Encoder {
    /// Validate static policies and create an executor without binding dimensions or image storage.
    pub fn new(config: EncoderConfig) -> crate::error::Result<Self> {
        config.job().encoder().at()
    }

    /// Geometry of the last admitted image, or `None` before the first image.
    pub fn layout(&self) -> Option<ImageLayout> {
        self.session.as_ref().map(EncoderSession::layout)
    }

    fn admit(&mut self, image: ImageRef<'_>) -> crate::error::Result<&mut EncoderSession> {
        let replace = self.session.as_ref().is_none_or(|s| {
            s.layout() != image.layout()
                || s.msb_aligned() != image.session_msb_alignment(self.config.is_lossless())
        });
        if replace {
            let config = self.config.bind(image)?;
            let bytes = self.config.frame_bytes(&config)?;
            let declarations = Some((
                self.config.profile.resolve(&config)?,
                self.config.level.resolve(&config, self.frame_rate, bytes)?,
            ));
            #[cfg(test)]
            let declarations = if self.config.native_headers {
                None
            } else {
                declarations
            };
            let session = EncoderSession::new_resolved(config, bytes, declarations)?;
            self.session = Some(session);
        }
        // Admission above either installs a session or returns an error.
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| whereat::at!(Error::BadParameter))?;
        session.set_input_storage(image.typed_msb_shift(), image.interleaved_channels());
        Ok(session)
    }
    /// Encode a complete borrowed image and return its external sample interpretation.
    #[cfg(not(zenjpegxs_internal_tests))]
    pub fn encode(
        &mut self,
        image: ImageView<'_>,
    ) -> crate::error::Result<(EncodedFrame, FrameInfo<'static>)> {
        let (image, context) = ImageRef::prepare(image)?;
        Ok((self.encode_image(image)?, context))
    }

    pub(crate) fn encode_image(
        &mut self,
        image: ImageRef<'_>,
    ) -> crate::error::Result<EncodedFrame> {
        self.admit(image).at()?.encode(image.planes()).at()
    }

    /// Encode while reusing both output buffers. Every error clears their lengths.
    /// Returns the external sample interpretation for this frame.
    #[cfg(not(zenjpegxs_internal_tests))]
    pub fn encode_into(
        &mut self,
        image: ImageView<'_>,
        output: &mut EncodedFrame,
    ) -> crate::error::Result<FrameInfo<'static>> {
        let result = ImageRef::prepare(image).and_then(|(image, context)| {
            self.encode_image_into(image, output)?;
            Ok(context)
        });
        if result.is_err() {
            output.data.clear();
            output.packets.clear();
        }
        result
    }

    pub(crate) fn encode_image_into(
        &mut self,
        image: ImageRef<'_>,
        output: &mut EncodedFrame,
    ) -> crate::error::Result<()> {
        let result = self
            .admit(image)
            .at()
            .and_then(|s| s.encode_into(image.planes(), output).at());
        if result.is_err() {
            output.data.clear();
            output.packets.clear();
        }
        result
    }
    /// Release ordered header/slice packets with caller-driven backpressure.
    /// Returns the external sample interpretation for the packetized frame.
    #[cfg(not(zenjpegxs_internal_tests))]
    pub fn packets<'a>(
        &'a mut self,
        image: ImageView<'a>,
    ) -> crate::error::Result<(PacketEncoder<'a>, FrameInfo<'static>)> {
        let (image, context) = ImageRef::prepare(image)?;
        Ok((self.image_packets(image)?, context))
    }

    pub(crate) fn image_packets<'a>(
        &'a mut self,
        image: ImageRef<'a>,
    ) -> crate::error::Result<PacketEncoder<'a>> {
        self.admit(image).at()?.packets(image.planes()).at()
    }

    /// Encode a V210 buffer whose stride counts bytes, including any row padding.
    pub fn encode_v210(
        &mut self,
        width: u32,
        height: u32,
        data: &[u8],
        stride: usize,
    ) -> crate::error::Result<EncodedFrame> {
        self.encode_image(ImageRef::from_v210(width, height, data, stride)?)
    }

    /// Release ordered packets from a V210 buffer whose stride counts bytes.
    pub fn packets_v210<'a>(
        &'a mut self,
        width: u32,
        height: u32,
        data: &'a [u8],
        stride: usize,
    ) -> crate::error::Result<PacketEncoder<'a>> {
        self.image_packets(ImageRef::from_v210(width, height, data, stride)?)
    }
}
