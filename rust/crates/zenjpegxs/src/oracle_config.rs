//! Test-only C bridge parameters, shared with the whole-frame identity example.
use crate::{
    ColourFormat, CpuProfile, EncoderSessionConfig, QuantType, RateControl, SignHandling,
    VerticalPrediction,
};
fn format_id(f: ColourFormat) -> u32 {
    match f {
        ColourFormat::Yuv420 => 2,
        ColourFormat::Yuv422 => 3,
        ColourFormat::Yuv444 => 4,
        ColourFormat::FourComponents => 5,
        ColourFormat::Gray => 1,
        ColourFormat::Yuv422Alpha => 7,
        ColourFormat::Rgb => 8,
        ColourFormat::Rgba => 9,
        ColourFormat::PackedYuv444OrRgb => 21,
        #[allow(unreachable_patterns)]
        _ => unreachable!(),
    }
}
pub(crate) fn c_config(c: &EncoderSessionConfig, all: bool, threads: u32) -> [u32; 25] {
    [
        c.width,
        c.height,
        c.bit_depth as u32,
        format_id(c.format),
        c.bpp_numerator,
        c.bpp_denominator,
        c.decom_v as u32,
        c.decom_h as u32,
        c.slice_height,
        (c.quantization == QuantType::Uniform) as u32,
        match c.rate_control {
            RateControl::PerPrecinct => 0,
            RateControl::PerPrecinctMovePadding => 1,
            RateControl::PerSlice => 2,
            RateControl::PerSliceMaxRate => 3,
        },
        match c.signs {
            SignHandling::Off => 0,
            SignHandling::Fast => 1,
            SignHandling::Full => 2,
        },
        c.significance as u32,
        match c.vertical_prediction {
            VerticalPrediction::Disabled => 0,
            VerticalPrediction::ZeroResidual => 1,
            VerticalPrediction::ZeroCoefficients => 2,
        },
        c.raw_mode_disabled as u32,
        c.cap_compat as u32,
        c.lossless as u32,
        c.msb_aligned as u32,
        c.color_transform as u32,
        (c.cpu_profile == CpuProfile::LowCpu) as u32,
        threads,
        c.slice_packetization as u32,
        c.profile_override as u32,
        c.level_override as u32,
        all as u32,
    ]
}
