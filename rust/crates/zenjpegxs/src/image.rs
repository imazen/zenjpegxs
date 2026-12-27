//! Allocation-free validated native input declaration and storage.
use crate::{ColourFormat, Error, ImageLayout, PlaneLayout, PlanesRef};
use whereat::ResultAtExt as _;

/// A borrowed image with dimensions, sampling, sample precision and row strides.
///
/// Plane order is R/G/B[/A] for RGB, Y/U/V[/A] for YUV, and component order for
/// unspecified 4:4:4. No colour conversion or colour-metadata interpretation is
/// performed. High-depth values are native-endian u16, LSB-aligned by default.
/// Use [`Self::from_planar`], [`Self::from_pixels`] or [`Self::from_image`]
/// for zenpixels input, or the slice constructors for raw frames.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ImageRef<'a> {
    layout: ImageLayout,
    planes: PlanesRef<'a>,
    interleaved_channels: u8,
    msb_aligned: bool,
    typed_packing: bool,
}
impl<'a> ImageRef<'a> {
    /// Validate dimensions, precision, sampling and all active plane extents.
    ///
    /// Supports padded rows and an unpadded last row. Strides count samples,
    /// including for u16 and packed three-channel input. Precision is 8..=14;
    /// u8 storage requires exactly 8, and u16 storage requires 9..=14.
    /// Invalid dimensions, sample storage, strides or lengths return BadParameter.
    pub fn new(
        width: u32,
        height: u32,
        bit_depth: u8,
        format: ColourFormat,
        planes: PlanesRef<'a>,
    ) -> crate::error::Result<Self> {
        let channels = if format == ColourFormat::PackedYuv444OrRgb {
            3
        } else {
            0
        };
        Self::new_with_storage(width, height, bit_depth, format, planes, channels)
    }

    pub(crate) fn new_with_storage(
        width: u32,
        height: u32,
        bit_depth: u8,
        format: ColourFormat,
        planes: PlanesRef<'a>,
        interleaved_channels: u8,
    ) -> crate::error::Result<Self> {
        let storage_ok = match planes {
            PlanesRef::U8(_) => bit_depth == 8,
            PlanesRef::U16(_) => (9..=14).contains(&bit_depth),
            PlanesRef::V210(_) => bit_depth == 10 && format == ColourFormat::PackedV210,
        };
        if !(4..=65535).contains(&width)
            || !(1..=65535).contains(&height)
            || !(8..=14).contains(&bit_depth)
            || !storage_ok
            || format == ColourFormat::Gray
        {
            return crate::error::located(Error::BadParameter);
        }
        let (count, sx, sy) = format.sampling()?;
        let v210 = format == ColourFormat::PackedV210;
        if matches!(
            format,
            ColourFormat::Yuv420
                | ColourFormat::Yuv422
                | ColourFormat::Yuv422Alpha
                | ColourFormat::PackedV210
        ) && !width.is_multiple_of(2)
            || format == ColourFormat::Yuv420 && !height.is_multiple_of(2)
        {
            return crate::error::located(Error::BadParameter);
        }
        let packed = interleaved_channels != 0;
        let active = if packed || v210 { 1 } else { count as usize };
        // Keep the same derived plane geometry as the native session (including
        // inactive packed-component entries), so session identity compares exactly.
        let sizes = core::array::from_fn(|c| {
            if c < count as usize {
                PlaneLayout {
                    width: width.div_ceil(sx[c]),
                    height: height.div_ceil(sy[c]),
                }
            } else {
                PlaneLayout::default()
            }
        });
        if v210 {
            planes.check_v210(width, height)?;
        } else {
            for (c, p) in sizes.iter().enumerate().take(active) {
                planes.check(c, p.width, p.height, interleaved_channels.max(1))?;
            }
        }
        Ok(Self {
            layout: ImageLayout {
                width,
                height,
                bit_depth,
                format,
                plane_count: if format == ColourFormat::PackedYuv444OrRgb || v210 {
                    1
                } else {
                    count as u8
                },
                planes: sizes,
            },
            planes,
            interleaved_channels,
            msb_aligned: false,
            typed_packing: false,
        })
    }
    /// Construct an 8-bit image. Each plane supplies its own stride in samples.
    #[cfg(test)]
    pub fn from_u8(
        width: u32,
        height: u32,
        format: ColourFormat,
        planes: [(&'a [u8], usize); 4],
    ) -> crate::error::Result<Self> {
        Self::new(width, height, 8, format, PlanesRef::U8(planes)).at()
    }
    /// Construct a packed V210 10-bit 4:2:2 image from endian-independent bytes.
    /// The stride counts bytes and may include row padding after the whole groups.
    pub fn from_v210(
        width: u32,
        height: u32,
        data: &'a [u8],
        stride: usize,
    ) -> crate::error::Result<Self> {
        Self::new(
            width,
            height,
            10,
            ColourFormat::PackedV210,
            PlanesRef::V210((data, stride)),
        )
        .at()
    }
    /// Construct a 9..=14-bit image in native-endian, LSB-aligned u16 storage.
    #[cfg(test)]
    pub fn from_u16(
        width: u32,
        height: u32,
        bit_depth: u8,
        format: ColourFormat,
        planes: [(&'a [u16], usize); 4],
    ) -> crate::error::Result<Self> {
        Self::new(width, height, bit_depth, format, PlanesRef::U16(planes)).at()
    }
    /// Declare high-depth input aligned to the high bits of u16 samples.
    /// This changes interpretation only. Lossless encoding accepts MSB alignment
    /// on zenpixels views, where the storage format defines the padding bits.
    /// The raw slice constructors keep their LSB-only lossless contract.
    #[cfg(test)]
    pub fn with_msb_alignment(mut self, enabled: bool) -> crate::error::Result<Self> {
        if enabled && self.layout.bit_depth == 8 {
            return crate::error::located(Error::BadParameter);
        }
        self.msb_aligned = enabled;
        Ok(self)
    }
    #[cfg(not(zenjpegxs_internal_tests))]
    pub(crate) fn with_typed_packing(mut self, msb_aligned: bool) -> Self {
        self.msb_aligned = msb_aligned;
        self.typed_packing = true;
        self
    }
    pub(crate) fn typed_msb_shift(self) -> u8 {
        if self.msb_aligned && self.typed_packing {
            16 - self.layout.bit_depth
        } else {
            0
        }
    }

    pub(crate) fn interleaved_channels(self) -> u8 {
        self.interleaved_channels
    }

    pub(crate) fn session_msb_alignment(self, lossless: bool) -> bool {
        if lossless && self.typed_packing {
            // Lossless uses the unshifted codes from typed words.
            false
        } else {
            self.msb_aligned
        }
    }
    /// Validated image geometry and sample storage description.
    pub fn layout(self) -> ImageLayout {
        self.layout
    }
    /// Borrowed, strided storage, without copying any samples.
    pub fn planes(self) -> PlanesRef<'a> {
        self.planes
    }
    /// Whether high-depth sample values occupy the most-significant bits.
    #[cfg(test)]
    pub fn is_msb_aligned(self) -> bool {
        self.msb_aligned
    }
}
