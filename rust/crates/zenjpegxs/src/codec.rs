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
    PixelFormat, PixelView, PlanarView, PlaneFormat, PlaneRole, PlaneView, SampleLayout,
    SampleType, SignalRange,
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
    if !accepted || format.transfer().is_some_and(|t| t.is_hdr() && depth < 10) {
        return Err(unsupported(UnsupportedOperation::PixelFormat));
    }
    Ok((channels, depth))
}

fn encode_pixels(job: EncodeJob, p: PixelView<'_>) -> Result<EncodeOutput, At<CodecError>> {
    let (channels, depth) = packed_input(p.format())?;
    let orientation = job.resolve_orientation(p.orientation())?;
    let (w, h) = orientation.output_dimensions(p.width(), p.height());
    job.control.dimensions(w, h)?;
    let n = (w as usize).checked_mul(h as usize).ok_or_else(invalid)?;
    if depth > 8 {
        let mut planes: [Vec<u16>; 4] = core::array::from_fn(|_| Vec::new());
        for plane in planes.iter_mut().take(channels) {
            plane
                .try_reserve_exact(n)
                .map_err(|_| native_error(crate::Error::OutOfMemory))?;
            plane.resize(n, 0);
        }
        let packing = p.format().layout().packing();
        for y in 0..p.height() {
            job.control.check()?;
            let row: &[u16] = bytemuck::try_cast_slice(p.row(y)).map_err(|_| invalid())?;
            for (x, sample) in row.chunks_exact(channels).enumerate() {
                let (dx, dy) = orientation.map_pixel_coordinates((x as u32, y), p.size());
                let i = dy as usize * w as usize + dx as usize;
                for c in 0..channels {
                    planes[c][i] =
                        packing.extract_code(SampleType::U16, c, u32::from(sample[c])) as u16;
                }
            }
        }
        let image = crate::ImageRef::from_u16(
            w,
            h,
            depth,
            if channels == 3 {
                crate::ColourFormat::Rgb
            } else {
                crate::ColourFormat::Rgba
            },
            planes.each_ref().map(|p| (p.as_slice(), w as usize)),
        )
        .map_err(native_at_error)?;
        return encode_image(job, image, &p);
    }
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
    let frame = config.encode(image).map_err(native_at_error)?;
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

    fn apply_output_metadata(&self, mut pixels: PixelBuf) -> PixelBuf {
        if let Some(context) = &self.frame_context {
            if let Some(origin) = context.origin.as_deref() {
                pixels = pixels.with_origin(origin.clone());
            } else if self.source.icc_profile.is_some() || self.source.cicp.is_some() {
                pixels = pixels.with_origin(self.source.color_origin());
            }
            pixels.with_hdr(context.hdr.clone())
        } else {
            apply_source_metadata(pixels, &self.source)
        }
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
        let (f, uniform_precision) =
            crate::header::probe_frame_details(data, true, self.config.native.proxy)
                .map_err(native_at_error)?;
        if !uniform_precision {
            return Err(unsupported(UnsupportedOperation::PixelFormat));
        }
        let l = f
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
            let native = crate::Decoder::new(data, self.config.native).map_err(native_at_error)?;
            let plane = native
                .plane_format(0)
                .ok_or_else(|| unsupported(UnsupportedOperation::PixelFormat))?;
            let layout = if l.plane_count == 4 {
                SampleLayout::RGBA16
            } else {
                SampleLayout::RGB16
            };
            raw_wide(
                layout
                    .try_with_packing(plane.packing())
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
        let l = decoder.layout();
        let n = (l.width as usize)
            .checked_mul(l.height as usize)
            .ok_or_else(invalid)?;
        if l.bit_depth > 8 {
            let (planes, info) = decoder.decode_planar(&self.data).map_err(native_at_error)?;
            if info.bytes_consumed != self.data.len() {
                return Err(native_error(crate::Error::InvalidBitstream));
            }
            let view = planes.as_view();
            let channels = l.plane_count as usize;
            let mut bytes = zeroes(n.checked_mul(channels * 2).ok_or_else(invalid)?)?;
            for (c, plane) in view.planes().iter().enumerate() {
                for y in 0..l.height {
                    self.job.control.check()?;
                    let row_start = y as usize * l.width as usize * channels * 2;
                    let dst = &mut bytes[row_start..row_start + l.width as usize * channels * 2];
                    for (pair, pixel) in plane
                        .row(y)
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .zip(dst.chunks_exact_mut(channels * 2))
                    {
                        pixel[2 * c..2 * c + 2].copy_from_slice(pair);
                    }
                }
            }
            let pixels =
                PixelBuf::from_bytes(bytes, l.width, l.height, self.desc).map_err(|_| invalid())?;
            let pixels = self.job.config.apply_output_metadata(pixels);
            self.job.control.check()?;
            return Ok(DecodeOutput::new(pixels, self.info));
        }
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
        let pixels =
            PixelBuf::from_bytes(bytes, l.width, l.height, self.desc).map_err(|_| invalid())?;
        let pixels = self.job.config.apply_output_metadata(pixels);
        self.job.control.check()?;
        Ok(DecodeOutput::new(pixels, self.info))
    }
}

fn apply_source_metadata(mut pixels: PixelBuf, source: &SourceColor) -> PixelBuf {
    if source.icc_profile.is_some() || source.cicp.is_some() {
        pixels = pixels.with_origin(source.color_origin());
    }
    pixels.with_hdr(HdrMetadata::new(
        source.content_light_level,
        source.mastering_display,
    ))
}

/// Bounded complete-frame video sessions on the shared media contracts.
#[cfg(feature = "media")]
pub mod media;

mod incremental;
