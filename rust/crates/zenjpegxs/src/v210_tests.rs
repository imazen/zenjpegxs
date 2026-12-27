use crate::{
    ColourFormat, CpuProfile, Decoder, DecoderConfig, DecoderOutputFormat, EncoderSession,
    EncoderSessionConfig, Error, ImageRef, PacketDecoder, PlanesMut, PlanesRef, ProxyMode, v210,
};
use alloc::{vec, vec::Vec};

fn planar_input(width: usize, height: usize) -> (Vec<u16>, Vec<u16>, Vec<u16>) {
    let mut y = vec![0u16; width * height];
    let mut cb = vec![0u16; width / 2 * height];
    let mut cr = vec![0u16; width / 2 * height];
    for row in 0..height {
        for x in 0..width {
            y[row * width + x] = ((x * 37 + row * 101 + (x * row) % 29) & 1023) as u16;
        }
        for x in 0..width / 2 {
            cb[row * width / 2 + x] = ((x * 67 + row * 53 + 311) & 1023) as u16;
            cr[row * width / 2 + x] = ((x * 89 + row * 43 + 701) & 1023) as u16;
        }
    }
    (y, cb, cr)
}

fn pack_input(
    y: &[u16],
    cb: &[u16],
    cr: &[u16],
    width: usize,
    height: usize,
    stride: usize,
) -> Vec<u8> {
    let row_bytes = v210::line_bytes(width as u32);
    let mut packed = vec![0xa5u8; stride * height];
    for row in 0..height {
        let at = row * stride;
        v210::pack_line(
            &y[row * width..(row + 1) * width],
            &cb[row * width / 2..(row + 1) * width / 2],
            &cr[row * width / 2..(row + 1) * width / 2],
            width,
            &mut packed[at..at + row_bytes],
        );
    }
    packed
}

fn session_config(
    width: u32,
    height: u32,
    format: ColourFormat,
    decom_v: u8,
    threads: usize,
) -> EncoderSessionConfig {
    EncoderSessionConfig {
        width,
        height,
        bit_depth: 10,
        format,
        bpp_numerator: 8,
        decom_v,
        decom_h: 2,
        slice_height: 16,
        threads,
        slice_packetization: true,
        ..Default::default()
    }
}

#[test]
fn v210_input_encodes_identically_to_planar_yuv422() {
    for width in [32usize, 34, 36] {
        for decom_v in [0, 1, 2] {
            for threads in [1, 4] {
                let height = 33usize;
                let (y, cb, cr) = planar_input(width, height);
                let planar_cfg = session_config(
                    width as u32,
                    height as u32,
                    ColourFormat::Yuv422,
                    decom_v,
                    threads,
                );
                let planes =
                    PlanesRef::U16([(&y, width), (&cb, width / 2), (&cr, width / 2), (&[], 0)]);
                let expected = EncoderSession::new(planar_cfg.clone())
                    .unwrap()
                    .encode(planes)
                    .unwrap()
                    .data;
                let oracle = zenjpegxs_cref::encode(
                    &crate::oracle_config::c_config(&planar_cfg, false, 1),
                    &[&y[..], &cb[..], &cr[..], &[]].map(|p| bytemuck::cast_slice(p).to_vec()),
                    [width as u32, width as u32 / 2, width as u32 / 2, 0],
                )
                .unwrap();
                assert!(
                    expected == oracle,
                    "reference width={width} v={decom_v} threads={threads}"
                );

                let row_bytes = v210::line_bytes(width as u32);
                let stride = row_bytes + 13;
                let packed = pack_input(&y, &cb, &cr, width, height, stride);
                let v210_cfg = session_config(
                    width as u32,
                    height as u32,
                    ColourFormat::PackedV210,
                    decom_v,
                    threads,
                );
                let image =
                    ImageRef::from_v210(width as u32, height as u32, &packed, stride).unwrap();
                assert_eq!(image.layout().plane_count, 1);
                let actual = EncoderSession::new(v210_cfg.clone())
                    .unwrap()
                    .encode(PlanesRef::V210((&packed, stride)))
                    .unwrap()
                    .data;
                assert_eq!(
                    actual, expected,
                    "width={width} v={decom_v} threads={threads}"
                );

                let mut direct = EncoderSession::new(session_config(
                    width as u32,
                    height as u32,
                    ColourFormat::PackedV210,
                    decom_v,
                    threads,
                ))
                .unwrap();
                assert_eq!(direct.layout().format, ColourFormat::PackedV210);
                let mut packets = direct.packets(image.planes()).unwrap();
                let mut streamed = Vec::new();
                while let Some(packet) = packets.next_packet().unwrap() {
                    streamed.extend_from_slice(packet);
                }
                assert!(
                    streamed == expected,
                    "V210 packets width={width} v={decom_v} threads={threads}"
                );
                let mut typed = crate::EncoderConfig::from_native_for_test(v210_cfg)
                    .job()
                    .encoder()
                    .unwrap();
                let native = typed
                    .encode_v210(width as u32, height as u32, &packed, stride)
                    .unwrap();
                assert_eq!(native.data, expected);
                let mut packets = typed
                    .packets_v210(width as u32, height as u32, &packed, stride)
                    .unwrap();
                for range in native.packets {
                    assert_eq!(packets.next_packet().unwrap().unwrap(), &expected[range]);
                }
                assert!(packets.next_packet().unwrap().is_none());
            }
        }
    }
}

#[test]
fn v210_input_rejects_unsupported_contracts() {
    for (depth, profile, msb) in [
        (8, CpuProfile::LowLatency, false),
        (12, CpuProfile::LowLatency, false),
        (10, CpuProfile::LowCpu, false),
        (10, CpuProfile::LowLatency, true),
    ] {
        let cfg = EncoderSessionConfig {
            width: 32,
            height: 16,
            bit_depth: depth,
            format: ColourFormat::PackedV210,
            cpu_profile: profile,
            msb_aligned: msb,
            ..Default::default()
        };
        assert!(matches!(
            EncoderSession::new(cfg),
            Err(e) if matches!(e.error(), Error::BadParameter)
        ));
    }
    let cfg = EncoderSessionConfig {
        width: 31,
        height: 16,
        bit_depth: 10,
        format: ColourFormat::PackedV210,
        ..Default::default()
    };
    assert!(matches!(
        EncoderSession::new(cfg),
        Err(e) if matches!(e.error(), Error::BadParameter)
    ));
}

fn decode_v210_case(width: usize, height: usize, decom_v: u8, threads: usize) {
    let (y, cb, cr) = planar_input(width, height);
    let cfg = session_config(
        width as u32,
        height as u32,
        ColourFormat::Yuv422,
        decom_v,
        threads,
    );
    let stream = EncoderSession::new(cfg)
        .unwrap()
        .encode(PlanesRef::U16([
            (&y, width),
            (&cb, width / 2),
            (&cr, width / 2),
            (&[], 0),
        ]))
        .unwrap()
        .data;

    let mut planar_decoder = Decoder::new(
        &stream,
        DecoderConfig {
            threads,
            ..Default::default()
        },
    )
    .unwrap();
    let layout = planar_decoder.layout();
    assert_eq!(layout.format, ColourFormat::Yuv422);
    let mut py = vec![0u16; width * height];
    let mut pcb = vec![0u16; width / 2 * height];
    let mut pcr = vec![0u16; width / 2 * height];
    planar_decoder
        .decode_raw(
            &stream,
            PlanesMut::U16([
                (&mut py, width),
                (&mut pcb, width / 2),
                (&mut pcr, width / 2),
                (&mut [], 0),
            ]),
        )
        .unwrap();

    let row_bytes = v210::line_bytes(width as u32);
    let stride = row_bytes + 19;
    let expected = pack_input(&py, &pcb, &pcr, width, height, stride);
    let mut actual = vec![0xa5u8; stride * height];
    let mut packed_decoder = Decoder::new(
        &stream,
        DecoderConfig {
            output_format: DecoderOutputFormat::PackedV210,
            threads,
            ..Default::default()
        },
    )
    .unwrap();
    let packed_layout = packed_decoder.layout();
    assert_eq!(packed_layout.format, ColourFormat::PackedV210);
    assert_eq!(packed_layout.plane_count, 1);
    packed_decoder
        .decode_raw(&stream, PlanesMut::V210((&mut actual, stride)))
        .unwrap();
    assert_eq!(
        actual, expected,
        "width={width} v={decom_v} threads={threads}"
    );
}

#[test]
fn v210_output_matches_independently_packed_planar_decode() {
    for width in [32usize, 34, 36] {
        for decom_v in [0, 1, 2] {
            for threads in [1, 4] {
                decode_v210_case(width, 33, decom_v, threads);
            }
        }
    }
}

#[test]
fn v210_output_rejects_unsupported_streams_and_storage() {
    let width = 32usize;
    let height = 16usize;
    let (y, cb, cr) = planar_input(width, height);
    for (format, depth) in [(ColourFormat::Yuv444, 10), (ColourFormat::Yuv422, 12)] {
        let cfg = EncoderSessionConfig {
            width: width as u32,
            height: height as u32,
            bit_depth: depth,
            format,
            bpp_numerator: 8,
            decom_h: 2,
            threads: 1,
            ..Default::default()
        };
        let planes = if format == ColourFormat::Yuv422 {
            PlanesRef::U16([(&y, width), (&cb, width / 2), (&cr, width / 2), (&[], 0)])
        } else {
            PlanesRef::U16([(&y, width), (&y, width), (&y, width), (&[], 0)])
        };
        let stream = EncoderSession::new(cfg)
            .unwrap()
            .encode(planes)
            .unwrap()
            .data;
        assert!(matches!(
            Decoder::new(
                &stream,
                DecoderConfig {
                    output_format: DecoderOutputFormat::PackedV210,
                    threads: 1,
                    ..Default::default()
                },
            ),
            Err(e) if matches!(e.error(), Error::BadParameter)
        ));
    }
}

#[test]
fn v210_packet_decode_matches_frame_decode_and_session_reuses() {
    let width = 34usize;
    let height = 33usize;
    let threads = 4usize;
    let (y, cb, cr) = planar_input(width, height);
    let frame = EncoderSession::new(session_config(
        width as u32,
        height as u32,
        ColourFormat::Yuv422,
        2,
        threads,
    ))
    .unwrap()
    .encode(PlanesRef::U16([
        (&y, width),
        (&cb, width / 2),
        (&cr, width / 2),
        (&[], 0),
    ]))
    .unwrap();
    assert!(frame.packets.len() > 2);

    let row_bytes = v210::line_bytes(width as u32);
    let stride = row_bytes + 11;
    let mut expected = vec![0xa5u8; stride * height];
    Decoder::new(
        &frame.data,
        DecoderConfig {
            output_format: DecoderOutputFormat::PackedV210,
            threads,
            ..Default::default()
        },
    )
    .unwrap()
    .decode_v210(&frame.data, &mut expected, stride)
    .unwrap();

    let header = &frame.data[frame.packets[0].clone()];
    let mut packet_decoder = PacketDecoder::new(
        header,
        DecoderConfig {
            output_format: DecoderOutputFormat::PackedV210,
            threads,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(packet_decoder.layout().format, ColourFormat::PackedV210);

    for round in 0..2 {
        let mut actual = vec![0xa5u8; stride * height];
        let mut completed = false;
        for range in &frame.packets[1..] {
            let rows = packet_decoder.rows();
            let strip_rows = (rows[0].end - rows[0].start) as usize;
            let mut strip = vec![0x5au8; stride * strip_rows];
            let complete = packet_decoder
                .decode_packets_v210(&[&frame.data[range.clone()]], &mut strip, stride)
                .unwrap();
            for row in 0..strip_rows {
                let dst = (rows[0].start as usize + row) * stride;
                actual[dst..dst + row_bytes]
                    .copy_from_slice(&strip[row * stride..row * stride + row_bytes]);
            }
            completed = complete;
        }
        assert!(completed);
        assert_eq!(actual, expected, "packet round {round}");
        packet_decoder.start_frame(header).unwrap();
    }
}

#[test]
fn v210_proxy_output_matches_planar_and_odd_output_width_rejects() {
    let width = 32usize;
    let height = 32usize;
    let (y, cb, cr) = planar_input(width, height);
    let stream = EncoderSession::new(session_config(
        width as u32,
        height as u32,
        ColourFormat::Yuv422,
        2,
        1,
    ))
    .unwrap()
    .encode(PlanesRef::U16([
        (&y, width),
        (&cb, width / 2),
        (&cr, width / 2),
        (&[], 0),
    ]))
    .unwrap()
    .data;
    for proxy in [ProxyMode::Half, ProxyMode::Quarter] {
        let config = DecoderConfig {
            output_format: DecoderOutputFormat::Planar,
            proxy,
            threads: 1,
            ..Default::default()
        };
        let mut planar_decoder = Decoder::new(&stream, config).unwrap();
        let layout = planar_decoder.layout();
        let out_w = layout.width as usize;
        let out_h = layout.height as usize;
        assert!(out_w.is_multiple_of(2));
        let mut py = vec![0u16; out_w * out_h];
        let mut pcb = vec![0u16; out_w / 2 * out_h];
        let mut pcr = vec![0u16; out_w / 2 * out_h];
        planar_decoder
            .decode_raw(
                &stream,
                PlanesMut::U16([
                    (&mut py, out_w),
                    (&mut pcb, out_w / 2),
                    (&mut pcr, out_w / 2),
                    (&mut [], 0),
                ]),
            )
            .unwrap();
        let row_bytes = v210::line_bytes(out_w as u32);
        let stride = row_bytes + 7;
        let expected = pack_input(&py, &pcb, &pcr, out_w, out_h, stride);
        let mut actual = vec![0xa5u8; stride * out_h];
        Decoder::new(
            &stream,
            DecoderConfig {
                output_format: DecoderOutputFormat::PackedV210,
                proxy,
                threads: 1,
                ..Default::default()
            },
        )
        .unwrap()
        .decode_raw(&stream, PlanesMut::V210((&mut actual, stride)))
        .unwrap();
        assert_eq!(actual, expected, "proxy={proxy:?}");
    }

    // Width 34 decodes at full resolution but half-resolution width 17 cannot
    // represent whole two-pixel chroma pairs in V210.
    let (y, cb, cr) = planar_input(34, 32);
    let stream = EncoderSession::new(session_config(34, 32, ColourFormat::Yuv422, 1, 1))
        .unwrap()
        .encode(PlanesRef::U16([(&y, 34), (&cb, 17), (&cr, 17), (&[], 0)]))
        .unwrap()
        .data;
    assert!(matches!(
        Decoder::new(
            &stream,
            DecoderConfig {
                output_format: DecoderOutputFormat::PackedV210,
                proxy: ProxyMode::Half,
                threads: 1,
                ..Default::default()
            },
        ),
        Err(e) if matches!(e.error(), Error::BadParameter)
    ));
}

#[test]
fn v210_io_rejects_short_strides_and_buffers() {
    let width = 34usize;
    let height = 16usize;
    let row_bytes = v210::line_bytes(width as u32);
    let mut input = vec![0u8; row_bytes * height];
    let cfg = session_config(34, 16, ColourFormat::PackedV210, 1, 1);
    let mut encoder = EncoderSession::new(cfg).unwrap();
    assert!(matches!(
        encoder.encode(PlanesRef::V210((&input, row_bytes - 1))),
        Err(e) if matches!(e.error(), Error::BadParameter)
    ));
    assert!(matches!(
        encoder.encode(PlanesRef::V210((&input[..input.len() - 1], row_bytes))),
        Err(e) if matches!(e.error(), Error::BadParameter)
    ));

    let (y, cb, cr) = planar_input(width, height);
    let stream = EncoderSession::new(session_config(34, 16, ColourFormat::Yuv422, 1, 1))
        .unwrap()
        .encode(PlanesRef::U16([
            (&y, width),
            (&cb, width / 2),
            (&cr, width / 2),
            (&[], 0),
        ]))
        .unwrap()
        .data;
    let mut decoder = Decoder::new(
        &stream,
        DecoderConfig {
            output_format: DecoderOutputFormat::PackedV210,
            threads: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(matches!(
        decoder.decode_raw(&stream, PlanesMut::V210((&mut input, row_bytes - 1))),
        Err(e) if matches!(e.error(), Error::BadParameter)
    ));
    let short_len = input.len() - 1;
    assert!(matches!(
        decoder.decode_raw(
            &stream,
            PlanesMut::V210((&mut input[..short_len], row_bytes)),
        ),
        Err(e) if matches!(e.error(), Error::BadParameter)
    ));
    input.fill(0);
}

#[test]
fn v210_single_packet_decode_matches_whole_frame() {
    let (width, height) = (36usize, 32usize);
    let (y, cb, cr) = planar_input(width, height);
    let mut cfg = session_config(width as u32, height as u32, ColourFormat::Yuv422, 1, 1);
    cfg.slice_height = 16;
    let frame = EncoderSession::new(cfg)
        .unwrap()
        .encode(PlanesRef::U16([
            (&y, width),
            (&cb, width / 2),
            (&cr, width / 2),
            (&[], 0),
        ]))
        .unwrap();

    let row_bytes = v210::line_bytes(width as u32);
    let stride = row_bytes + 8;
    let mut expected = vec![0x5au8; stride * height];
    let dec_cfg = DecoderConfig::new()
        .with_output_format(DecoderOutputFormat::PackedV210)
        .with_threads(1);
    Decoder::new(&frame.data, dec_cfg)
        .unwrap()
        .decode_v210(&frame.data, &mut expected, stride)
        .unwrap();

    let mut actual = vec![0x5au8; stride * height];
    let mut pdec =
        crate::PacketDecoder::new(&frame.data[frame.packets[0].clone()], dec_cfg).unwrap();
    let mut done = false;
    for packet_range in &frame.packets[1..] {
        let rows = pdec.rows()[0].clone();
        let slice = &mut actual[rows.start as usize * stride..rows.end as usize * stride];
        done = pdec
            .decode_packet_v210(&frame.data[packet_range.clone()], slice, stride)
            .unwrap();
    }
    assert!(done);
    assert_eq!(actual, expected);
}
