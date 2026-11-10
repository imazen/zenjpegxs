//! Validated rate units and explicit coding declarations.
use crate::{ColourFormat, EncoderSessionConfig, Error};

/// Positive compressed bits per full-resolution pixel, stored as an exact ratio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitsPerPixel {
    numerator: u32,
    denominator: u32,
}
impl BitsPerPixel {
    /// Construct a positive rational rate. Both terms must be nonzero.
    pub fn from_ratio(numerator: u32, denominator: u32) -> Result<Self, Error> {
        if numerator == 0 || denominator == 0 {
            return Err(Error::BadParameter);
        }
        let (mut a, mut b) = (numerator, denominator);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Ok(Self {
            numerator: numerator / a,
            denominator: denominator / a,
        })
    }
    /// Round a positive finite rate to the nearest millionth bit, then reduce.
    pub fn from_f64(value: f64) -> Result<Self, Error> {
        if !value.is_finite() || value <= 0.0 || value > u32::MAX as f64 {
            return Err(Error::BadParameter);
        }
        const SCALE: u64 = 1_000_000;
        let n = (value * SCALE as f64 + 0.5) as u64;
        let (mut a, mut b) = (n, SCALE);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self::from_ratio(
            u32::try_from(n / a).map_err(|_| Error::BadParameter)?,
            (SCALE / a) as u32,
        )
    }
    /// Reduced numerator and denominator.
    pub fn ratio(self) -> (u32, u32) {
        (self.numerator, self.denominator)
    }
    pub(crate) fn bytes(self, width: u32, height: u32) -> Result<u32, Error> {
        // Retain the native integer rate/byte rounding contract.
        let bits = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|v| v.checked_mul(u64::from(self.numerator)))
            .ok_or(Error::BadParameter)?
            / u64::from(self.denominator);
        u32::try_from(bits.div_ceil(8))
            .ok()
            .filter(|&v| v != 0)
            .ok_or(Error::BadParameter)
    }
}

/// One authoritative codestream-size policy. Includes headers and padding.
/// A maximum-size adaptive mode is not implemented or advertised here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum OutputBudget {
    /// Four bits/pixel for lossy coding; unconstrained for exact lossless coding.
    #[default]
    Automatic,
    /// Fixed rate, rounded to whole frame bytes. This is not an upper bound.
    FixedBitsPerPixel(BitsPerPixel),
    /// Exactly this many codestream bytes. Zero is invalid.
    FixedFrameBytes(u32),
    /// Actual size with no rate target. Currently supported for lossless only.
    Unconstrained,
}

/// Colour transform, separate from sampling and source interpretation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColorTransform {
    /// Preserve component coding without decorrelation.
    #[default]
    None,
    /// Reversible planar RGB decorrelation on the LowLatency schedule.
    ReversibleRgb,
}

/// A supported named profile. Input/tool restrictions are checked on admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Profile {
    /// Main 4:2:0, up to the permitted 12-bit source precisions.
    Main420_12,
    /// Main monochrome/4:2:2, permitted 8/10-bit source precisions.
    Main422_10,
    /// Main up to 4:4:4, permitted 8/10/12-bit source precisions.
    Main444_12,
    /// Main up to four components, permitted 8/10/12-bit source precisions.
    Main4444_12,
    /// High 4:2:0.
    High420_12,
    /// High up to 4:4:4.
    High444_12,
    /// High up to four components.
    High4444_12,
    /// Mathematically lossless supporting 8/10/12-bit source precisions.
    Mls12,
}
impl Profile {
    /// The profile's PIH codeword.
    pub fn codeword(self) -> u16 {
        match self {
            Self::Main420_12 => 0x3240,
            Self::Main422_10 => 0x3540,
            Self::Main444_12 => 0x3a40,
            Self::Main4444_12 => 0x3e40,
            Self::High420_12 => 0x4240,
            Self::High444_12 => 0x4a40,
            Self::High4444_12 => 0x4e40,
            Self::Mls12 => 0x6ec0,
        }
    }
    fn fits(self, c: &EncoderSessionConfig) -> bool {
        let Ok((count, _, _)) = c.format.sampling() else {
            return false;
        };
        // Be conservative while the native header path explicitly signals Lh
        // for wide images. Do not claim a named profile with that setting.
        let long = c.width * count >= 32752 || (c.decom_v == 0 && c.width * count >= 16376);
        let ph = 1u32 << c.decom_v;
        let slice = c.slice_height.min(c.height).div_ceil(ph) * ph;
        if !matches!(c.bit_depth, 8 | 10 | 12) || slice != 16 || long || !c.raw_mode_disabled {
            return false;
        }
        if self == Self::Mls12 {
            return c.lossless;
        }
        if c.lossless {
            return false;
        }
        let is420 = c.format == ColourFormat::Yuv420;
        let is422 = matches!(c.format, ColourFormat::Yuv422 | ColourFormat::Gray);
        let is444 = matches!(
            c.format,
            ColourFormat::Yuv444 | ColourFormat::Rgb | ColourFormat::PackedYuv444OrRgb
        );
        let is4 = matches!(
            c.format,
            ColourFormat::FourComponents | ColourFormat::Rgba | ColourFormat::Yuv422Alpha
        );
        match self {
            Self::Main420_12 => is420 && c.decom_v == 1,
            Self::Main422_10 => is422 && c.bit_depth <= 10 && c.decom_v <= 1,
            Self::Main444_12 => (is422 || is444) && c.decom_v <= 1,
            Self::Main4444_12 => (is422 || is444 || is4) && c.decom_v <= 1,
            Self::High420_12 => is420 && (1..=2).contains(&c.decom_v),
            Self::High444_12 => (is422 || is444) && c.decom_v <= 2,
            Self::High4444_12 => (is422 || is444 || is4) && c.decom_v <= 2,
            Self::Mls12 => false,
        }
    }
}

/// Explicit profile selection; zero is no longer overloaded to mean automatic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProfileSelection {
    /// Select a qualified supported profile, otherwise explicitly unrestricted.
    #[default]
    Automatic,
    /// Declare unrestricted (PIH codeword zero).
    Unrestricted,
    /// Refuse admission if the requested named profile does not fit.
    Require(Profile),
}
impl ProfileSelection {
    pub(crate) fn resolve(self, c: &EncoderSessionConfig) -> Result<u16, Error> {
        match self {
            Self::Unrestricted => Ok(0),
            Self::Require(p) => {
                if p.fits(c) {
                    Ok(p.codeword())
                } else {
                    Err(Error::ConformanceViolation(
                        "requested profile does not fit the input, tools or slice layout",
                    ))
                }
            }
            Self::Automatic => Ok([
                Profile::Mls12,
                Profile::Main420_12,
                Profile::Main422_10,
                Profile::Main444_12,
                Profile::Main4444_12,
                Profile::High420_12,
                Profile::High444_12,
                Profile::High4444_12,
            ]
            .into_iter()
            .find(|p| p.fits(c))
            .map_or(0, Profile::codeword)),
        }
    }
}

/// Rational frame/field rate used for level admission, not a pacing request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRate {
    numerator: u32,
    denominator: u32,
}
impl FrameRate {
    /// Both terms must be nonzero. For interlaced content declare the field rate.
    pub fn new(numerator: u32, denominator: u32) -> Result<Self, Error> {
        if numerator == 0 || denominator == 0 {
            return Err(Error::BadParameter);
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }
    /// Numerator and denominator in frames (or fields) per second.
    pub fn ratio(self) -> (u32, u32) {
        (self.numerator, self.denominator)
    }
}

/// Supported picture-size and sample-rate level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Level {
    /// 1k-1.
    L1k1,
    /// 2k-1.
    L2k1,
    /// 4k-1.
    L4k1,
    /// 4k-2.
    L4k2,
    /// 4k-3.
    L4k3,
    /// 8k-1.
    L8k1,
    /// 8k-2.
    L8k2,
    /// 8k-3.
    L8k3,
    /// 10k-1.
    L10k1,
}
impl Level {
    fn bounds(self) -> (u32, u32, u64, u64, u16) {
        match self {
            Self::L1k1 => (1280, 5120, 2621440, 83558400, 1),
            Self::L2k1 => (2048, 8192, 4194304, 133693440, 4),
            Self::L4k1 => (4096, 16384, 8912896, 267386880, 8),
            Self::L4k2 => (4096, 16384, 16777216, 534773760, 9),
            Self::L4k3 => (4096, 16384, 16777216, 1069547520, 10),
            Self::L8k1 => (8192, 32768, 35651584, 1069547520, 12),
            Self::L8k2 => (8192, 32768, 67108864, 2139095040, 13),
            Self::L8k3 => (8192, 32768, 67108864, 4278190080, 14),
            Self::L10k1 => (10240, 40960, 104857600, 3342336000, 16),
        }
    }
    /// Upper six PIH level bits; sublevel is derived from actual frame size.
    pub fn codeword(self) -> u16 {
        self.bounds().4 << 10
    }
    fn fits(self, width: u32, height: u32, fps: FrameRate) -> bool {
        let (w, h, pixels, rate, _) = self.bounds();
        let actual = u64::from(width) * u64::from(height);
        width <= w
            && height <= h
            && actual <= pixels
            && actual * u64::from(fps.numerator) <= rate * u64::from(fps.denominator)
    }
}

/// Level selection is checked against a declared rational frame rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum LevelSelection {
    /// No named level without a rate; otherwise choose a fitting supported level.
    #[default]
    Automatic,
    /// Explicitly unrestricted size/rate level.
    Unrestricted,
    /// Require a named level; a frame rate is mandatory.
    Require(Level),
}
impl LevelSelection {
    pub(crate) fn resolve(
        self,
        c: &EncoderSessionConfig,
        fps: Option<FrameRate>,
        bytes: Option<u32>,
    ) -> Result<u16, Error> {
        let level = match self {
            Self::Unrestricted => return Ok(0),
            Self::Require(l) => {
                let fps = fps.ok_or(Error::ConformanceViolation(
                    "a frame rate is required for a named level",
                ))?;
                if !l.fits(c.width, c.height, fps) {
                    return Err(Error::ConformanceViolation(
                        "picture size or sample rate exceeds the required level",
                    ));
                }
                l.codeword()
            }
            Self::Automatic => fps
                .and_then(|f| {
                    [
                        Level::L1k1,
                        Level::L2k1,
                        Level::L4k1,
                        Level::L4k2,
                        Level::L4k3,
                        Level::L8k1,
                        Level::L8k2,
                        Level::L8k3,
                        Level::L10k1,
                    ]
                    .into_iter()
                    .find(|l| l.fits(c.width, c.height, f))
                })
                .map_or(0, Level::codeword),
        };
        let sublevel = bytes
            .and_then(|n| {
                [(2u32, 3), (3, 4), (4, 6), (6, 8), (9, 12), (12, 16)]
                    .into_iter()
                    .find(|&(bpp, _)| {
                        u64::from(n) * 8
                            <= u64::from(bpp) * u64::from(c.width) * u64::from(c.height)
                    })
            })
            .map_or(0, |(_, code)| code);
        Ok(level | sublevel)
    }
}
