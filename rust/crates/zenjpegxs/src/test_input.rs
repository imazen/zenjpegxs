//! Strided, changing integer input for independent codec regression controls.
use crate::{ColourFormat, ImageLayout, PlanesRef};
use alloc::{vec, vec::Vec};

pub(crate) struct TestInput {
    words: [Vec<u16>; 4],
    bytes: [Vec<u8>; 4],
    strides: [usize; 4],
    depth: u8,
}
impl TestInput {
    pub(crate) fn new(layout: ImageLayout, seed: u32, msb: bool) -> Self {
        let widths = core::array::from_fn::<_, 4, _>(|c| {
            layout.planes[c].width as usize
                * if layout.format == ColourFormat::PackedYuv444OrRgb && c == 0 {
                    3
                } else {
                    1
                }
        });
        let strides = widths.map(|w| w + 7);
        let words: [Vec<u16>; 4] = core::array::from_fn(|c| {
            let mut values = vec![0; strides[c] * layout.planes[c].height as usize];
            for y in 0..layout.planes[c].height as usize {
                for x in 0..widths[c] {
                    let value =
                        (x as u32 * 971 + y as u32 * 1237 + c as u32 * 719).wrapping_mul(seed);
                    let value = ((value ^ (value >> 11)) & ((1 << layout.bit_depth) - 1)) as u16;
                    values[y * strides[c] + x] = value
                        << if msb && layout.bit_depth > 8 {
                            16 - layout.bit_depth
                        } else {
                            0
                        };
                }
            }
            values
        });
        let bytes = core::array::from_fn(|c| words[c].iter().map(|&v| v as u8).collect());
        Self {
            words,
            bytes,
            strides,
            depth: layout.bit_depth,
        }
    }
    pub(crate) fn planes(&self) -> PlanesRef<'_> {
        if self.depth <= 8 {
            PlanesRef::U8(core::array::from_fn(|c| {
                (self.bytes[c].as_slice(), self.strides[c])
            }))
        } else {
            PlanesRef::U16(core::array::from_fn(|c| {
                (self.words[c].as_slice(), self.strides[c])
            }))
        }
    }
    pub(crate) fn oracle(&self, cfg: &crate::EncoderSessionConfig) -> Vec<u8> {
        let raw: [Vec<u8>; 4] = if self.depth <= 8 {
            self.bytes.clone()
        } else {
            core::array::from_fn(|c| self.words[c].iter().flat_map(|v| v.to_ne_bytes()).collect())
        };
        zenjpegxs_cref::encode(
            &crate::oracle_config::c_config(cfg, false, 1),
            &raw,
            self.strides.map(|v| v as u32),
        )
        .unwrap()
    }
}
