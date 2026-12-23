//! Shared image jobs. Raw codestreams carry no transfer function, primaries,
//! ICC, EXIF or XMP. Decoding leaves color unknown unless the caller supplies
//! container/source facts with [`crate::codec::DecoderConfig::with_source_color`].
//! The shared image route supports 8-bit RGB/RGBA; native planes retain their
//! broader precision/sampling support. Image encoding requires a complete frame.
use alloc::{borrow::Cow, boxed::Box, vec::Vec};
use whereat::{At, ErrorAtExt as _};
use zencodec::advanced::{ImageFormatDefinition, Unsupported};
use zencodec::decode::{
    BatchMeta, DecodeCapabilities, DecodeOutput, OutputInfo, RowMetadata, SourceColor,
    StripDimensions,
};
use zencodec::encode::{EncodeCapabilities, EncodeOutput, Fidelity};
use zencodec::enough::Stop;
use zencodec::errors::{InternalKind, RequestError, ResourceError};
use zencodec::{
    CodecError, ErrorCategory, ImageFormat, ImageInfo, Metadata, ResourceLimits, SharedPulse,
    UnsupportedOperation,
};
use zenpixels::{
    AlphaMode, IccColorSpace, PixelBuf, PixelFormat, PixelView, PlanarView, PlaneFormat, PlaneRole,
    PlaneView, SampleLayout, SampleType, SignalRange,
};

/// Raw JPEG XS codestream registration (containers register separately).
pub static FORMAT: ImageFormatDefinition = ImageFormatDefinition::new(
    "jpegxs",
    None,
    "JPEG XS",
    "jxsc",
    &["jxsc", "jxs"],
    "image/jxsc",
    &["image/jxsc"],
    true,
    false,
    true,
    true,
    2,
    |b| b.starts_with(&[0xff, 0x10]),
);
const FORMAT_ID: ImageFormat = ImageFormat::Custom(&FORMAT);
const RAW_RGB8: PixelFormat = zencodec::helpers::codec_spec(SampleLayout::RGB8);
const RAW_RGBA8: PixelFormat = zencodec::helpers::codec_spec(SampleLayout::RGBA8);
static FORMATS: [PixelFormat; 4] = [
    PixelFormat::RGB8_SRGB,
    PixelFormat::RGBA8_SRGB,
    RAW_RGB8,
    RAW_RGBA8,
];
static ENCODE_CAPS: EncodeCapabilities = EncodeCapabilities::new()
    .with_lossless(true)
    .with_lossy(true)
    .with_native_alpha(true)
    .with_stop(true)
    .with_enforces_max_pixels(true);
static DECODE_CAPS: DecodeCapabilities = DecodeCapabilities::new()
    .with_cheap_probe(true)
    .with_incremental(true)
    .with_native_alpha(true)
    .with_stop(true)
    .with_enforces_max_pixels(true)
    .with_enforces_max_input_bytes(true);

/// Convert an already-located native error without discarding its trace.
pub(crate) fn native_at_error(e: At<crate::Error>) -> At<CodecError> {
    CodecError::of(e).at()
}

/// Locate and convert a native error escaping through the shared adapter.
#[track_caller]
pub(crate) fn native_error(e: crate::Error) -> At<CodecError> {
    native_at_error(whereat::at!(e))
}
fn unsupported(op: UnsupportedOperation) -> At<CodecError> {
    CodecError::from_parts(
        Some("jpegxs"),
        ErrorCategory::Request(RequestError::Unsupported(op)),
        Box::new(op),
    )
    .start_at()
}
fn invalid() -> At<CodecError> {
    native_error(crate::Error::BadParameter)
}
fn limit(e: zencodec::LimitExceeded) -> At<CodecError> {
    CodecError::from_parts(
        Some("jpegxs"),
        ErrorCategory::Resource(ResourceError::Limits(e.kind())),
        Box::new(e),
    )
    .start_at()
}
fn zeroes(n: usize) -> Result<Vec<u8>, At<CodecError>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n)
        .map_err(|_| native_error(crate::Error::OutOfMemory))?;
    v.resize(n, 0);
    Ok(v)
}
#[derive(Clone, Default)]
struct Control {
    pulse: Option<SharedPulse>,
    limits: ResourceLimits,
}
impl Control {
    fn check(&self) -> Result<(), At<CodecError>> {
        if let Some(p) = &self.pulse {
            p.check().map_err(|r| {
                CodecError::new(Some("jpegxs"), ErrorCategory::Stopped(r)).start_at()
            })?;
        }
        Ok(())
    }
    fn dimensions(&self, w: u32, h: u32) -> Result<(), At<CodecError>> {
        self.check()?;
        if !(4..=65535).contains(&w) || !(1..=65535).contains(&h) {
            return Err(invalid());
        }
        self.limits.check_dimensions(w, h).map_err(limit)?;
        self.limits.check_frames(1).map_err(limit)?;
        self.limits
            .check_total_pixels(u64::from(w) * u64::from(h))
            .map_err(limit)?;
        // A backend scratch accounting model is not yet qualified. Refuse a cap
        // instead of accepting it without enforcement.
        if self.limits.max_memory_bytes.is_some() {
            return Err(native_error(crate::Error::UnsupportedConfiguration(
                "shared JPEG XS memory accounting is not qualified; omit max_memory_bytes and bound image dimensions instead",
            )));
        }
        Ok(())
    }
}

/// Per-operation shared encoder controls. Construct through the shared trait.
pub struct EncodeJob {
    config: crate::EncoderConfig,
    control: Control,
    metadata: Metadata,
    required_metadata: Option<Metadata>,
    orientation: zencodec::encode::EncodeOrientation,
    orientation_explicit: bool,
}
/// One shared image encode, with limits and cancellation retained from its job.
pub struct Encoder {
    job: EncodeJob,
}
impl zencodec::encode::EncoderConfig for crate::EncoderConfig {
    type Error = At<CodecError>;
    type Job = EncodeJob;
    fn format() -> ImageFormat {
        FORMAT_ID
    }
    fn supported_pixel_formats() -> &'static [PixelFormat] {
        &FORMATS
    }
    fn capabilities() -> &'static EncodeCapabilities {
        &ENCODE_CAPS
    }
    fn with_fidelity(self, fidelity: Fidelity) -> Self {
        crate::EncoderConfig::with_lossless(self, matches!(fidelity, Fidelity::Lossless))
    }
    fn resolved_target_fidelity(&self) -> Option<Fidelity> {
        if crate::EncoderConfig::is_lossless(self) {
            Some(Fidelity::Lossless)
        } else {
            None
        }
    }
    fn job(self) -> EncodeJob {
        EncodeJob {
            config: self,
            control: Control::default(),
            metadata: Metadata::none(),
            required_metadata: None,
            orientation: zencodec::encode::EncodeOrientation::Bake,
            orientation_explicit: false,
        }
    }
}
impl zencodec::encode::EncodeJob for EncodeJob {
    type Error = At<CodecError>;
    type Enc = Encoder;
    type RowEnc = Unsupported<At<CodecError>>;
    type AnimationFrameEnc = Unsupported<At<CodecError>>;
    fn with_pulse(mut self, p: SharedPulse) -> Self {
        self.control.pulse = Some(p);
        self
    }
    fn with_limits(mut self, l: ResourceLimits) -> Self {
        self.control.limits = l;
        self
    }
    fn with_unfiltered_metadata(mut self, m: Metadata) -> Self {
        self.metadata = m;
        self
    }
    fn try_set_orientation_mode(
        &mut self,
        mode: zencodec::encode::EncodeOrientation,
    ) -> Result<(), UnsupportedOperation> {
        match mode {
            zencodec::encode::EncodeOrientation::Bake => {}
            zencodec::encode::EncodeOrientation::PreserveStored
                if self.metadata.orientation.is_identity() => {}
            _ => return Err(UnsupportedOperation::EncodeOrientation),
        }
        self.orientation = mode;
        self.orientation_explicit = true;
        Ok(())
    }
    fn try_set_metadata_policy(
        &mut self,
        meta: Metadata,
        policy: zencodec::MetadataPolicy,
    ) -> Result<(), zencodec::decode::BoxedError> {
        let filtered = zenmeta::metadata::filter(&meta, &policy);
        // The codestream carries no metadata. A checked retention request may
        // clear all metadata, but cannot promise an absent carrier. Baking an
        // orientation is authorized separately through the orientation mode.
        let mut retained = filtered.clone();
        if self.orientation_explicit
            && matches!(self.orientation, zencodec::encode::EncodeOrientation::Bake)
        {
            retained.orientation = zencodec::Orientation::Identity;
        }
        if retained != Metadata::none() {
            return Err(Box::new(UnsupportedOperation::MetadataRetention));
        }
        self.metadata = filtered.clone();
        self.required_metadata = Some(filtered);
        Ok(())
    }
    fn plan_encode(
        &self,
        declaration: &zencodec::encode::EncodeDeclaration,
    ) -> Result<zencodec::encode::EncodePlan, zencodec::decode::BoxedError> {
        self.validate()?;
        let (width, height) = self
            .metadata
            .orientation
            .output_dimensions(declaration.width, declaration.height);
        self.control.dimensions(width, height)?;
        let layout = declaration.pixel_format.layout();
        let alpha = declaration.pixel_format.color().alpha();
        if !((layout == SampleLayout::RGB8 && alpha == AlphaMode::None)
            || (layout == SampleLayout::RGBA8 && alpha == AlphaMode::Straight))
        {
            return Err(Box::new(unsupported(UnsupportedOperation::PixelFormat)));
        }
        if declaration.exact_depth.is_some() {
            return Err(Box::new(unsupported(UnsupportedOperation::PixelFormat)));
        }
        let mut plan = zencodec::encode::EncodePlan::whole_raster()
            .with_carriers(zencodec::encode::ColorCarriers::default());
        plan.orientation = Some(zencodec::encode::OrientationPlan::baked(
            self.metadata.orientation,
        ));
        Ok(plan)
    }
    fn encoder(self) -> Result<Encoder, At<CodecError>> {
        self.validate()?;
        self.control.check()?;
        self.config
            .clone()
            .job()
            .encoder()
            .map_err(native_at_error)?;
        Ok(Encoder { job: self })
    }
    fn row_encoder(
        self,
        _declaration: &zencodec::encode::EncodeDeclaration,
    ) -> Result<Self::RowEnc, At<CodecError>> {
        Err(unsupported(UnsupportedOperation::RowLevelEncode))
    }
    fn animation_frame_encoder(self) -> Result<Self::AnimationFrameEnc, At<CodecError>> {
        Err(unsupported(UnsupportedOperation::AnimationEncode))
    }
}
impl EncodeJob {
    fn validate(&self) -> Result<(), At<CodecError>> {
        if self
            .required_metadata
            .as_ref()
            .is_some_and(|m| m != &self.metadata)
        {
            return Err(unsupported(UnsupportedOperation::MetadataRetention));
        }
        if matches!(
            self.orientation,
            zencodec::encode::EncodeOrientation::PreserveStored
        ) && !self.metadata.orientation.is_identity()
        {
            return Err(unsupported(UnsupportedOperation::EncodeOrientation));
        }
        Ok(())
    }
}
impl crate::EncoderConfig {
    /// Start a shared image job carrying metadata, Pulse and resource limits.
    /// The native [`crate::EncoderConfig::job`] remains allocation-free and
    /// accepts codec-native planar images independently of this feature.
    pub fn shared_job(self) -> EncodeJob {
        zencodec::encode::EncoderConfig::job(self)
    }
}
impl zencodec::encode::Encoder for Encoder {
    type Error = At<CodecError>;
    fn reject(op: UnsupportedOperation) -> At<CodecError> {
        unsupported(op)
    }
    fn encode(self, pixels: PixelView<'_>) -> Result<EncodeOutput, At<CodecError>> {
        encode_pixels(self.job, pixels)
    }
}
fn encode_pixels(job: EncodeJob, p: PixelView<'_>) -> Result<EncodeOutput, At<CodecError>> {
    let layout = p.format().layout();
    let alpha = p.format().color().alpha();
    let channels = if layout == SampleLayout::RGB8 && alpha == AlphaMode::None {
        3
    } else if layout == SampleLayout::RGBA8 && alpha == AlphaMode::Straight {
        4
    } else {
        return Err(unsupported(UnsupportedOperation::PixelFormat));
    };
    let orientation = job.metadata.orientation;
    let (w, h) = orientation.output_dimensions(p.width(), p.height());
    job.control.dimensions(w, h)?;
    let n = (w as usize).checked_mul(h as usize).ok_or_else(invalid)?;
    let mut planes = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for plane in planes.iter_mut().take(channels) {
        *plane = zeroes(n)?;
    }
    for y in 0..p.height() {
        job.control.check()?;
        let row = p.row(y);
        for x in 0..p.width() {
            let (dx, dy) = orientation.map_pixel_coordinates((x, y), (p.width(), p.height()));
            let at = dy as usize * w as usize + dx as usize;
            for c in 0..channels {
                planes[c][at] = row[x as usize * channels + c];
            }
        }
    }
    let make_view = |c: usize, role| {
        PlaneView::from_samples(&planes[c], w, h, PlaneFormat::new(role, SampleType::U8))
            .map_err(crate::pixels::pixel_error)
            .map_err(native_at_error)
    };
    let red = make_view(0, PlaneRole::R)?;
    let mut views = [
        red,
        make_view(1, PlaneRole::G)?,
        make_view(2, PlaneRole::B)?,
        red,
    ];
    if channels == 4 {
        views[3] = make_view(3, PlaneRole::Alpha)?;
    }
    let planar = PlanarView::new(w, h, &views[..channels])
        .map_err(crate::pixels::pixel_error)
        .map_err(native_at_error)?;
    let image = crate::ImageRef::from_planar(&planar).map_err(native_at_error)?;
    let mut config = job.config;
    if !job.control.limits.threading.is_parallel() {
        config = config.with_threads(1);
    }
    // Preserve the selected transform. With no RCT, component roles must be
    // supplied externally to the decoder; colorimetry is always external.
    let out = config.encode(image).map_err(native_at_error)?;
    job.control.check()?;
    job.control
        .limits
        .check_output_size(out.data.len() as u64)
        .map_err(limit)?;
    Ok(EncodeOutput::new(out.data, FORMAT_ID))
}

/// Shared-image decoder settings. Default color is unknown, as in the codestream.
#[derive(Clone, Default)]
pub struct DecoderConfig {
    native: crate::DecoderConfig,
    source: SourceColor,
    rgb_components: bool,
}
impl DecoderConfig {
    /// Supply native scheduling/resolution settings.
    pub fn new(native: crate::DecoderConfig) -> Self {
        Self {
            native,
            source: SourceColor::default(),
            rgb_components: false,
        }
    }
    /// Declare that untransformed full-resolution components are ordered R/G/B[/A].
    /// This assertion must come from the container or application; it is not
    /// inferred from a preference list or from three/four-component sampling.
    pub fn with_rgb_components(mut self) -> Self {
        self.rgb_components = true;
        self
    }
    /// Attach externally established container/source color facts without conversion.
    pub fn with_source_color(mut self, source: SourceColor) -> Self {
        self.source = source;
        self
    }
}
/// Per-image shared decode controls.
#[derive(Clone)]
pub struct DecodeJob {
    config: DecoderConfig,
    control: Control,
}
/// Deferred shared decode; admission happens before native frame allocation.
pub struct Decoder<'a> {
    job: DecodeJob,
    data: Cow<'a, [u8]>,
    info: ImageInfo,
    desc: PixelFormat,
}
impl zencodec::decode::DecoderConfig for DecoderConfig {
    type Error = At<CodecError>;
    type Job<'a> = DecodeJob;
    fn formats() -> &'static [ImageFormat] {
        &[FORMAT_ID]
    }
    fn supported_pixel_formats() -> &'static [PixelFormat] {
        &FORMATS
    }
    fn capabilities() -> &'static DecodeCapabilities {
        &DECODE_CAPS
    }
    fn job<'a>(self) -> Self::Job<'a> {
        DecodeJob {
            config: self,
            control: Control::default(),
        }
    }
}
impl DecodeJob {
    fn admission(&self, data: &[u8]) -> Result<(ImageInfo, PixelFormat), At<CodecError>> {
        self.control.check()?;
        self.control
            .limits
            .check_input_size(data.len() as u64)
            .map_err(limit)?;
        if data.is_empty() {
            return Err(native_error(crate::Error::BitstreamTooShort));
        }
        let f =
            crate::probe_frame(data, true, self.config.native.proxy).map_err(native_at_error)?;
        let l = f
            .layout
            .ok_or_else(|| unsupported(UnsupportedOperation::PixelFormat))?;
        self.control.dimensions(l.width, l.height)?;
        if l.bit_depth != 8
            || !(matches!(
                l.format,
                crate::ColourFormat::Rgb | crate::ColourFormat::Rgba
            ) || self.config.rgb_components
                && matches!(
                    l.format,
                    crate::ColourFormat::Yuv444 | crate::ColourFormat::FourComponents
                ))
        {
            return Err(unsupported(UnsupportedOperation::PixelFormat));
        }
        let source = &self.config.source;
        if source
            .icc_profile
            .as_deref()
            .is_some_and(|icc| IccColorSpace::from_icc(icc) != Some(IccColorSpace::Rgb))
            || source.icc_profile.is_none()
                && source
                    .cicp
                    .is_some_and(|c| !matches!(c.matrix_coefficients, 0 | 2))
        {
            return Err(CodecError::new(
                Some("jpegxs"),
                ErrorCategory::Request(RequestError::CmsRequired),
            )
            .start_at());
        }
        let raw = if l.plane_count == 4 {
            RAW_RGBA8
        } else {
            RAW_RGB8
        };
        let mut info = ImageInfo::new(l.width, l.height, FORMAT_ID)
            .with_alpha(l.plane_count == 4)
            .with_bit_depth(8)
            .with_channel_count(l.plane_count)
            .with_source_color(self.config.source.clone());
        // The raw format has no default transfer/primaries. Only explicit source
        // facts authorize a color label; the helper assumes sRGB otherwise.
        let mut desc = if source.cicp.is_some() || source.icc_profile.is_some() {
            zencodec::helpers::pixel_format_for_decoded_pixels(raw.layout(), source, None).map_err(
                |_| {
                    CodecError::new(
                        Some("jpegxs"),
                        ErrorCategory::Request(RequestError::CmsRequired),
                    )
                    .start_at()
                },
            )?
        } else {
            raw
        };
        if source.icc_profile.is_none() && source.cicp.is_some_and(|c| !c.full_range) {
            desc = desc
                .with_range(SignalRange::Narrow)
                .map_err(|_| invalid())?;
        }
        info.source_color.bit_depth = Some(8);
        info.source_color.channel_count = Some(l.plane_count);
        Ok((info, desc))
    }
}
impl<'a> zencodec::decode::DecodeJob<'a> for DecodeJob {
    type Error = At<CodecError>;
    type Dec = Decoder<'a>;
    type StreamDec = Unsupported<At<CodecError>>;
    type AnimationFrameDec = Unsupported<At<CodecError>>;
    fn with_pulse(mut self, p: SharedPulse) -> Self {
        self.control.pulse = Some(p);
        self
    }
    fn with_limits(mut self, l: ResourceLimits) -> Self {
        self.control.limits = l;
        self
    }
    fn probe(&self, data: &[u8]) -> Result<ImageInfo, At<CodecError>> {
        self.admission(data).map(|v| v.0)
    }
    fn output_info(&self, data: &[u8]) -> Result<OutputInfo, At<CodecError>> {
        let (i, d) = self.admission(data)?;
        Ok(OutputInfo::full_decode(i.width, i.height, d))
    }
    fn wrap_sink_error(e: zencodec::decode::SinkError) -> At<CodecError> {
        CodecError::from_parts(
            Some("jpegxs"),
            ErrorCategory::Internal(InternalKind::Dependency),
            e,
        )
        .start_at()
    }
    fn decoder(
        self,
        data: Cow<'a, [u8]>,
        _preferred: &[PixelFormat],
    ) -> Result<Decoder<'a>, At<CodecError>> {
        let (info, desc) = self.admission(&data)?;
        Ok(Decoder {
            job: self,
            data,
            info,
            desc,
        })
    }
    fn push_decoder(
        self,
        data: Cow<'a, [u8]>,
        sink: &mut dyn zencodec::decode::DecodeRowSink,
        preferred: &[PixelFormat],
    ) -> Result<OutputInfo, At<CodecError>> {
        use zencodec::decode::Decode;
        let control = self.control.clone();
        let output = self.decoder(data, preferred)?.decode()?;
        let pixels = output.pixels();
        let width = pixels.width();
        let height = pixels.height();
        let fmt = pixels.format().clone();
        let meta = RowMetadata::from_view(&pixels);
        control.check()?;
        sink.begin(width, height, fmt.clone())
            .map_err(Self::wrap_sink_error)?;
        control.check()?;
        let mut at = 0;
        while at < height {
            control.check()?;
            let rows = sink.max_buffer_rows().get().min(height - at);
            let mut dst = sink
                .provide_buffer_with_metadata(
                    BatchMeta::final_rows(at),
                    StripDimensions::new(width, rows),
                    &fmt,
                    &meta,
                )
                .map_err(Self::wrap_sink_error)?;
            if dst.width() != width || dst.height() != rows || dst.format() != &fmt {
                return Err(invalid());
            }
            control.check()?;
            for y in 0..rows {
                dst.row_mut(y).copy_from_slice(pixels.row(at + y));
            }
            at += rows;
        }
        control.check()?;
        sink.finish().map_err(Self::wrap_sink_error)?;
        control.check()?;
        Ok(OutputInfo::full_decode(width, height, fmt))
    }
    fn dyn_controlled_decoder(
        self,
        _preferred: &[PixelFormat],
        storage: zencodec::storage::StorageBudget,
    ) -> Result<Box<zencodec::decode::DynControlledDecoder>, zencodec::decode::BoxedError> {
        self.control.check()?;
        Ok(zencodec::decode::erase_controlled(
            incremental::Incremental::controlled(self, storage),
        ))
    }
    fn dyn_incremental_decoder(
        self,
        _preferred: &[PixelFormat],
    ) -> Result<Box<zencodec::decode::DynIncrementalDecoder>, zencodec::decode::BoxedError> {
        self.control.check()?;
        Ok(zencodec::decode::erase_incremental(
            incremental::Incremental::new(self),
        ))
    }
    fn streaming_decoder(
        self,
        _data: Cow<'a, [u8]>,
        _preferred: &[PixelFormat],
    ) -> Result<Self::StreamDec, At<CodecError>> {
        Err(unsupported(UnsupportedOperation::RowLevelDecode))
    }
    fn animation_frame_decoder(
        self,
        _data: Cow<'a, [u8]>,
        _preferred: &[PixelFormat],
    ) -> Result<Self::AnimationFrameDec, At<CodecError>> {
        Err(unsupported(UnsupportedOperation::AnimationDecode))
    }
}
impl zencodec::decode::Decode for Decoder<'_> {
    type Error = At<CodecError>;
    fn prepare_output(&mut self) -> Result<Option<PixelFormat>, At<CodecError>> {
        self.job.control.check()?;
        Ok(Some(self.desc.clone()))
    }
    fn decode(self) -> Result<DecodeOutput, At<CodecError>> {
        self.job.control.check()?;
        let mut config = self.job.config.native;
        if !self.job.control.limits.threading.is_parallel() {
            config.threads = 1;
        }
        let mut decoder = crate::Decoder::new(&self.data, config).map_err(native_at_error)?;
        let l = decoder.layout();
        let n = (l.width as usize)
            .checked_mul(l.height as usize)
            .ok_or_else(invalid)?;
        let mut a = zeroes(n)?;
        let mut b = zeroes(n)?;
        let mut c = zeroes(n)?;
        let mut d = if l.plane_count == 4 {
            zeroes(n)?
        } else {
            Vec::new()
        };
        let decoded = decoder
            .decode(
                &self.data,
                crate::PlanesMut::U8([
                    (&mut a, l.width as usize),
                    (&mut b, l.width as usize),
                    (&mut c, l.width as usize),
                    (&mut d, l.width as usize),
                ]),
            )
            .map_err(native_at_error)?;
        if decoded.bytes_consumed != self.data.len() {
            return Err(native_error(crate::Error::InvalidBitstream));
        }
        self.job.control.check()?;
        let channels = l.plane_count as usize;
        let mut bytes = zeroes(n.checked_mul(channels).ok_or_else(invalid)?)?;
        let planes = [a, b, c, d];
        for y in 0..l.height as usize {
            self.job.control.check()?;
            for x in 0..l.width as usize {
                let i = y * l.width as usize + x;
                for c in 0..channels {
                    bytes[i * channels + c] = planes[c][i];
                }
            }
        }
        let mut pixels =
            PixelBuf::from_bytes(bytes, l.width, l.height, self.desc).map_err(|_| invalid())?;
        if self.job.config.source.icc_profile.is_some() || self.job.config.source.cicp.is_some() {
            pixels = pixels.with_origin(self.job.config.source.color_origin());
        }
        self.job.control.check()?;
        Ok(DecodeOutput::new(pixels, self.info))
    }
}

/// Bounded complete-frame video sessions on the shared media contracts.
#[cfg(feature = "media")]
pub mod media;

mod incremental;
