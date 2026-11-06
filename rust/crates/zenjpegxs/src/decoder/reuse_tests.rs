use super::*;
use crate::{Encoder, EncoderConfig};
use alloc::vec;

fn encode(encoder: &mut Encoder, seed: u32) -> Vec<u8> {
    let layout = encoder.layout();
    let strides = layout.planes.map(|p| p.width as usize + 7);
    let words: [Vec<u16>; 4] = core::array::from_fn(|c| {
        let p = layout.planes[c];
        let mut values = vec![0; strides[c] * p.height as usize];
        for y in 0..p.height as usize {
            for x in 0..p.width as usize {
                let value = (x as u32 * 971 + y as u32 * 1237 + c as u32 * 719).wrapping_mul(seed);
                values[y * strides[c] + x] =
                    ((value ^ (value >> 11)) & ((1 << layout.bit_depth) - 1)) as u16;
            }
        }
        values
    });
    if layout.bit_depth <= 8 {
        let bytes: [Vec<u8>; 4] = words.map(|p| p.into_iter().map(|v| v as u8).collect());
        encoder
            .encode(PlanesRef::U8(core::array::from_fn(|c| {
                (bytes[c].as_slice(), strides[c])
            })))
            .unwrap()
            .data
    } else {
        encoder
            .encode(PlanesRef::U16(core::array::from_fn(|c| {
                (words[c].as_slice(), strides[c])
            })))
            .unwrap()
            .data
    }
}

fn decode(decoder: &mut Decoder, stream: &[u8]) -> Result<[Vec<u8>; 4]> {
    let layout = decoder.layout();
    let strides = layout.planes.map(|p| p.width as usize + 7);
    if layout.bit_depth <= 8 {
        let mut pixels: [Vec<u8>; 4] =
            core::array::from_fn(|c| vec![0xa5; strides[c] * layout.planes[c].height as usize]);
        let [a, b, c, d] = pixels.each_mut().map(Vec::as_mut_slice);
        decoder.decode(
            stream,
            PlanesMut::U8([
                (a, strides[0]),
                (b, strides[1]),
                (c, strides[2]),
                (d, strides[3]),
            ]),
        )?;
        Ok(pixels)
    } else {
        let mut pixels: [Vec<u16>; 4] =
            core::array::from_fn(|c| vec![0xa5a5; strides[c] * layout.planes[c].height as usize]);
        let [a, b, c, d] = pixels.each_mut().map(Vec::as_mut_slice);
        decoder.decode(
            stream,
            PlanesMut::U16([
                (a, strides[0]),
                (b, strides[1]),
                (c, strides[2]),
                (d, strides[3]),
            ]),
        )?;
        Ok(pixels.map(|p| p.into_iter().flat_map(u16::to_ne_bytes).collect()))
    }
}

fn corrupt_second_precinct(stream: &[u8]) -> Vec<u8> {
    let mut r = BitReader::new(stream);
    let mut h = HeaderConst::default();
    header::get_header(&mut r, &mut h, &mut HeaderDynamic::default()).unwrap();
    assert_eq!(header::get_slice_header(&mut r).unwrap(), 0);
    let pi = Decoder::new(
        stream,
        DecoderConfig {
            threads: 1,
            ..Default::default()
        },
    )
    .unwrap()
    .pi;
    let header_bytes = 5 + (pi.bands_num_exists * 2).div_ceil(8);
    let bytes = r.u24();
    r.add_padding(header_bytes - 3 + bytes);
    let packet = r.offset as usize + header_bytes as usize;
    let mut damaged = stream.to_vec();
    // Preserve precinct byte lengths so the frame scan succeeds. The second
    // precinct then rejects an impossible packet budget after the first has
    // already modified the reusable entropy context.
    damaged[packet] = 0xff;
    damaged[packet + 1] = 0xff;
    damaged
}

#[test]
fn changed_repeated_and_failed_frames_match_c_with_reused_decoder() {
    let cases = [
        (ColourFormat::Rgb, ProxyMode::Full),
        (ColourFormat::Rgb, ProxyMode::Half),
        (ColourFormat::Rgb, ProxyMode::Quarter),
        (ColourFormat::Yuv420, ProxyMode::Full),
        (ColourFormat::Yuv420, ProxyMode::Half),
        (ColourFormat::Yuv422, ProxyMode::Full),
        (ColourFormat::Rgba, ProxyMode::Full),
    ];
    for (format, proxy) in cases {
        let (width, height) = match format {
            ColourFormat::Yuv420 => (68, 34),
            ColourFormat::Yuv422 => (68, 35),
            _ => (67, 35),
        };
        for depth in [8, 12] {
            for threads in [0, 1, 4] {
                let mut encoder = Encoder::new(EncoderConfig {
                    width,
                    height,
                    bit_depth: depth,
                    bpp_numerator: 4,
                    slice_height: 16,
                    format,
                    color_transform: format == ColourFormat::Rgb,
                    threads,
                    ..Default::default()
                })
                .unwrap();
                let first = encode(&mut encoder, 17);
                let changed = encode(&mut encoder, 307);
                let mut decoder = Decoder::new(
                    &first,
                    DecoderConfig {
                        proxy,
                        threads,
                        msb_aligned: false,
                    },
                )
                .unwrap();
                let proxy_id = match proxy {
                    ProxyMode::Full => 0,
                    ProxyMode::Half => 1,
                    ProxyMode::Quarter => 2,
                };
                for stream in [&first, &changed] {
                    let expected =
                        zenjpegxs_cref::decode(stream, 1, false, proxy_id, false, 7).unwrap();
                    let actual = decode(&mut decoder, stream).unwrap();
                    for (c, pixels) in actual.iter().enumerate().take(expected.count) {
                        assert_eq!(
                            *pixels, expected.planes[c],
                            "{format:?} {depth} {proxy:?} {threads} plane {c}"
                        );
                    }
                }
                assert!(decode(&mut decoder, &corrupt_second_precinct(&changed)).is_err());
                let expected =
                    zenjpegxs_cref::decode(&first, 1, false, proxy_id, false, 7).unwrap();
                let actual = decode(&mut decoder, &first).unwrap();
                for (c, pixels) in actual.iter().enumerate().take(expected.count) {
                    assert_eq!(
                        *pixels, expected.planes[c],
                        "after error: {format:?} {depth} {proxy:?} {threads} plane {c}"
                    );
                }
            }
        }
    }
}
