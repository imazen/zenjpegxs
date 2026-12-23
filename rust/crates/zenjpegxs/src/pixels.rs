//! Admission of zenpixels views to the native encoder.
use crate::{ColourFormat, Error, ImageRef, PlanesRef, Result};
use alloc::borrow::Cow;
use zenpixels::{
    BitPacking, BufferError, ChannelOrder, ImageSignalView, ImageView, PixelView, PlanarView,
    PlaneRole, SampleType,
    stream::{FrameInfo, PlanarInfo, SignalInfo},
};

impl<'a> ImageRef<'a> {
    pub(crate) fn prepare(view: ImageView<'a>) -> Result<(Self, FrameInfo<'static>)> {
        let image = Self::from_image(&view)?;
        let context = match view.primary() {
            ImageSignalView::Planar(view) => image.planar_context(&view)?,
            ImageSignalView::Packed(view) => {
                if view.format().is_hdr() && image.layout().bit_depth < 10 {
                    return crate::error::located(Error::BadParameter);
                }
                FrameInfo::new(
                    view.width(),
                    view.height(),
                    SignalInfo::Packed(Cow::Owned(view.format().clone())),
                )
                .with_hdr(view.hdr())
                .with_origin(view.origin().cloned().map(Cow::Owned))
            }
        };
        Ok((image, context))
    }

    fn planar_context(self, view: &PlanarView<'a>) -> Result<FrameInfo<'static>> {
        let roles = self.layout().format.input_plane_roles(view);
        let mut planes = alloc::vec::Vec::new();
        planes
            .try_reserve_exact(roles.len())
            .map_err(|_| whereat::at!(Error::OutOfMemory))?;
        for &role in roles {
            planes.push(required(view.plane_by_role(role))?.format());
        }
        let context = PlanarInfo::new(Cow::Owned(planes))
            .with_chroma_siting(view.chroma_siting())
            .with_color(view.color().cloned().map(Cow::Owned))
            .with_matrix_coefficients(view.matrix_coefficients())
            .with_range_override(view.range_override())
            .with_alpha_override(view.alpha_override());
        validate_signal(&context, self.layout().bit_depth)?;
        Ok(
            FrameInfo::new(view.width(), view.height(), SignalInfo::Planar(context))
                .with_hdr(view.hdr())
                .with_origin(view.origin().cloned().map(Cow::Owned)),
        )
    }
}

pub(crate) fn validate_signal(info: &PlanarInfo<'_>, depth: u8) -> Result<()> {
    use zenpixels::{AlphaMode, MatrixCoefficients};
    let has_rgb = info.planes.iter().any(|plane| plane.role().is_rgb());
    let has_chroma = info.planes.iter().any(|plane| plane.role().is_chroma());
    let has_alpha = info
        .planes
        .iter()
        .any(|plane| plane.role() == PlaneRole::Alpha);
    if info.alpha_override.is_some_and(|alpha| {
        alpha == AlphaMode::Undefined || (alpha != AlphaMode::None) != has_alpha
    }) || (!has_alpha
        && info
            .color
            .as_deref()
            .is_some_and(|color| color.alpha() != AlphaMode::None))
    {
        return crate::error::located(Error::BadParameter);
    }
    if info.matrix_coefficients.is_some_and(|matrix| {
        (has_rgb
            && !matches!(
                matrix,
                MatrixCoefficients::IDENTITY | MatrixCoefficients::UNSPECIFIED
            ))
            || (has_chroma && matrix == MatrixCoefficients::IDENTITY)
    }) {
        return crate::error::located(Error::BadParameter);
    }
    if info.color.as_deref().is_some_and(|color| {
        let color_planes = info.planes.len() - usize::from(has_alpha);
        let color_count_mismatch = match color {
            zenpixels::ColorSpace::Gray { .. } => color_planes != 1,
            zenpixels::ColorSpace::Icc { color_channels, .. } => {
                color_planes != usize::from(*color_channels)
            }
            _ => false,
        };
        color_count_mismatch
            || color
                .range()
                .zip(info.range_override)
                .is_some_and(|(a, b)| a != b)
            || (color.is_hdr() && depth < 10)
    }) {
        return crate::error::located(Error::BadParameter);
    }
    Ok(())
}

impl<'a> ImageRef<'a> {
    /// Borrow the single primary signal of a zenpixels image.
    ///
    /// Images with auxiliary groups are rejected. Crop, storage and sample
    /// restrictions are the same as for the corresponding direct view.
    pub fn from_image(image: &ImageView<'a>) -> Result<Self> {
        if image.group_count() != 0 {
            return crate::error::located(Error::UnsupportedConfiguration(
                "JPEG XS encoding requires a single image signal",
            ));
        }
        match image.primary() {
            ImageSignalView::Planar(view) => Self::from_planar(&view),
            ImageSignalView::Packed(view) => Self::from_pixels(&view),
        }
    }

    /// Borrow a single-slab zenpixels planar signal without copying samples.
    ///
    /// Planes are matched by role and sampling grid. RGB, RGBA, YCbCr 4:4:4,
    /// 4:2:2 and 4:2:0, YCbCr 4:4:4 and 4:2:2 with alpha, and three or four
    /// indexed generic components are supported. Every plane shares the same precision and
    /// alignment. The coded frame starts at the supplied view's first pixel, so
    /// subsampled crops must start on the chroma grid. Orientation must be identity.
    ///
    /// Unused bits in sample words are ignored. Colorimetry, signal range,
    /// chroma siting and alpha association must be carried by the caller or container.
    pub fn from_planar(view: &PlanarView<'a>) -> Result<Self> {
        if !view.orientation().is_identity() {
            return crate::error::located(Error::BadParameter);
        }
        let (width, height) = view.size();
        let (x, y) = view.crop_origin();
        let formats = [
            ColourFormat::Rgb,
            ColourFormat::Rgba,
            ColourFormat::Yuv444,
            ColourFormat::Yuv422,
            ColourFormat::Yuv420,
            ColourFormat::Yuv422Alpha,
            ColourFormat::FourComponents,
        ];
        for format in formats {
            let mut planes = [None; 4];
            let (count, sx, sy) = format.sampling()?;
            if count as usize != view.planes().len() {
                continue;
            }
            let roles = format.input_plane_roles(view);
            for (i, &role) in roles.iter().enumerate() {
                planes[i] = view.plane_by_role(role).filter(|plane| {
                    let divisors = plane.format().subsampling_divisors();
                    divisors == (sx[i] as u8, sy[i] as u8)
                        && x.is_multiple_of(sx[i])
                        && y.is_multiple_of(sy[i])
                });
            }
            if !planes[..count as usize].iter().all(Option::is_some) {
                continue;
            }
            let first = planes[0].ok_or_else(|| whereat::at!(Error::BadParameter))?;
            let sample = first.format().sample();
            let packing = first.format().packing().canonicalize(sample);
            if planes.iter().flatten().any(|plane| {
                plane.format().sample() != sample
                    || plane.format().packing().canonicalize(sample) != packing
            }) {
                return crate::error::located(Error::UnsupportedConfiguration(
                    "JPEG XS encoding requires uniform component precision and packing",
                ));
            }
            let (depth, msb) = input_precision(sample, packing)?;
            let mut bytes = [(&[][..], 0); 4];
            let mut words = [(&[][..], 0); 4];
            for (i, plane) in planes.into_iter().enumerate() {
                let Some(plane) = plane else { continue };
                if sample == SampleType::U8 {
                    bytes[i] = required(plane.as_strided())?;
                } else {
                    words[i] = required(plane.as_strided_samples().map_err(pixel_error)?)?;
                }
            }
            let input = if sample == SampleType::U8 {
                PlanesRef::U8(bytes)
            } else {
                PlanesRef::U16(words)
            };
            return Ok(Self::new(width, height, depth, format, input)?.with_typed_packing(msb));
        }
        crate::error::located(Error::UnsupportedConfiguration(
            "unsupported JPEG XS plane roles, sampling grid or crop origin",
        ))
    }

    /// Borrow a single-slab interleaved view without transposing its samples.
    pub(crate) fn from_pixels(view: &PixelView<'a>) -> Result<Self> {
        let layout = view.format().layout();
        let format = match layout.order() {
            ChannelOrder::Rgb => ColourFormat::Rgb,
            ChannelOrder::Rgba => ColourFormat::Rgba,
            ChannelOrder::Generic(3) => ColourFormat::Yuv444,
            ChannelOrder::Generic(4) => ColourFormat::FourComponents,
            _ => return crate::error::located(Error::BadParameter),
        };
        if !view.orientation().is_identity() {
            return crate::error::located(Error::BadParameter);
        }
        let (depth, msb) = input_precision(layout.sample(), layout.packing())?;
        let (data, stride) = required(view.as_strided())?;
        let (width, height) = view.size();
        let planes = if depth == 8 {
            PlanesRef::U8([(data, stride), (&[], 0), (&[], 0), (&[], 0)])
        } else {
            // PixelView validates U16 sample alignment for the data and stride.
            let data =
                bytemuck::try_cast_slice(data).map_err(|_| whereat::at!(Error::BadParameter))?;
            PlanesRef::U16([(data, stride / 2), (&[], 0), (&[], 0), (&[], 0)])
        };
        let image = Self::new_with_storage(
            width,
            height,
            depth,
            format,
            planes,
            layout.channels() as u8,
        )?;
        Ok(image.with_typed_packing(msb))
    }
}

impl ColourFormat {
    fn input_plane_roles(self, view: &PlanarView<'_>) -> &'static [PlaneRole] {
        match (self, view.plane_by_role(PlaneRole::Y).is_some()) {
            (Self::Yuv444, true) => Self::Yuv422.plane_roles(),
            (Self::FourComponents, true) => Self::Yuv422Alpha.plane_roles(),
            _ => self.plane_roles(),
        }
    }

    pub(crate) fn plane_roles(self) -> &'static [PlaneRole] {
        use PlaneRole::*;
        match self {
            Self::Yuv420 | Self::Yuv422 => &[Y, Cb, Cr],
            Self::Yuv422Alpha => &[Y, Cb, Cr, Alpha],
            Self::Rgb => &[R, G, B],
            Self::Rgba => &[R, G, B, Alpha],
            Self::Yuv444 => &[Generic(0), Generic(1), Generic(2)],
            Self::FourComponents => &[Generic(0), Generic(1), Generic(2), Generic(3)],
            Self::Gray => &[Y],
            Self::PackedYuv444OrRgb | Self::PackedV210 => &[],
        }
    }
}

fn input_precision(sample: SampleType, packing: BitPacking) -> Result<(u8, bool)> {
    let packing = packing.canonicalize(sample);
    match (sample, packing) {
        (SampleType::U8, BitPacking::Full) => Ok((8, false)),
        (SampleType::U16, BitPacking::Lsb { bits } | BitPacking::Msb { bits })
            if (9..=14).contains(&bits.get()) =>
        {
            Ok((bits.get(), matches!(packing, BitPacking::Msb { .. })))
        }
        _ => crate::error::located(Error::UnsupportedConfiguration(
            "JPEG XS encoder supports full U8 or 9–14-bit LSB/MSB-aligned U16",
        )),
    }
}

pub(crate) fn required<T>(value: Option<T>) -> Result<T> {
    value.ok_or_else(|| whereat::at!(Error::BadParameter))
}

pub(crate) fn pixel_error(error: whereat::At<BufferError>) -> whereat::At<Error> {
    error.map_error(|e| match e {
        BufferError::AllocationFailed => Error::OutOfMemory,
        _ => Error::BadParameter,
    })
}
