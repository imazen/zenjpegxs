//! Incremental slice reconstruction controls using the existing numerical body.
use super::*;
use crate::{ColourFormat, EncoderSession, EncoderSessionConfig};
use alloc::vec;

#[test]
fn slice_reconstruction_needs_only_current_slice_and_two_previous_precincts() {
    for vertical in 0..=2 {
        for height in [4, 5, 17, 32, 33, 97] {
            for rct in [false, true] {
                let cfg = EncoderSessionConfig {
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
                let mut encoder = EncoderSession::new(cfg.clone()).unwrap();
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
                coeff.data =
                    Aligned::zeroed(coeff.stride * (pi.precincts_per_slice as usize + 2)).unwrap();
                coeff.nz = vec![!0u64; (pi.precincts_per_slice as usize + 2) * 4];
                let mut precincts: Vec<_> = (0..=pi.precincts_col_num)
                    .map(|_| DecPrecinct::new(pi).unwrap())
                    .collect();
                let mut state =
                    Reconstruction::new(pi, decoder.rct_precinct, decoder.output_v210()).unwrap();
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
                        &mut coeff.nz[offset * 4..(offset + count) * 4],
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
                    let nz_start = (next - retain - coeff.first_precinct) * 4;
                    coeff.nz.copy_within(nz_start..nz_start + retain * 4, 0);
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
            // EncoderSession-supported source plan; grayscale decode uses separate fixtures.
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
                for (depth, threads, batch_size) in [
                    (8, 1, 1),
                    (10, 1, 1),
                    (12, 1, 1),
                    (14, 1, 1),
                    (8, 4, 4),
                    (10, 4, 4),
                    (12, 4, 4),
                    (14, 4, 4),
                ] {
                    let cfg = EncoderSessionConfig {
                        width: 128,
                        height,
                        bit_depth: depth,
                        format,
                        color_transform: rct,
                        decom_v: vertical,
                        slice_height: 16,
                        bpp_numerator: 8,
                        slice_packetization: true,
                        threads,
                        ..Default::default()
                    };
                    let mut encoder = EncoderSession::new(cfg).unwrap();
                    let mut modes = vec![(ProxyMode::Full, 0, false), (ProxyMode::Full, 0, true)];
                    let proxy_levels = vertical - u8::from(format == ColourFormat::Yuv420);
                    if proxy_levels >= 1 {
                        modes.extend([(ProxyMode::Half, 1, false), (ProxyMode::Half, 1, true)]);
                    }
                    if proxy_levels >= 2 {
                        modes.extend([
                            (ProxyMode::Quarter, 2, false),
                            (ProxyMode::Quarter, 2, true),
                        ]);
                    }
                    for (proxy, proxy_id, msb) in modes {
                        let mut session = None;
                        for seed in [19, 23, 19] {
                            let input =
                                crate::test_input::TestInput::new(encoder.layout(), seed, false);
                            let frame = encoder.encode(input.planes()).unwrap();
                            let expected =
                                zenjpegxs_cref::decode(&frame.data, 1, false, proxy_id, msb, 7)
                                    .unwrap()
                                    .planes;
                            let header = &frame.data[frame.packets[0].clone()];
                            let decoder = session.get_or_insert_with(|| {
                                crate::PacketDecoder::new(
                                    header,
                                    DecoderConfig {
                                        threads,
                                        proxy,
                                        msb_aligned: msb,
                                        output_format: crate::decoder::DecoderOutputFormat::Planar,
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
                            let mut slice = 0;
                            while slice + 1 < frame.packets.len() {
                                let n = if slice == 0 {
                                    1
                                } else {
                                    batch_size.min(frame.packets.len() - 1 - slice)
                                };
                                let packets: Vec<&[u8]> = frame.packets[1 + slice..1 + slice + n]
                                    .iter()
                                    .map(|r| &frame.data[r.clone()])
                                    .collect();
                                let rows = decoder.rows_for_packets(n).unwrap();
                                let mut strips: [Vec<u16>; 4] = core::array::from_fn(|c| {
                                    vec![
                                        0xa5a5;
                                        strides[c] * (rows[c].end - rows[c].start) as usize
                                    ]
                                });
                                let complete = if depth == 8 {
                                    let mut bytes: [Vec<u8>; 4] =
                                        core::array::from_fn(|c| vec![0xa5; strips[c].len()]);
                                    let [a, b, c, d] = bytes.each_mut().map(Vec::as_mut_slice);
                                    let result = decoder
                                        .decode_packets_raw(
                                            &packets,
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
                                        .decode_packets_raw(
                                            &packets,
                                            PlanesMut::U16([
                                                (a, strides[0]),
                                                (b, strides[1]),
                                                (c, strides[2]),
                                                (d, strides[3]),
                                            ]),
                                        )
                                        .unwrap()
                                };
                                assert_eq!(complete, slice + n + 1 == frame.packets.len());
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
                                        expected[c]
                                            [first * scale..first * scale + strip_bytes.len()],
                                        "rows already delivered must match C before later packets are available"
                                    );
                                }
                                slice += n;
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
}

#[test]
fn concatenated_frame_demux_preserves_packets_under_chunking_and_backpressure() {
    let cfg = EncoderSessionConfig {
        width: 128,
        height: 97,
        bit_depth: 8,
        format: ColourFormat::Rgb,
        slice_packetization: true,
        bpp_numerator: 8,
        threads: 1,
        ..Default::default()
    };
    let mut encoder = EncoderSession::new(cfg).unwrap();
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

#[test]
fn concatenated_lossless_frames_and_unspecified_lcod_preserve_framing() {
    let mut encoder = EncoderSession::new(EncoderSessionConfig {
        width: 128,
        height: 33,
        bit_depth: 10,
        format: ColourFormat::Rgb,
        lossless: true,
        threads: 1,
        ..Default::default()
    })
    .unwrap();
    let mut wire = Vec::new();
    let mut expected = Vec::new();
    for (seed, zero_lcod) in [(19, false), (23, true), (19, false), (23, true)] {
        let input = crate::test_input::TestInput::new(encoder.layout(), seed, false);
        let mut bytes = encoder.encode(input.planes()).unwrap().data;
        let gold = zenjpegxs_cref::decode(&bytes, 1, false, 0, false, 7)
            .unwrap()
            .planes;
        if zero_lcod {
            bytes[12..16].fill(0);
        }
        assert_eq!(
            zenjpegxs_cref::decode(&bytes, 1, false, 0, false, 7)
                .unwrap()
                .planes,
            gold
        );
        wire.extend_from_slice(&bytes);
        expected.push(bytes);
    }
    for chunk in [1, 7, 1024, usize::MAX] {
        let mut framer = crate::PacketFramer::new(wire.len());
        let mut at = 0;
        let mut frame = Vec::new();
        let mut decoded = Vec::new();
        while at < wire.len() {
            let end = at.saturating_add(chunk).min(wire.len());
            let used = framer.feed(&wire[at..end]).unwrap();
            at += used;
            if let Some((kind, packet)) = framer.packet() {
                frame.extend_from_slice(packet);
                if let crate::PacketKind::Header = kind {
                    assert!(matches!(
                        crate::PacketDecoder::new(
                            packet,
                            DecoderConfig {
                                threads: 1,
                                ..Default::default()
                            }
                        ),
                        Err(e) if matches!(e.error(), Error::BadParameter)
                    ));
                }
                let last = matches!(kind, crate::PacketKind::Slice { last: true });
                framer.advance().unwrap();
                if last {
                    decoded.push(core::mem::take(&mut frame));
                }
            } else {
                assert!(used > 0);
            }
        }
        framer.finish().unwrap();
        assert_eq!(decoded, expected, "chunk={chunk}");
    }
}

#[test]
fn marker_bytes_inside_comments_do_not_split_frames() {
    let mut encoder = EncoderSession::new(EncoderSessionConfig {
        width: 128,
        height: 33,
        bit_depth: 8,
        format: ColourFormat::Rgb,
        bpp_numerator: 8,
        slice_packetization: true,
        threads: 1,
        ..Default::default()
    })
    .unwrap();
    let input = crate::test_input::TestInput::new(encoder.layout(), 19, false);
    let frame = encoder.encode(input.planes()).unwrap();
    let expected = zenjpegxs_cref::decode(&frame.data, 1, false, 0, false, 7)
        .unwrap()
        .planes;
    let mut comment = header::COM.to_be_bytes().to_vec();
    comment.extend_from_slice(&14u16.to_be_bytes());
    for marker in [
        header::SOC,
        header::EOC,
        header::SLH,
        header::PIH,
        header::CAP,
        header::WGT,
    ] {
        comment.extend_from_slice(&marker.to_be_bytes());
    }
    let mut bytes = frame.data.clone();
    bytes.splice(frame.packets[0].end..frame.packets[0].end, comment);
    let size = u32::try_from(bytes.len()).unwrap();
    bytes[12..16].copy_from_slice(&size.to_be_bytes());
    assert_eq!(
        zenjpegxs_cref::decode(&bytes, 1, false, 0, false, 7)
            .unwrap()
            .planes,
        expected
    );
    let mut framer = crate::PacketFramer::new(bytes.len());
    let mut at = 0;
    let mut packets = Vec::new();
    while at < bytes.len() {
        let n = framer.feed(&bytes[at..at + 1]).unwrap();
        at += n;
        if let Some((kind, packet)) = framer.packet() {
            packets.push((kind, packet.to_vec()));
            framer.advance().unwrap();
        } else {
            assert!(n > 0);
        }
    }
    framer.finish().unwrap();
    assert_eq!(packets.len(), frame.packets.len());
    assert_eq!(
        packets
            .iter()
            .flat_map(|(_, p)| p.iter().copied())
            .collect::<Vec<_>>(),
        bytes
    );
}

#[test]
fn padded_coefficient_bands_start_on_cache_lines() {
    for width in [129, 257, 1919] {
        for vertical in 0..=2 {
            for sx in [[1; 4], [1, 2, 2, 1]] {
                let pi = Pi::compute(
                    false, 3, 4, 8, width, 17, 3, vertical, 0, &sx, &[1; 4], 0, 8,
                )
                .unwrap();
                let coefficients = Coefficients::new(&pi).unwrap();
                assert_eq!(coefficients.stride % 32, 0);
                for c in 0..3 {
                    for b in 0..pi.components[c].bands_num as usize {
                        assert_eq!(coefficients.offsets[c][b] % 32, 0);
                        for idx in 0..pi.precincts_line_num as usize {
                            let band = coefficients.bands(&pi, c, idx)[b];
                            assert_eq!(band.as_ptr().addr() % 64, 0);
                        }
                    }
                }
            }
        }
    }
}
