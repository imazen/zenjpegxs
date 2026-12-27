//! Shared image jobs. Raw codestreams carry no transfer function, primaries,
//! ICC, EXIF or XMP. Decoding leaves color unknown unless the caller supplies
//! container/source facts with [`crate::codec::DecoderConfig::with_source_color`].
//! Shared RGB/RGBA image jobs preserve packed integer precision. Native and
//! media jobs also retain planar sampling. Image encoding requires a complete frame.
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
    AlphaMode, BitPacking, ChannelOrder, ColorSpace, HdrMetadata, IccColorSpace, PixelBuf,
    PixelFormat, PixelView, SampleLayout, SampleType, SignalRange,
    stream::{FrameInfo, SignalInfo},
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
const fn raw_packed(layout: SampleLayout, packing: BitPacking) -> PixelFormat {
    match layout.try_with_packing(packing) {
        Ok(layout) => raw_wide(layout),
        Err(_) => panic!("invalid fixed JPEG XS sample layout"),
    }
}
const fn raw_wide(layout: SampleLayout) -> PixelFormat {
    let alpha = if layout.order().has_alpha_slot() {
        AlphaMode::Straight
    } else {
        AlphaMode::None
    };
    PixelFormat::new_const(layout, ColorSpace::untagged(layout.channels() as u8, alpha))
}
static FORMATS: [PixelFormat; 12] = [
    PixelFormat::RGB8_SRGB,
    PixelFormat::RGBA8_SRGB,
    RAW_RGB8,
    RAW_RGBA8,
    raw_packed(SampleLayout::RGB16, BitPacking::U10_LSB),
    raw_packed(SampleLayout::RGBA16, BitPacking::U10_LSB),
    raw_packed(SampleLayout::RGB16, BitPacking::U12_LSB),
    raw_packed(SampleLayout::RGBA16, BitPacking::U12_LSB),
    raw_packed(SampleLayout::RGB16, BitPacking::P010),
    raw_packed(SampleLayout::RGBA16, BitPacking::P010),
    raw_packed(SampleLayout::RGB16, BitPacking::msb(12).unwrap()),
    raw_packed(SampleLayout::RGBA16, BitPacking::msb(12).unwrap()),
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
        let orientation = self.metadata.orientation;
        let (width, height) = orientation.output_dimensions(declaration.width, declaration.height);
        self.control.dimensions(width, height)?;
        packed_input(&declaration.pixel_format)?;
        if declaration.exact_depth.is_some() {
            return Err(Box::new(unsupported(UnsupportedOperation::PixelFormat)));
        }
        let mut plan = zencodec::encode::EncodePlan::whole_raster()
            .with_carriers(zencodec::encode::ColorCarriers::default());
        plan.orientation = Some(zencodec::encode::OrientationPlan::baked(orientation));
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
        self.resolve_orientation(zenpixels::Orientation::Identity)?;
        Ok(())
    }

    fn resolve_orientation(
        &self,
        view: zenpixels::Orientation,
    ) -> Result<zenpixels::Orientation, At<CodecError>> {
        let metadata = self.metadata.orientation;
        if !view.is_identity() && !metadata.is_identity() && view != metadata {
            return Err(unsupported(UnsupportedOperation::EncodeOrientation));
        }
        let pending = if view.is_identity() { metadata } else { view };
        if matches!(
            self.orientation,
            zencodec::encode::EncodeOrientation::PreserveStored
        ) && !pending.is_identity()
        {
            return Err(unsupported(UnsupportedOperation::EncodeOrientation));
        }
        Ok(pending)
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
fn packed_input(format: &PixelFormat) -> Result<(usize, u8), At<CodecError>> {
    let layout = format.layout();
    let channels = match (layout.order(), format.color().alpha()) {
        (ChannelOrder::Rgb, AlphaMode::None) => 3,
        (ChannelOrder::Rgba, AlphaMode::Straight) => 4,
        _ => return Err(unsupported(UnsupportedOperation::PixelFormat)),
    };
    let depth = layout.effective_bits();
    let accepted = match (layout.sample(), layout.packing()) {
        (SampleType::U8, BitPacking::Full) => true,
        (SampleType::U16, BitPacking::Lsb { .. } | BitPacking::Msb { .. }) => {
            (9..=14).contains(&depth)
        }
        _ => false,
    };
    if !accepted || (format.is_hdr() && depth < 10) {
        return Err(unsupported(UnsupportedOperation::PixelFormat));
    }
    Ok((channels, depth))
}

fn encode_pixels(job: EncodeJob, p: PixelView<'_>) -> Result<EncodeOutput, At<CodecError>> {
    packed_input(p.format())?;
    let orientation = job.resolve_orientation(p.orientation())?;
    let (w, h) = orientation.output_dimensions(p.width(), p.height());
    job.control.dimensions(w, h)?;
    if orientation.is_identity() && p.as_strided().is_some() {
        let image = crate::ImageRef::from_pixels(&p).map_err(native_at_error)?;
        return encode_image(job, image, &p);
    }
    let mut raster = PixelBuf::new_raw_zeroed(w, h, p.format())
        .map_err(crate::pixels::pixel_error)
        .map_err(native_at_error)?;
    let pixel_bytes = p.format().bytes_per_pixel();
    for y in 0..p.height() {
        job.control.check()?;
        for (x, pixel) in p.row(y).chunks_exact(pixel_bytes).enumerate() {
            let (dx, dy) = orientation.map_pixel_coordinates((x as u32, y), p.size());
            let offset = dx as usize * pixel_bytes;
            raster.row_mut(dy)[offset..offset + pixel_bytes].copy_from_slice(pixel);
        }
    }
    let image = crate::ImageRef::from_pixels(&raster.as_view()).map_err(native_at_error)?;
    encode_image(job, image, &p)
}

fn encode_image(
    job: EncodeJob,
    image: crate::ImageRef<'_>,
    view: &PixelView<'_>,
) -> Result<EncodeOutput, At<CodecError>> {
    let mut config = job.config;
    if !job.control.limits.threading.is_parallel() {
        config = config.with_threads(1);
    }
    // Preserve the selected transform. With no RCT, component roles must be
    // supplied externally to the decoder; colorimetry is always external.
    let frame = config.encode_image(image).map_err(native_at_error)?;
    job.control.check()?;
    job.control
        .limits
        .check_output_size(frame.data.len() as u64)
        .map_err(limit)?;
    let mut out = EncodeOutput::new(frame.data, FORMAT_ID);
    let spec = view.format();
    if spec.is_hdr() || view.hdr_ref().is_some() {
        let mut color = spec.color().clone();
        let mut hdr = view.hdr();
        let metadata = &job.metadata;
        // Match supplementary facts while retaining the view's full transfer state.
        if spec.is_hdr()
            && metadata
                .cicp
                .is_none_or(|cicp| Some(cicp) == color.to_cicp_lossy())
        {
            hdr.content_light_level = hdr.content_light_level.or(metadata.content_light_level);
            hdr.mastering = hdr.mastering.or(metadata.mastering_display);
            if let Some(white) = metadata
                .diffuse_white
                .filter(|_| color.diffuse_white().is_none())
            {
                color = color.with_diffuse_white(white);
            }
        }
        let raster = image.layout();
        let layout = if raster.bit_depth == 8 {
            spec.layout()
        } else {
            spec.layout()
                .try_with_packing(BitPacking::lsb(raster.bit_depth).ok_or_else(invalid)?)
                .map_err(|_| invalid())?
        };
        let current = PixelFormat::new(layout, color).map_err(|_| invalid())?;
        let context = FrameInfo::new(
            raster.width,
            raster.height,
            SignalInfo::Packed(Cow::Owned(current)),
        )
        .with_hdr(hdr)
        .with_origin(view.origin().cloned().map(Cow::Owned));
        out.extensions_mut().insert(context);
    }
    Ok(out)
}

/// Shared-image decoder settings. Default color is unknown, as in the codestream.
#[derive(Clone, Default)]
pub struct DecoderConfig {
    native: crate::DecoderConfig,
    source: SourceColor,
    frame_context: Option<alloc::sync::Arc<FrameInfo<'static>>>,
    rgb_components: bool,
}
impl DecoderConfig {
    /// Supply native scheduling/resolution settings.
    pub fn new(native: crate::DecoderConfig) -> Self {
        Self {
            native,
            source: SourceColor::default(),
            frame_context: None,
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

    /// Apply a packed frame description, such as the encoder's HDR extension.
    ///
    /// The description supplies active sample color independently of its
    /// origin. It takes precedence over container color supplied through
    /// [`Self::with_source_color`]. Geometry and precision must match the
    /// codestream. Word packing follows the native decoder configuration.
    pub fn with_frame_context(mut self, context: FrameInfo<'static>) -> Self {
        self.frame_context = Some(alloc::sync::Arc::new(context));
        self
    }

    fn row_metadata(&self) -> RowMetadata {
        let mut metadata = RowMetadata::default();
        if self.source.icc_profile.is_some() || self.source.cicp.is_some() {
            metadata.origin = Some(self.source.color_origin());
        }
        if let Some(context) = &self.frame_context {
            if let Some(origin) = context.origin.as_deref() {
                metadata.origin = Some(origin.clone());
            }
            metadata.hdr = context.hdr.clone();
        } else {
            metadata.hdr = HdrMetadata::new(
                self.source.content_light_level,
                self.source.mastering_display,
            );
        }
        metadata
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
        if self.config.native.output_format != crate::DecoderOutputFormat::Planar {
            return Err(unsupported(UnsupportedOperation::PixelFormat));
        }
        let probed = crate::header::probe_frame_details(data, true, self.config.native.proxy)
            .map_err(native_at_error)?;
        if !probed.uniform_precision {
            return Err(unsupported(UnsupportedOperation::PixelFormat));
        }
        let l = probed
            .info
            .layout
            .ok_or_else(|| unsupported(UnsupportedOperation::PixelFormat))?;
        if l.bit_depth < 8 {
            return Err(native_error(crate::Error::InvalidBitstream));
        }
        self.control.dimensions(l.width, l.height)?;
        if !(matches!(
            l.format,
            crate::ColourFormat::Rgb | crate::ColourFormat::Rgba
        ) || (self.config.rgb_components || self.config.frame_context.is_some())
            && matches!(
                l.format,
                crate::ColourFormat::Yuv444 | crate::ColourFormat::FourComponents
            ))
        {
            return Err(unsupported(UnsupportedOperation::PixelFormat));
        }
        let source = &self.config.source;
        if source.bit_depth.is_some_and(|depth| depth != l.bit_depth)
            || source
                .channel_count
                .is_some_and(|count| count != l.plane_count)
        {
            return Err(invalid());
        }
        let raw = if l.bit_depth <= 8 {
            if l.plane_count == 4 {
                RAW_RGBA8
            } else {
                RAW_RGB8
            }
        } else {
            let packing = if self.config.native.msb_aligned && probed.msb_capable {
                BitPacking::msb(l.bit_depth)
            } else {
                BitPacking::lsb(l.bit_depth)
            }
            .ok_or_else(|| unsupported(UnsupportedOperation::PixelFormat))?;
            let layout = if l.plane_count == 4 {
                SampleLayout::RGBA16
            } else {
                SampleLayout::RGB16
            };
            raw_wide(
                layout
                    .try_with_packing(packing.canonicalize(SampleType::U16))
                    .map_err(|_| invalid())?,
            )
        };
        let mut info = ImageInfo::new(l.width, l.height, FORMAT_ID)
            .with_alpha(l.plane_count == 4)
            .with_bit_depth(l.bit_depth)
            .with_channel_count(l.plane_count)
            .with_source_color(self.config.source.clone());
        let desc = if let Some(context) = &self.config.frame_context {
            let coded = if self.config.native.proxy == crate::ProxyMode::Full {
                l
            } else {
                crate::probe_frame(data, true, crate::ProxyMode::Full)
                    .map_err(native_at_error)?
                    .layout
                    .ok_or_else(invalid)?
            };
            let format = context.packed_format().ok_or_else(invalid)?;
            if (context.width, context.height) != (coded.width, coded.height)
                || !context.orientation.is_identity()
                || format.layout().order() != raw.layout().order()
                || format.layout().sample() != raw.layout().sample()
                || format.layout().packing().is_packed_word()
                || format.layout().effective_bits() != l.bit_depth
                || format.color().alpha() == AlphaMode::Undefined
                || (format.is_hdr() && l.bit_depth < 10)
            {
                return Err(invalid());
            }
            if let Some(origin) = context.origin.as_deref() {
                info.source_color.cicp = origin.cicp();
                info.source_color.icc_profile = origin.icc().cloned();
            }
            info.source_color.content_light_level = context.hdr.content_light_level;
            info.source_color.mastering_display = context.hdr.mastering;
            info.source_color.diffuse_white = format.diffuse_white();
            PixelFormat::new(raw.layout(), format.color().clone()).map_err(|_| invalid())?
        } else {
            described_source_format(raw, source, l.bit_depth)?
        };
        info.source_color.bit_depth = Some(l.bit_depth);
        info.source_color.channel_count = Some(l.plane_count);
        Ok((info, desc))
    }
}

fn described_source_format(
    raw: PixelFormat,
    source: &SourceColor,
    depth: u8,
) -> Result<PixelFormat, At<CodecError>> {
    if source
        .cicp
        .is_some_and(|c| matches!(c.transfer_characteristics, 16 | 18) && depth < 10)
    {
        return Err(invalid());
    }
    let cms_required = || {
        CodecError::new(
            Some("jpegxs"),
            ErrorCategory::Request(RequestError::CmsRequired),
        )
        .start_at()
    };
    if source
        .icc_profile
        .as_deref()
        .is_some_and(|icc| IccColorSpace::from_icc(icc) != Some(IccColorSpace::Rgb))
        || source.icc_profile.is_none()
            && source
                .cicp
                .is_some_and(|c| !matches!(c.matrix_coefficients, 0 | 2))
    {
        return Err(cms_required());
    }
    if source.cicp.is_none() && source.icc_profile.is_none() {
        return Ok(raw);
    }
    let mut desc = zencodec::helpers::pixel_format_for_decoded_pixels(raw.layout(), source, None)
        .map_err(|_| cms_required())?;
    if source.icc_profile.is_none() && source.cicp.is_some_and(|c| !c.full_range) {
        desc = desc
            .with_range(SignalRange::Narrow)
            .map_err(|_| invalid())?;
    }
    Ok(desc)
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
        let (planes, info) = decoder.decode(&self.data).map_err(native_at_error)?;
        if info.bytes_consumed != self.data.len() {
            return Err(native_error(crate::Error::InvalidBitstream));
        }
        let view = planes.as_view();
        let (w, h) = view.size();
        let channels = view.planes().len();
        let pixel_bytes = self.desc.bytes_per_pixel();
        let sample_bytes = pixel_bytes / channels;
        let mut pixels = PixelBuf::new(w, h, self.desc)
            .map_err(crate::pixels::pixel_error)
            .map_err(native_at_error)?;
        for y in 0..h {
            self.job.control.check()?;
            let dst = pixels.row_mut(y);
            for (c, plane) in view.planes().iter().enumerate() {
                let offset = c * sample_bytes;
                for (word, pixel) in plane
                    .row(y)
                    .chunks_exact(sample_bytes)
                    .zip(dst.chunks_exact_mut(pixel_bytes))
                {
                    pixel[offset..offset + sample_bytes].copy_from_slice(word);
                }
            }
        }
        let metadata = self.job.config.row_metadata();
        if let Some(origin) = metadata.origin {
            pixels = pixels.with_origin(origin);
        }
        self.job.control.check()?;
        Ok(DecodeOutput::new(pixels.with_hdr(metadata.hdr), self.info))
    }
}

/// Bounded complete-frame video sessions on the shared media contracts.
#[cfg(feature = "media")]
pub mod media;

mod incremental;
