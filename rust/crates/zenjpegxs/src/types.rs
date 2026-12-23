//! Public configuration enums and the planar image views.

use crate::error::{Error, Result};

/// Sample layout of an image. This Rust enum has no C ABI representation;
/// the test-only adapters translate the corresponding `ColourFormat_t` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColourFormat {
    /// Planar 4:2:0.
    Yuv420,
    /// Planar 4:2:2.
    Yuv422,
    /// Planar 4:4:4 without a declared colour model.
    Yuv444,
    /// Planar R, G, B.
    Rgb,
    /// Planar 4:4:4:4 without a colour transform.
    FourComponents,
    /// Planar R, G, B, A.
    Rgba,
    /// One luma plane (decode only).
    Gray,
    /// Planar 4:2:2 plus a full-resolution alpha plane.
    Yuv422Alpha,
    /// One interleaved plane, three samples per pixel (encode only).
    PackedYuv444OrRgb,
    /// Packed 10-bit 4:2:2 in whole V210 groups, stored as little-endian bytes.
    ///
    /// Encoding accepts this format only at 10 bits with even width, low-latency
    /// scheduling, LSB-aligned input, and no colour transform. Decoder support is
    /// requested separately; the codestream itself remains planar 4:2:2.
    PackedV210,
}

impl ColourFormat {
    /// Component count, sampling factors `(sx, sy)` per component.
    pub(crate) fn sampling(self) -> Result<(u32, [u32; 4], [u32; 4])> {
        Ok(match self {
            ColourFormat::Yuv422 | ColourFormat::PackedV210 => (3, [1, 2, 2, 0], [1, 1, 1, 0]),
            ColourFormat::Yuv420 => (3, [1, 2, 2, 0], [1, 2, 2, 0]),
            ColourFormat::Yuv444 | ColourFormat::Rgb | ColourFormat::PackedYuv444OrRgb => {
                (3, [1, 1, 1, 0], [1, 1, 1, 0])
            }
            ColourFormat::FourComponents | ColourFormat::Rgba => (4, [1; 4], [1; 4]),
            ColourFormat::Yuv422Alpha => (4, [1, 2, 2, 1], [1, 1, 1, 1]),
            ColourFormat::Gray => (1, [1, 0, 0, 0], [1, 0, 0, 0]),
        })
    }
}

/// Encoder threading and DWT scheduling. Both schedules have the same encoded
/// byte contract; differential tests compare them against the reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CpuProfile {
    /// DWT runs precinct by precinct inside the packing of each slice.
    #[default]
    LowLatency,
    /// DWT runs over the whole frame per component before packing.
    LowCpu,
}

/// Rate allocation mode (`RateControlType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RateControl {
    /// A fixed budget per precinct.
    PerPrecinct,
    /// A budget per precinct, unused bytes move to the next precinct.
    #[default]
    PerPrecinctMovePadding,
    /// A budget per slice with common quantization.
    PerSlice,
    /// A budget per slice with a bound on the ratio of precinct sizes.
    PerSliceMaxRate,
}

/// Coefficient quantizer (`QUANT_TYPE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum QuantType {
    /// Deadzone.
    #[default]
    Deadzone,
    /// Uniform.
    Uniform,
}

/// Sign coding strategy (`SignHandlingStrategy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SignHandling {
    /// Signs travel with the data.
    #[default]
    Off,
    /// Separate signs, sized by an upper bound during rate control.
    Fast,
    /// Separate signs, counted exactly during rate control.
    Full,
}

/// Vertical prediction of bit-plane counts (`VerticalPredictionMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VerticalPrediction {
    /// Off.
    #[default]
    Disabled,
    /// Runs mean zero prediction residuals.
    ZeroResidual,
    /// Runs mean zero coefficients.
    ZeroCoefficients,
}

/// Decode resolution (`proxy_mode_t`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ProxyMode {
    /// Full resolution.
    #[default]
    Full,
    /// Half width and height.
    Half,
    /// Quarter width and height.
    Quarter,
}

/// Dimensions of one plane in samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct PlaneLayout {
    /// Samples per line (pixels for the packed format).
    pub width: u32,
    /// Lines.
    pub height: u32,
}

/// Frame geometry of an image buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageLayout {
    /// Luma width.
    pub width: u32,
    /// Luma height.
    pub height: u32,
    /// Bits per output sample for decoding, or per input sample for encoding.
    /// Use [`crate::Decoder::component_bit_depth`] for codestream declarations.
    pub bit_depth: u8,
    /// Sample layout.
    pub format: ColourFormat,
    /// Number of planes used in `planes`.
    pub plane_count: u8,
    /// Plane sizes.
    pub planes: [PlaneLayout; 4],
}

/// Borrowed input planes. Samples above 8 bits are native-endian 16-bit words.
///
/// Strides count samples, including for `U16`. Each active plane needs
/// `(height - 1) * stride + row_samples` elements; padding after the last row
/// is optional. Unused planes may be empty. Packed input uses plane zero with
/// three samples per pixel; planar row widths come from [`crate::ImageLayout`].
#[derive(Clone, Copy, Debug)]
pub enum PlanesRef<'a> {
    /// 8-bit samples: `(data, stride in samples)` per plane.
    U8([(&'a [u8], usize); 4]),
    /// 9 to 16-bit samples: `(data, stride in samples)` per plane.
    U16([(&'a [u16], usize); 4]),
    /// Packed V210 bytes: `(data, stride in bytes)` for plane zero.
    ///
    /// The byte layout is endian-independent. Each row holds whole 16-byte
    /// groups for six pixels, so its minimum length is `16 * ceil(width / 6)`.
    V210((&'a [u8], usize)),
}

/// Borrowed output planes. Samples above 8 bits are native-endian 16-bit words.
///
/// Strides count samples. Each active plane needs `(height - 1) * stride + width`
/// elements; unused planes may be empty. Decoding writes active pixels and
/// preserves row padding. Sizes come from [`crate::Decoder::layout`].
#[derive(Debug)]
pub enum PlanesMut<'a> {
    /// 8-bit samples: `(data, stride in samples)` per plane.
    U8([(&'a mut [u8], usize); 4]),
    /// 9 to 16-bit samples: `(data, stride in samples)` per plane.
    U16([(&'a mut [u16], usize); 4]),
    /// Packed V210 bytes: `(data, stride in bytes)` for plane zero.
    /// Row padding after the whole encoded groups is preserved.
    V210((&'a mut [u8], usize)),
}

impl PlanesRef<'_> {
    pub(crate) fn check(&self, c: usize, width: u32, height: u32, packed: bool) -> Result<()> {
        let (len, stride) = match self {
            PlanesRef::U8(p) => (p[c].0.len(), p[c].1),
            PlanesRef::U16(p) => (p[c].0.len(), p[c].1),
            PlanesRef::V210(_) => return crate::error::located(Error::BadParameter),
        };
        let line = width as u64 * if packed { 3 } else { 1 };
        check_rows(len, stride, line, height)
    }

    /// Validate one packed V210 input buffer. `width` is the luma width in pixels.
    pub(crate) fn check_v210(&self, width: u32, height: u32) -> Result<()> {
        let PlanesRef::V210((data, stride)) = self else {
            return crate::error::located(Error::BadParameter);
        };
        check_rows(
            data.len(),
            *stride,
            crate::v210::line_bytes(width) as u64,
            height,
        )
    }
}

impl PlanesMut<'_> {
    pub(crate) fn check(&self, c: usize, width: u32, height: u32) -> Result<()> {
        let (len, stride) = match self {
            PlanesMut::U8(p) => (p[c].0.len(), p[c].1),
            PlanesMut::U16(p) => (p[c].0.len(), p[c].1),
            PlanesMut::V210(_) => return crate::error::located(Error::BadParameter),
        };
        check_rows(len, stride, u64::from(width), height)
    }

    /// Validate one packed V210 output buffer. `width` is the luma width in pixels.
    pub(crate) fn check_v210(&self, width: u32, height: u32) -> Result<()> {
        let PlanesMut::V210((data, stride)) = self else {
            return crate::error::located(Error::BadParameter);
        };
        check_rows(
            data.len(),
            *stride,
            crate::v210::line_bytes(width) as u64,
            height,
        )
    }
}

// Shared with the test-only C boundary: validate metadata with the actual
// product contract before borrowing any potentially uninitialized C storage.
pub(crate) fn check_rows(len: usize, stride: usize, row_samples: u64, height: u32) -> Result<()> {
    if row_samples == 0 || height == 0 || (stride as u64) < row_samples {
        return crate::error::located(Error::BadParameter);
    }
    // The last row may be shorter than the stride. A caller-supplied usize
    // stride can overflow even u64, so reject before multiplication/addition.
    let min = (stride as u64)
        .checked_mul(u64::from(height) - 1)
        .and_then(|n| n.checked_add(row_samples))
        .ok_or_else(|| whereat::at!(Error::BadParameter))?;
    if (len as u64) < min {
        return crate::error::located(Error::BadParameter);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_validation_rejects_stride_arithmetic_overflow() {
        let input = PlanesRef::U8([(&[], usize::MAX); 4]);
        assert_eq!(
            input.check(0, 1, 3, false),
            crate::error::located(Error::BadParameter)
        );
        let output = PlanesMut::U16([
            (&mut [], usize::MAX),
            (&mut [], 0),
            (&mut [], 0),
            (&mut [], 0),
        ]);
        assert_eq!(
            output.check(0, 1, 3),
            crate::error::located(Error::BadParameter)
        );
    }
}
