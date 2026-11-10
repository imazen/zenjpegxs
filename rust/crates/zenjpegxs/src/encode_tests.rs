use crate::{
    ColourFormat, CpuProfile, EncodedFrame, EncoderConfig, EncoderSession, Error, ImageRef,
    PlanesRef, test_input::TestInput,
};
use alloc::vec::Vec;

fn image<'a>(input: &'a TestInput, c: &crate::EncoderSessionConfig) -> ImageRef<'a> {
    ImageRef::new(c.width, c.height, c.bit_depth, c.format, input.planes())
        .unwrap()
        .with_msb_alignment(c.msb_aligned)
        .unwrap()
}

#[test]
fn settings_jobs_and_retained_output_match_c_for_native_formats() {
    for format in [
        ColourFormat::Rgb,
        ColourFormat::Yuv420,
        ColourFormat::Yuv422,
        ColourFormat::Yuv444,
        ColourFormat::FourComponents,
        ColourFormat::Rgba,
        ColourFormat::Yuv422Alpha,
        ColourFormat::PackedYuv444OrRgb,
    ] {
        for depth in [8, 10, 12, 14] {
            for profile in [CpuProfile::LowLatency, CpuProfile::LowCpu] {
                for threads in [1, 4] {
                    for lossless in [false, true] {
                        let options = EncoderConfig::new()
                            .with_target_bits_per_pixel_ratio(8, 1)
                            .with_threads(threads)
                            .with_cpu_profile(profile)
                            .with_lossless(lossless)
                            .with_slice_packetization(!lossless);
                        let cfg = crate::EncoderSessionConfig {
                            width: 128,
                            height: 98,
                            bit_depth: depth,
                            format,
                            bpp_numerator: 8,
                            cpu_profile: profile,
                            threads,
                            lossless,
                            slice_packetization: !lossless,
                            ..Default::default()
                        };
                        if format == ColourFormat::PackedYuv444OrRgb
                            && profile == CpuProfile::LowCpu
                        {
                            assert!(matches!(EncoderSession::new(cfg), Err(Error::BadParameter)));
                            continue;
                        }
                        let layout = EncoderSession::new(cfg.clone()).unwrap().layout();
                        let inputs = [
                            TestInput::new(layout, 17, false),
                            TestInput::new(layout, 307, false),
                        ];
                        let expected = [inputs[0].oracle(&cfg), inputs[1].oracle(&cfg)];
                        let mut encoder = options.clone().job().encoder();
                        assert_eq!(encoder.layout(), None);
                        let mut output = EncodedFrame::default();
                        for i in [0, 1, 0] {
                            let view = image(&inputs[i], &cfg);
                            assert_eq!(view.layout(), layout);
                            encoder.encode_into(view, &mut output).unwrap();
                            assert_eq!(output.data, expected[i], "{cfg:?}");
                            assert_eq!(encoder.layout(), Some(layout));
                        }
                        assert_eq!(
                            options
                                .clone()
                                .encode(image(&inputs[0], &cfg))
                                .unwrap()
                                .data,
                            expected[0]
                        );
                        if !lossless {
                            // Dropping a partly consumed frame must permit a complete retry.
                            {
                                let mut packets = encoder.packets(image(&inputs[1], &cfg)).unwrap();
                                assert!(packets.next_packet().unwrap().is_some());
                                assert!(packets.next_packet().unwrap().is_some());
                            }
                            let mut packets = encoder.packets(image(&inputs[1], &cfg)).unwrap();
                            let mut data = Vec::new();
                            while let Some(packet) = packets.next_packet().unwrap() {
                                data.extend_from_slice(packet);
                            }
                            assert_eq!(data, expected[1]);
                            assert!(packets.next_packet().unwrap().is_none());
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn executor_rebinds_geometry_sampling_precision_and_alignment() {
    let options = EncoderConfig::new()
        .with_target_bits_per_pixel_ratio(8, 1)
        .with_threads(1);
    let mut encoder = options.clone().job().encoder();
    for (width, height, depth, format, msb) in [
        (128, 98, 8, ColourFormat::Rgb, false),
        (64, 48, 8, ColourFormat::Yuv420, false),
        (64, 48, 12, ColourFormat::Yuv422, false),
        (64, 48, 12, ColourFormat::Yuv422, true),
        (64, 48, 12, ColourFormat::Yuv422, false),
        (128, 98, 8, ColourFormat::Rgb, false),
    ] {
        let cfg = crate::EncoderSessionConfig {
            width,
            height,
            bit_depth: depth,
            format,
            bpp_numerator: 8,
            threads: 1,
            msb_aligned: msb,
            ..Default::default()
        };
        let layout = EncoderSession::new(cfg.clone()).unwrap().layout();
        let input = TestInput::new(layout, 103, msb);
        assert_eq!(
            encoder.encode(image(&input, &cfg)).unwrap().data,
            input.oracle(&cfg)
        );
        assert_eq!(encoder.layout(), Some(layout));
    }
}

#[test]
fn failed_admission_clears_output_and_preserves_previous_session() {
    let options = EncoderConfig::new()
        .with_color_transform(true)
        .with_threads(1);
    let plane = alloc::vec![127u8; 64 * 64];
    let planes = [
        (&plane[..], 64),
        (&plane[..], 64),
        (&plane[..], 64),
        (&[][..], 0),
    ];
    let rgb = ImageRef::from_u8(64, 64, ColourFormat::Rgb, planes).unwrap();
    let yuv = ImageRef::from_u8(64, 64, ColourFormat::Yuv444, planes).unwrap();
    let mut encoder = options.clone().job().encoder();
    let expected = options.encode(rgb).unwrap();
    let mut output = encoder.encode(rgb).unwrap();
    let capacity = (output.data.capacity(), output.packets.capacity());
    assert_eq!(
        encoder.encode_into(yuv, &mut output),
        Err(Error::BadParameter)
    );
    assert!(output.data.is_empty() && output.packets.is_empty());
    assert_eq!(
        capacity,
        (output.data.capacity(), output.packets.capacity())
    );
    assert_eq!(encoder.layout(), Some(rgb.layout()));
    encoder.encode_into(rgb, &mut output).unwrap();
    assert_eq!(output.data, expected.data);
    assert!(matches!(encoder.packets(yuv), Err(Error::BadParameter)));
    assert_eq!(encoder.encode(rgb).unwrap().data, expected.data);
}

#[test]
fn image_rejects_invalid_storage_and_preserves_unpadded_last_rows() {
    let p = [0u8; 8 * 3 + 4];
    let padded = [(&p[..], 8), (&p[..], 8), (&p[..], 8), (&[][..], 0)];
    assert!(ImageRef::from_u8(4, 4, ColourFormat::Rgb, padded).is_ok());
    for (width, height, depth, format, storage) in [
        (
            4,
            4,
            8,
            ColourFormat::Rgb,
            PlanesRef::U8([(&p[..27], 8); 4]),
        ),
        (4, 4, 8, ColourFormat::Rgb, PlanesRef::U8([(&p, 3); 4])),
        (
            4,
            4,
            8,
            ColourFormat::Rgb,
            PlanesRef::U8([(&p, usize::MAX); 4]),
        ),
        (4, 4, 12, ColourFormat::Rgb, PlanesRef::U8(padded)),
        (3, 4, 8, ColourFormat::Yuv422, PlanesRef::U8(padded)),
        (4, 3, 8, ColourFormat::Yuv420, PlanesRef::U8(padded)),
        (4, 4, 8, ColourFormat::Rgba, PlanesRef::U8(padded)),
        (
            u32::MAX,
            u32::MAX,
            8,
            ColourFormat::Rgb,
            PlanesRef::U8(padded),
        ),
    ] {
        assert!(matches!(
            ImageRef::new(width, height, depth, format, storage),
            Err(Error::BadParameter)
        ));
    }
    assert!(
        ImageRef::from_u8(4, 4, ColourFormat::Rgb, padded)
            .unwrap()
            .with_msb_alignment(true)
            .is_err()
    );
}

#[test]
fn configs_and_jobs_are_owned_send_sync_and_defaults_encode() {
    fn owned<T: Clone + Send + Sync + 'static>() {}
    owned::<EncoderConfig>();
    owned::<crate::EncodeJob>();
    let p = [128u8; 64 * 64];
    let image = ImageRef::from_u8(
        64,
        64,
        ColourFormat::Rgb,
        [(&p, 64), (&p, 64), (&p, 64), (&[], 0)],
    )
    .unwrap();
    let config = EncoderConfig::new().with_threads(1);
    let cfg = config.bind(image);
    let expected = TestInput::new(EncoderSession::new(cfg.clone()).unwrap().layout(), 3, false);
    // Compare defaults independently against the C oracle with nonconstant input.
    let view = crate::encode_tests::image(&expected, &cfg);
    assert_eq!(config.encode(view).unwrap().data, expected.oracle(&cfg));
}

#[test]
fn numeric_rate_builders_match_exact_c_bytes() {
    let plane = alloc::vec![113u8; 128 * 96];
    let image = ImageRef::from_u8(
        128,
        96,
        ColourFormat::Rgb,
        [(&plane, 128), (&plane, 128), (&plane, 128), (&[], 0)],
    )
    .unwrap();
    for (value, numerator, denominator) in [(4.0, 4, 1), (2.5, 5, 2), (3.75, 15, 4), (2.4, 12, 5)] {
        let exact = EncoderConfig::new()
            .with_threads(1)
            .with_target_bits_per_pixel_ratio(numerator, denominator);
        let cfg = exact.bind(image);
        let input = TestInput::new(
            EncoderSession::new(cfg.clone()).unwrap().layout(),
            113,
            false,
        );
        let view = crate::encode_tests::image(&input, &cfg);
        let expected = input.oracle(&cfg);
        for config in [
            exact,
            EncoderConfig::new()
                .with_threads(1)
                .with_target_bits_per_pixel(value),
            EncoderConfig::new().with_threads(1).with_bpp(value),
        ] {
            assert_eq!(config.encode(view).unwrap().data, expected);
        }
    }
}

#[test]
fn invalid_numeric_rates_are_rejected_and_rounding_is_explicit() {
    let plane = [128u8; 64 * 64];
    let image = ImageRef::from_u8(
        64,
        64,
        ColourFormat::Rgb,
        [(&plane, 64), (&plane, 64), (&plane, 64), (&[], 0)],
    )
    .unwrap();
    for value in [
        0.0,
        -0.0,
        -1.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN_POSITIVE,
        0.0000004,
        u32::MAX as f64 + 1.0,
        5000.000001,
    ] {
        for config in [
            EncoderConfig::new().with_target_bits_per_pixel(value),
            EncoderConfig::new().with_bpp(value),
        ] {
            assert!(
                matches!(
                    config.with_threads(1).encode(image),
                    Err(Error::BadParameter)
                ),
                "{value}"
            );
        }
    }
    for (value, numerator, denominator) in [
        (2.5000004, 5, 2),
        (2.5000006, 2_500_001, 1_000_000),
        (0.000001, 1, 1_000_000),
        (u32::MAX as f64, u32::MAX, 1),
    ] {
        let config = EncoderConfig::new().with_bpp(value);
        assert_eq!(
            (config.bpp_numerator, config.bpp_denominator),
            (numerator, denominator)
        );
    }
    for (numerator, denominator) in [(0, 1), (1, 0)] {
        assert!(matches!(
            EncoderConfig::new()
                .with_threads(1)
                .with_target_bits_per_pixel_ratio(numerator, denominator)
                .encode(image),
            Err(Error::BadParameter)
        ));
    }
}
