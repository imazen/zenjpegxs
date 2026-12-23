use super::*;
use crate::{EncoderSession, EncoderSessionConfig};
use alloc::vec;

#[test]
fn construction_rejects_upstream_coefficient_and_output_size_overflows() {
    for (format, depth, width, height) in [
        (ColourFormat::Yuv444, 8, 65535u16, 65535u16),
        (ColourFormat::Yuv420, 10, 65535u16, 36000u16),
    ] {
        let mut encoder = EncoderSession::new(EncoderSessionConfig {
            width: 64,
            height: 64,
            format,
            bit_depth: depth,
            bpp_numerator: 3,
            threads: 1,
            ..Default::default()
        })
        .unwrap();
        let mut stream = encode(&mut encoder, 17);
        assert!(
            Decoder::new(
                &stream,
                DecoderConfig {
                    threads: 1,
                    ..Default::default()
                }
            )
            .is_ok()
        );
        // These are the exact dimensions and PIH offsets from upstream's
        // CoeffSizeOverflowReturnsError and ByteSizeOverflowReturnsError.
        let pih = stream
            .windows(2)
            .position(|v| v == header::PIH.to_be_bytes())
            .unwrap();
        stream[pih + 12..pih + 14].copy_from_slice(&width.to_be_bytes());
        stream[pih + 14..pih + 16].copy_from_slice(&height.to_be_bytes());
        assert!(matches!(
            Decoder::new(
                &stream,
                DecoderConfig {
                    threads: 1,
                    ..Default::default()
                }
            ),
            Err(e) if matches!(e.error(), Error::InvalidBitstream)
        ));
    }
}

#[test]
fn short_first_slice_uses_actual_precinct_count() {
    for vertical in [1u8, 2] {
        let precinct_height = 1u32 << vertical;
        for height in [precinct_height, precinct_height + 1, 2 * precinct_height] {
            for depth in [8, 10] {
                for rct in [false, true] {
                    let mut encoder = EncoderSession::new(EncoderSessionConfig {
                        width: 32,
                        height,
                        bit_depth: depth,
                        format: if rct {
                            ColourFormat::Rgb
                        } else {
                            ColourFormat::Yuv444
                        },
                        decom_h: 2,
                        decom_v: vertical,
                        slice_height: 16,
                        lossless: true,
                        color_transform: rct,
                        threads: 1,
                        ..Default::default()
                    })
                    .unwrap();
                    let original = encode(&mut encoder, 17);
                    let expected = zenjpegxs_cref::decode(&original, 1, false, 0, false, 7)
                        .unwrap()
                        .planes;
                    // With one slice, increasing its advertised maximum changes
                    // neither its precincts nor the represented pixels.
                    let mut larger_capacity = original.clone();
                    let pih = original
                        .windows(2)
                        .position(|v| v == header::PIH.to_be_bytes())
                        .unwrap();
                    larger_capacity[pih + 18..pih + 20].copy_from_slice(&16u16.to_be_bytes());
                    assert_eq!(
                        zenjpegxs_cref::decode(&larger_capacity, 1, false, 0, false, 7)
                            .unwrap()
                            .planes,
                        expected,
                        "C short-slice control V={vertical} height={height} depth={depth} RCT={rct}"
                    );
                    for threads in [1, 4] {
                        let mut decoder = Decoder::new(
                            &larger_capacity,
                            DecoderConfig {
                                threads,
                                ..Default::default()
                            },
                        )
                        .unwrap();
                        assert_eq!(
                            decode(&mut decoder, &larger_capacity).unwrap(),
                            expected,
                            "V={vertical} height={height} depth={depth} RCT={rct} threads={threads}"
                        );
                    }
                }
            }
        }
    }
}

fn encode(encoder: &mut EncoderSession, seed: u32) -> Vec<u8> {
    let input = crate::test_input::TestInput::new(encoder.layout(), seed, false);
    encoder.encode(input.planes()).unwrap().data
}

fn decode(decoder: &mut Decoder, stream: &[u8]) -> Result<[Vec<u8>; 4]> {
    decode_rows(decoder, stream, false)
}

fn decode_rows(decoder: &mut Decoder, stream: &[u8], tight_last_row: bool) -> Result<[Vec<u8>; 4]> {
    let layout = decoder.layout();
    let strides = layout.planes.map(|p| p.width as usize + 7);
    let lengths: [usize; 4] = core::array::from_fn(|c| {
        let plane = layout.planes[c];
        if tight_last_row && plane.height != 0 {
            (plane.height as usize - 1) * strides[c] + plane.width as usize
        } else {
            plane.height as usize * strides[c]
        }
    });
    if layout.bit_depth <= 8 {
        let mut pixels: [Vec<u8>; 4] = core::array::from_fn(|c| vec![0xa5; lengths[c]]);
        let [a, b, c, d] = pixels.each_mut().map(Vec::as_mut_slice);
        decoder.decode_raw(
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
        let mut pixels: [Vec<u16>; 4] = core::array::from_fn(|c| vec![0xa5a5; lengths[c]]);
        let [a, b, c, d] = pixels.each_mut().map(Vec::as_mut_slice);
        decoder.decode_raw(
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
                let mut encoder = EncoderSession::new(EncoderSessionConfig {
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
                        output_format: crate::decoder::DecoderOutputFormat::Planar,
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

#[test]
fn constant_sparse_frames_use_zero_hf_masks_and_match_c() {
    for decom_v in 0..=2 {
        for height in [4u32, 5, 17, 33] {
            for threads in [1usize, 4] {
                let cfg = EncoderSessionConfig {
                    width: 128,
                    height,
                    bit_depth: 8,
                    format: ColourFormat::Yuv444,
                    decom_h: 2,
                    decom_v,
                    slice_height: 16,
                    lossless: true,
                    threads,
                    ..Default::default()
                };
                let mut encoder = EncoderSession::new(cfg).unwrap();
                let input_layout = encoder.layout();
                let strides = input_layout.planes.map(|p| p.width as usize + 7);
                let values = [37u8, 91, 143, 0];
                let input: [Vec<u8>; 4] = core::array::from_fn(|c| {
                    let mut data = vec![0xa5; strides[c] * input_layout.planes[c].height as usize];
                    for y in 0..input_layout.planes[c].height as usize {
                        data[y * strides[c]
                            ..y * strides[c] + input_layout.planes[c].width as usize]
                            .fill(values[c]);
                    }
                    data
                });
                let frame = encoder
                    .encode(PlanesRef::U8(core::array::from_fn(|c| {
                        (input[c].as_slice(), strides[c])
                    })))
                    .unwrap()
                    .data;
                let expected = zenjpegxs_cref::decode(&frame, 1, false, 0, false, 7)
                    .unwrap()
                    .planes;
                let mut decoder = Decoder::new(
                    &frame,
                    DecoderConfig {
                        threads,
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(
                    decode(&mut decoder, &frame).unwrap(),
                    expected,
                    "constant sparse exact pixels V={decom_v} H={height} threads={threads}"
                );
                let scratch = decoder.scratch.as_ref().unwrap();
                assert_eq!(scratch.coeff.first_precinct, 0);
                for line in 0..decoder.pi.precincts_line_num as usize {
                    for c in 0..(decoder.pi.comps_num - decoder.pi.sd) as usize {
                        let mask = scratch.coeff.nz[line * 4 + c];
                        assert_ne!(
                            mask & 1,
                            0,
                            "constant low band must remain active V={decom_v} H={height} line={line} c={c}"
                        );
                        for b in 1..decoder.pi.components[c].bands_num as usize {
                            for y in 0..decoder.pi.components[c].bands[b].height_lines_num as usize
                            {
                                assert_eq!(
                                    mask & (1u64 << (4 * b + y)),
                                    0,
                                    "constant high band must be sparse V={decom_v} H={height} line={line} c={c} b={b} y={y} mask={mask:#x}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn striped_sparse_and_dense_rows_match_c_across_ring_reuse() {
    for decom_v in 0..=2 {
        for height in [17u32, 33, 65] {
            for threads in [1usize, 4] {
                let mut encoder = EncoderSession::new(EncoderSessionConfig {
                    width: 128,
                    height,
                    bit_depth: 8,
                    format: ColourFormat::Yuv444,
                    decom_h: 2,
                    decom_v,
                    slice_height: 16,
                    lossless: true,
                    threads,
                    ..Default::default()
                })
                .unwrap();
                let input_layout = encoder.layout();
                let strides = input_layout.planes.map(|p| p.width as usize + 7);
                let input: [Vec<u8>; 4] = core::array::from_fn(|c| {
                    let plane = input_layout.planes[c];
                    let mut data = vec![0xa5; strides[c] * plane.height as usize];
                    for y in 0..plane.height as usize {
                        let row = &mut data[y * strides[c]..y * strides[c] + plane.width as usize];
                        if (y / 4) % 2 == 0 {
                            row.fill([37, 91, 143, 0][c]);
                        } else {
                            for (x, v) in row.iter_mut().enumerate() {
                                *v = (x as u32 * 37 + y as u32 * 11 + c as u32 * 17) as u8;
                            }
                        }
                    }
                    data
                });
                let frame = encoder
                    .encode(PlanesRef::U8(core::array::from_fn(|c| {
                        (input[c].as_slice(), strides[c])
                    })))
                    .unwrap()
                    .data;
                let expected = zenjpegxs_cref::decode(&frame, 1, false, 0, false, 7)
                    .unwrap()
                    .planes;
                let mut decoder = Decoder::new(
                    &frame,
                    DecoderConfig {
                        threads,
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(
                    decode(&mut decoder, &frame).unwrap(),
                    expected,
                    "striped exact pixels V={decom_v} H={height} threads={threads}"
                );
                if decom_v != 0 {
                    let scratch = decoder.scratch.as_ref().unwrap();
                    let high = if decom_v == 1 {
                        2 + 1
                    } else {
                        decoder.pi.components[0].bands_num as usize - 2
                    };
                    let mut sparse = 0;
                    let mut active = 0;
                    for line in 0..decoder.pi.precincts_line_num as usize {
                        let mask = scratch.coeff.nz[line * 4];
                        let rows = if decom_v == 1 { 1 } else { 2 };
                        for row in 0..rows {
                            let either = (mask & (1u64 << (4 * high + row)) != 0)
                                || (mask & (1u64 << (4 * (high + 1) + row)) != 0);
                            if either {
                                active += 1;
                            } else {
                                sparse += 1;
                            }
                        }
                    }
                    assert!(
                        sparse != 0 && active != 0,
                        "striped input must exercise both ring states V={decom_v} H={height}: sparse={sparse} active={active}"
                    );
                }
            }
        }
    }
}

#[test]
fn parallel_slice_rows_match_c_at_delayed_boundaries() {
    let mut cases = 0;
    for height in [8, 9, 16, 17, 33, 65] {
        for decom_v in 0..=2 {
            for slice_precincts in [1, 2, 4] {
                for depth in [8, 12] {
                    for rct in [false, true] {
                        let mut encoder = EncoderSession::new(EncoderSessionConfig {
                            width: 128,
                            height,
                            bit_depth: depth,
                            bpp_numerator: 16,
                            decom_v,
                            slice_height: slice_precincts << decom_v,
                            format: ColourFormat::Rgb,
                            color_transform: rct,
                            threads: 1,
                            ..Default::default()
                        })
                        .unwrap();
                        let first = encode(&mut encoder, 17);
                        let changed = encode(&mut encoder, 307);
                        for proxy_id in 0..=decom_v {
                            let proxy = [ProxyMode::Full, ProxyMode::Half, ProxyMode::Quarter]
                                [proxy_id as usize];
                            for msb in [false, true] {
                                let mut decoder = Decoder::new(
                                    &first,
                                    DecoderConfig {
                                        proxy,
                                        threads: 4,
                                        msb_aligned: msb,
                                        output_format: crate::decoder::DecoderOutputFormat::Planar,
                                    },
                                )
                                .unwrap();
                                for stream in [&first, &changed, &first] {
                                    let expected = zenjpegxs_cref::decode(
                                        stream,
                                        1,
                                        false,
                                        proxy_id as u32,
                                        msb,
                                        7,
                                    )
                                    .unwrap();
                                    // Leave no last-row padding: splitting row spans must never
                                    // require a full height*stride allocation from the caller.
                                    let actual = decode_rows(&mut decoder, stream, true).unwrap();
                                    for c in 0..expected.count {
                                        assert_eq!(
                                            actual[c],
                                            expected.planes[c][..actual[c].len()],
                                            "h={height} v={decom_v} slice={slice_precincts} depth={depth} rct={rct} proxy={proxy_id} msb={msb} plane={c}"
                                        );
                                    }
                                }
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 864);
}
