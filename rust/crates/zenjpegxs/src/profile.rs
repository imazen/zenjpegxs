//! ProfileLevel.c: profile and level declarations.
use crate::types::ColourFormat;
pub(crate) fn profile(format: ColourFormat, depth: u8, lossless: bool) -> u16 {
    if lossless {
        return 0x6ec0;
    }
    match format {
        ColourFormat::Yuv420 => 0x3240,
        ColourFormat::FourComponents | ColourFormat::Rgba | ColourFormat::Yuv422Alpha => 0x3e40,
        ColourFormat::Yuv422 | ColourFormat::PackedV210 | ColourFormat::Gray if depth <= 10 => {
            0x3540
        }
        _ => 0x3a40,
    }
}
pub(crate) fn level(w: u32, h: u32, num: u32, den: u32, lossless: bool) -> u16 {
    let mut level = 0;
    for (mw, mh, mp, bits) in [
        (1280, 5120, 2621440, 1),
        (2048, 8192, 4194304, 4),
        (4096, 16384, 8912896, 8),
        (4096, 16384, 16777216, 10),
        (5120, 16384, 16777216, 11),
        (8192, 32768, 35651584, 12),
        (8192, 32768, 67108864, 14),
        (10240, 40960, 104857600, 16),
    ] {
        if w <= mw && h <= mh && w as u64 * h as u64 <= mp {
            level = bits << 10;
            break;
        }
    }
    if !lossless && den != 0 {
        for (limit, bits) in [(2, 3), (3, 4), (4, 6), (6, 8), (9, 12), (12, 16)] {
            if num <= den.wrapping_mul(limit) {
                level |= bits;
                break;
            }
        }
    }
    level
}
