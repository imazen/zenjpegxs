//! Incremental slice reconstruction controls using the existing numerical body.
use super::*;
use crate::{ColourFormat, Encoder, EncoderConfig};
use alloc::vec;

#[test]
fn slice_reconstruction_needs_only_current_slice_and_two_previous_precincts() {
    for vertical in 0..=2 {
        for height in [4, 5, 17, 32, 33, 97] {
            for rct in [false, true] {
                let cfg = EncoderConfig {
                    width: 128,
                    height,
                    bit_depth: 8,
                    format: ColourFormat::Rgb,
                    color_transform: rct,
                    decom_v: vertical,
                    slice_height: 16,
                    bpp_numerator: 8,
                    slice_packetization: true,
                    threads: 1,
                    ..Default::default()
                };
                let mut encoder = Encoder::new(cfg.clone()).unwrap();
                let input = crate::test_input::TestInput::new(encoder.layout(), 19, false);
                let frame = encoder.encode(input.planes()).unwrap();
                assert_eq!(frame.data, input.oracle(&cfg));
                let expected = zenjpegxs_cref::decode(&frame.data, 1, false, 0, false, 7)
                    .unwrap()
                    .planes;
                let decoder = Decoder::new(
                    &frame.data,
                    DecoderConfig {
                        threads: 1,
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(decoder.header.cpih == 0 || decoder.rct_precinct);
                let pi = &decoder.pi;
                let mut dynamic = HeaderDynamic::default();
                header::get_header(
                    &mut BitReader::new(&frame.data),
                    &mut HeaderConst::default(),
                    &mut dynamic,
                )
                .unwrap();
                let mut coeff = Coefficients::metadata(pi).unwrap();
                coeff.data = zeros(coeff.stride * (pi.precincts_per_slice as usize + 2)).unwrap();
                let mut precincts: Vec<_> = (0..=pi.precincts_col_num)
                    .map(|_| DecPrecinct::new(pi).unwrap())
                    .collect();
                let mut state = Reconstruction::new(pi, decoder.rct_precinct).unwrap();
                let strides = decoder.layout.planes.map(|p| p.width as usize + 7);
                let mut pixels: [Vec<u8>; 4] = core::array::from_fn(|c| {
                    vec![0xa5; strides[c] * decoder.layout.planes[c].height as usize]
                });
                for (slice, packet) in frame.packets[1..].iter().enumerate() {
                    let first = slice * pi.precincts_per_slice as usize;
                    let count = (pi.precincts_line_num as usize - first)
                        .min(pi.precincts_per_slice as usize);
                    let offset = first - coeff.first_precinct;
                    let end = packet.end
                        - if slice + 1 == pi.slice_num as usize {
                            2
                        } else {
                            0
                        };
                    unpack_slice(
                        pi,
                        &dynamic,
                        slice,
                        &frame.data[packet.start..end],
                        &mut coeff.data[offset * coeff.stride..(offset + count) * coeff.stride],
                        coeff.stride,
                        &coeff.offsets,
                        &mut precincts,
                    )
                    .unwrap();
                    let [a, b, c, d] = pixels.each_mut().map(Vec::as_mut_slice);
                    decoder
                        .slices_range(
                            &coeff,
                            &dynamic,
                            slice,
                            slice + 1,
                            &mut Output::new(PlanesMut::U8([
                                (a, strides[0]),
                                (b, strides[1]),
                                (c, strides[2]),
                                (d, strides[3]),
                            ])),
                            &mut state,
                        )
                        .unwrap();
                    let next = first + count;
                    let retain = next.min(2);
                    let start = (next - retain - coeff.first_precinct) * coeff.stride;
                    coeff
                        .data
                        .copy_within(start..start + retain * coeff.stride, 0);
                    coeff.first_precinct = next - retain;
                }
                assert_eq!(pixels, expected, "V={vertical} H={height} RCT={rct}");
            }
        }
    }
}

#[test]
fn packet_decoder_emits_strided_strips_matching_c() {
    for vertical in 0..=2 {
        for height in [4, 32, 98] {
            // Encoder-supported source plan; grayscale decode uses separate fixtures.
            let mut formats = vec![
                (ColourFormat::Rgb, false),
                (ColourFormat::Rgb, true),
                (ColourFormat::Yuv422, false),
                (ColourFormat::Yuv422Alpha, false),
            ];
            if vertical > 0 {
                formats.push((ColourFormat::Yuv420, false));
            }
            for (format, rct) in formats {
                for depth in [8, 12] {
                    let cfg = EncoderConfig {
                        width: 128,
                        height,
                        bit_depth: depth,
                        format,
                        color_transform: rct,
                        decom_v: vertical,
                        slice_height: 16,
                        bpp_numerator: 8,
                        slice_packetization: true,
                        threads: 1,
                        ..Default::default()
                    };
                    let mut encoder = Encoder::new(cfg).unwrap();
                    let mut session = None;
                    for seed in [19, 23, 19] {
                        let input =
                            crate::test_input::TestInput::new(encoder.layout(), seed, false);
                        let frame = encoder.encode(input.planes()).unwrap();
                        let expected = zenjpegxs_cref::decode(&frame.data, 1, false, 0, false, 7)
                            .unwrap()
                            .planes;
                        let header = &frame.data[frame.packets[0].clone()];
                        let decoder = session.get_or_insert_with(|| {
                            crate::PacketDecoder::new(
                                header,
                                DecoderConfig {
                                    threads: 1,
                                    ..Default::default()
                                },
                            )
                            .unwrap()
                        });
                        decoder.start_frame(header).unwrap();
                        let layout = decoder.layout();
                        let strides = layout.planes.map(|p| p.width as usize + 7);
                        let mut pixels: [Vec<u16>; 4] = core::array::from_fn(|c| {
                            vec![0xa5a5; strides[c] * layout.planes[c].height as usize]
                        });
                        for (slice, range) in frame.packets[1..].iter().enumerate() {
                            let rows = decoder.rows();
                            let mut strips: [Vec<u16>; 4] = core::array::from_fn(|c| {
                                vec![0xa5a5; strides[c] * (rows[c].end - rows[c].start) as usize]
                            });
                            let complete = if depth == 8 {
                                let mut bytes: [Vec<u8>; 4] =
                                    core::array::from_fn(|c| vec![0xa5; strips[c].len()]);
                                let [a, b, c, d] = bytes.each_mut().map(Vec::as_mut_slice);
                                let result = decoder
                                    .decode_packet(
                                        &frame.data[range.clone()],
                                        PlanesMut::U8([
                                            (a, strides[0]),
                                            (b, strides[1]),
                                            (c, strides[2]),
                                            (d, strides[3]),
                                        ]),
                                    )
                                    .unwrap();
                                strips = bytes.map(|v| v.into_iter().map(u16::from).collect());
                                result
                            } else {
                                let [a, b, c, d] = strips.each_mut().map(Vec::as_mut_slice);
                                decoder
                                    .decode_packet(
                                        &frame.data[range.clone()],
                                        PlanesMut::U16([
                                            (a, strides[0]),
                                            (b, strides[1]),
                                            (c, strides[2]),
                                            (d, strides[3]),
                                        ]),
                                    )
                                    .unwrap()
                            };
                            assert_eq!(complete, slice + 2 == frame.packets.len());
                            for c in 0..layout.plane_count as usize {
                                let first = rows[c].start as usize * strides[c];
                                pixels[c][first..first + strips[c].len()]
                                    .copy_from_slice(&strips[c]);
                                let strip_bytes: Vec<u8> = if depth == 8 {
                                    strips[c].iter().map(|&v| v as u8).collect()
                                } else {
                                    strips[c].iter().flat_map(|v| v.to_ne_bytes()).collect()
                                };
                                let scale = if depth == 8 { 1 } else { 2 };
                                assert_eq!(
                                    strip_bytes,
                                    expected[c][first * scale..first * scale + strip_bytes.len()],
                                    "rows already delivered must match C before later packets are available"
                                );
                            }
                        }
                        let actual: [Vec<u8>; 4] = pixels.map(|v| {
                            if depth == 8 {
                                v.into_iter().map(|x| x as u8).collect()
                            } else {
                                v.into_iter().flat_map(u16::to_ne_bytes).collect()
                            }
                        });
                        assert_eq!(
                            actual, expected,
                            "V={vertical} H={height} RCT={rct} depth={depth} seed={seed}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn concatenated_frame_demux_preserves_packets_under_chunking_and_backpressure() {
    let cfg = EncoderConfig {
        width: 128,
        height: 97,
        bit_depth: 8,
        format: ColourFormat::Rgb,
        slice_packetization: true,
        bpp_numerator: 8,
        threads: 1,
        ..Default::default()
    };
    let mut encoder = Encoder::new(cfg).unwrap();
    let mut wire = Vec::new();
    let mut expected = Vec::new();
    for seed in [19, 23, 19] {
        let input = crate::test_input::TestInput::new(encoder.layout(), seed, false);
        let frame = encoder.encode(input.planes()).unwrap();
        for (i, r) in frame.packets.iter().enumerate() {
            expected.push((
                if i == 0 {
                    crate::PacketKind::Header
                } else {
                    crate::PacketKind::Slice {
                        last: i + 1 == frame.packets.len(),
                    }
                },
                frame.data[r.clone()].to_vec(),
            ));
        }
        wire.extend_from_slice(&frame.data);
    }
    for chunk in [1, 2, 3, 5, 6, 7, 31, 1024, usize::MAX] {
        let mut framer = crate::PacketFramer::new(wire.len());
        let mut actual = Vec::new();
        let mut at = 0;
        while at < wire.len() {
            let end = at.saturating_add(chunk).min(wire.len());
            let used = framer.feed(&wire[at..end]).unwrap();
            at += used;
            if let Some((kind, packet)) = framer.packet() {
                actual.push((kind, packet.to_vec()));
                assert_eq!(framer.feed(&wire[at..end]).unwrap(), 0);
                assert_eq!(framer.packet().unwrap().1, actual.last().unwrap().1);
                framer.advance().unwrap();
            } else {
                assert!(used > 0);
            }
        }
        framer.finish().unwrap();
        assert_eq!(actual, expected, "chunk={chunk}");
    }
    for end in 1..wire.len() {
        let mut framer = crate::PacketFramer::new(wire.len());
        let mut at = 0;
        while at < end {
            at += framer.feed(&wire[at..end]).unwrap();
            if framer.packet().is_some() {
                framer.advance().unwrap();
            }
        }
        let result = framer.finish();
        let boundary = wire.len() / 3;
        assert_eq!(
            result.is_ok(),
            end == boundary || end == boundary * 2,
            "truncation={end}"
        );
    }
}
