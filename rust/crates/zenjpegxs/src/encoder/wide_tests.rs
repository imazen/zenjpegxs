use super::*;

#[test]
fn wide_v0_separate_sign_headers_decode_exactly() {
    let width = 8192usize;
    let height = 4usize;
    let stride = width + 7;
    let planes: [Vec<u8>; 3] = core::array::from_fn(|c| {
        (0..stride * height)
            .map(|i| {
                let x = (i % stride) as u32;
                let y = (i / stride) as u32;
                let n = (x.wrapping_mul(1973) ^ y.wrapping_mul(9277) ^ (c as u32 * 26699))
                    .wrapping_mul(31847);
                ((n ^ (n >> 13)) & 255) as u8
            })
            .collect()
    });
    let mut encoder = EncoderSession::new(EncoderSessionConfig {
        width: width as u32,
        height: height as u32,
        format: ColourFormat::Rgb,
        bit_depth: 8,
        decom_h: 5,
        decom_v: 0,
        lossless: true,
        signs: SignHandling::Full,
        threads: 1,
        ..Default::default()
    })
    .unwrap();
    let input = PlanesRef::U8([
        (&planes[0], stride),
        (&planes[1], stride),
        (&planes[2], stride),
        (&[], 0),
    ]);
    let output = encoder.encode(input).unwrap();
    let decoded = zenjpegxs_cref::decode(&output.data, 1, false, 0, false, 0).unwrap();
    for c in 0..3 {
        for y in 0..height {
            assert_eq!(
                &decoded.planes[c][y * width..(y + 1) * width],
                &planes[c][y * stride..y * stride + width]
            );
        }
    }
    // The repaired stream must also retain exact strided Rust output, including
    // untouched padding, on both requested worker budgets.
    for threads in [1, 4] {
        let mut decoder = crate::Decoder::new(
            &output.data,
            crate::DecoderConfig {
                threads,
                ..Default::default()
            },
        )
        .unwrap();
        let mut pixels: [Vec<u8>; 4] = core::array::from_fn(|c| {
            if c < 3 {
                alloc::vec![0xa5;stride*height]
            } else {
                Vec::new()
            }
        });
        let [a, b, c, d] = pixels.each_mut().map(Vec::as_mut_slice);
        decoder
            .decode_raw(
                &output.data,
                crate::PlanesMut::U8([(a, stride), (b, stride), (c, stride), (d, 0)]),
            )
            .unwrap();
        for c in 0..3 {
            for y in 0..height {
                assert_eq!(
                    &pixels[c][y * stride..y * stride + width],
                    &planes[c][y * stride..y * stride + width]
                );
                assert!(
                    pixels[c][y * stride + width..(y + 1) * stride]
                        .iter()
                        .all(|&v| v == 0xa5)
                );
            }
        }
    }
}
