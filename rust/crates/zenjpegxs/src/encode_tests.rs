use crate::{
    ColourFormat, CpuProfile, EncodedFrame, EncoderConfig, EncoderSession, EncoderSessionConfig,
    Error, ImageRef, PlanesRef, test_input::TestInput,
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
                            .native_headers()
                            .with_target_bits_per_pixel_ratio(8, 1)
                            .with_threads(threads)
                            .with_cpu_profile(profile)
                            .with_lossless(lossless)
                            .with_output_budget(if lossless {
                                crate::OutputBudget::Automatic
                            } else {
                                crate::OutputBudget::FixedBitsPerPixel(
                                    crate::BitsPerPixel::from_ratio(8, 1).unwrap(),
                                )
                            })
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
                            assert!(matches!(
                                EncoderSession::new(cfg),
                                Err(e) if matches!(e.error(), Error::BadParameter)
                            ));
                            continue;
                        }
                        let layout = EncoderSession::new(cfg.clone()).unwrap().layout();
                        let inputs = [
                            TestInput::new(layout, 17, false),
                            TestInput::new(layout, 307, false),
                        ];
                        let expected = [inputs[0].oracle(&cfg), inputs[1].oracle(&cfg)];
                        let mut encoder = options.clone().job().encoder().unwrap();
                        assert_eq!(encoder.layout(), None);
                        let mut output = EncodedFrame::default();
                        for i in [0, 1, 0] {
                            let view = image(&inputs[i], &cfg);
                            assert_eq!(view.layout(), layout);
                            encoder.encode_image_into(view, &mut output).unwrap();
                            assert_eq!(output.data, expected[i], "{cfg:?}");
                            assert_eq!(encoder.layout(), Some(layout));
                        }
                        assert_eq!(
                            options
                                .clone()
                                .encode_image(image(&inputs[0], &cfg))
                                .unwrap()
                                .data,
                            expected[0]
                        );
                        if !lossless {
                            // Dropping a partly consumed frame must permit a complete retry.
                            {
                                let mut packets =
                                    encoder.image_packets(image(&inputs[1], &cfg)).unwrap();
                                assert!(packets.next_packet().unwrap().is_some());
                                assert!(packets.next_packet().unwrap().is_some());
                            }
                            let mut packets =
                                encoder.image_packets(image(&inputs[1], &cfg)).unwrap();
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
        .native_headers()
        .with_target_bits_per_pixel_ratio(8, 1)
        .with_threads(1);
    let mut encoder = options.clone().job().encoder().unwrap();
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
            encoder.encode_image(image(&input, &cfg)).unwrap().data,
            input.oracle(&cfg)
        );
        assert_eq!(encoder.layout(), Some(layout));
    }
}

#[test]
fn failed_admission_clears_output_and_preserves_previous_session() {
    let options = EncoderConfig::new()
        .native_headers()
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
    let mut encoder = options.clone().job().encoder().unwrap();
    let expected = options.encode_image(rgb).unwrap();
    let mut output = encoder.encode_image(rgb).unwrap();
    let capacity = (output.data.capacity(), output.packets.capacity());
    assert_eq!(
        encoder.encode_image_into(yuv, &mut output),
        crate::error::located(Error::BadParameter)
    );
    assert!(output.data.is_empty() && output.packets.is_empty());
    assert_eq!(
        capacity,
        (output.data.capacity(), output.packets.capacity())
    );
    assert_eq!(encoder.layout(), Some(rgb.layout()));
    encoder.encode_image_into(rgb, &mut output).unwrap();
    assert_eq!(output.data, expected.data);
    assert!(matches!(
        encoder.image_packets(yuv),
        Err(e) if matches!(e.error(), Error::BadParameter)
    ));
    assert_eq!(encoder.encode_image(rgb).unwrap().data, expected.data);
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
            Err(e) if matches!(e.error(), Error::BadParameter)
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
    let config = EncoderConfig::new().native_headers().with_threads(1);
    let cfg = config.bind(image).unwrap();
    let expected = TestInput::new(EncoderSession::new(cfg.clone()).unwrap().layout(), 3, false);
    // Compare defaults independently against the C oracle with nonconstant input.
    let view = crate::encode_tests::image(&expected, &cfg);
    assert_eq!(
        config.encode_image(view).unwrap().data,
        expected.oracle(&cfg)
    );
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
            .native_headers()
            .with_threads(1)
            .with_target_bits_per_pixel_ratio(numerator, denominator);
        let cfg = exact.bind(image).unwrap();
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
                .native_headers()
                .with_threads(1)
                .with_target_bits_per_pixel(value),
            EncoderConfig::new()
                .native_headers()
                .with_threads(1)
                .with_bpp(value),
        ] {
            assert_eq!(config.encode_image(view).unwrap().data, expected);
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
            EncoderConfig::new()
                .native_headers()
                .with_target_bits_per_pixel(value),
            EncoderConfig::new().native_headers().with_bpp(value),
        ] {
            assert!(
                matches!(
                    config.with_threads(1).encode_image(image),
                    Err(e) if matches!(e.error(), Error::BadParameter)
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
        let config = EncoderConfig::new().native_headers().with_bpp(value);
        assert_eq!(
            match config.output_budget().unwrap() {
                crate::OutputBudget::FixedBitsPerPixel(rate) => rate.ratio(),
                _ => panic!("fixed rate expected"),
            },
            (numerator, denominator)
        );
    }
    for (numerator, denominator) in [(0, 1), (1, 0)] {
        assert!(matches!(
            EncoderConfig::new()
                .native_headers()
                .with_threads(1)
                .with_target_bits_per_pixel_ratio(numerator, denominator)
                .encode_image(image),
            Err(e) if matches!(e.error(), Error::BadParameter)
        ));
    }
}

fn declaration(bytes: &[u8]) -> (u16, u16) {
    let mut h = crate::header::HeaderConst::default();
    crate::header::get_header(
        &mut crate::reader::BitReader::new(bytes),
        &mut h,
        &mut crate::header::HeaderDynamic::default(),
    )
    .unwrap();
    (h.ppih as u16, h.plev as u16)
}

#[test]
fn typed_budget_is_authoritative_and_exact_bytes_match_c() {
    use crate::{OutputBudget, Profile, ProfileSelection};
    for depth in [8, 12] {
        for profile in [CpuProfile::LowLatency, CpuProfile::LowCpu] {
            for threads in [1, 4] {
                let cfg = crate::EncoderSessionConfig {
                    width: 128,
                    height: 96,
                    bit_depth: depth,
                    format: ColourFormat::Rgb,
                    bpp_numerator: 16,
                    bpp_denominator: 3,
                    raw_mode_disabled: true,
                    profile_override: 0x4a40,
                    level_override: 8,
                    cpu_profile: profile,
                    threads,
                    ..Default::default()
                };
                let input = TestInput::new(
                    EncoderSession::new(cfg.clone()).unwrap().layout(),
                    37,
                    false,
                );
                let expected = input.oracle(&cfg);
                let options = EncoderConfig::new()
                    .with_bpp(2.0)
                    .with_fixed_frame_bytes(8192)
                    .with_raw_mode_disabled(true)
                    .with_profile(ProfileSelection::Require(Profile::High444_12))
                    .with_threads(threads)
                    .with_cpu_profile(profile);
                assert_eq!(
                    options.output_budget().unwrap(),
                    OutputBudget::FixedFrameBytes(8192)
                );
                let output = options.encode_image(image(&input, &cfg)).unwrap();
                assert_eq!(output.data.len(), 8192);
                assert_eq!(output.data, expected);
                assert_eq!(declaration(&output.data), (0x4a40, 8));
            }
        }
    }
    let config = EncoderConfig::new()
        .with_fixed_frame_bytes(8192)
        .with_bpp(2.5);
    assert!(
        matches!(config.output_budget().unwrap(),OutputBudget::FixedBitsPerPixel(r) if r.ratio()==(5,2))
    );
    assert_eq!(
        EncoderConfig::new()
            .with_bpp(f64::NAN)
            .with_fixed_frame_bytes(8192)
            .output_budget()
            .unwrap(),
        OutputBudget::FixedFrameBytes(8192)
    );
    assert!(
        EncoderConfig::new()
            .with_fixed_frame_bytes(0)
            .job()
            .encoder()
            .is_err()
    );
}

#[test]
fn fidelity_and_explicit_budgets_never_silently_override_each_other() {
    use crate::OutputBudget;
    for config in [
        EncoderConfig::new().with_bpp(4.0).with_lossless(true),
        EncoderConfig::new().with_lossless(true).with_bpp(4.0),
        EncoderConfig::new()
            .with_lossless(true)
            .with_fixed_frame_bytes(8192),
        EncoderConfig::new().without_rate_target(),
    ] {
        assert!(matches!(
            config.job().encoder(),
            Err(e) if matches!(e.error(), Error::UnsupportedConfiguration(_))
        ));
    }
    assert!(
        EncoderConfig::new()
            .with_lossless(true)
            .job()
            .encoder()
            .is_ok()
    );
    assert!(
        EncoderConfig::new()
            .with_lossless(true)
            .without_rate_target()
            .job()
            .encoder()
            .is_ok()
    );
    assert_eq!(
        EncoderConfig::new()
            .with_lossless(true)
            .output_budget()
            .unwrap(),
        OutputBudget::Automatic
    );
    assert!(
        EncoderConfig::new()
            .with_bpp(f64::NAN)
            .with_lossless(true)
            .job()
            .encoder()
            .is_err()
    );
}

#[test]
fn strict_profiles_are_checked_and_unrestricted_is_representable() {
    use crate::{Profile, ProfileSelection};
    let plane = alloc::vec![128u8;128*96];
    let image = ImageRef::from_u8(
        128,
        96,
        ColourFormat::Rgb,
        [(&plane, 128), (&plane, 128), (&plane, 128), (&[], 0)],
    )
    .unwrap();
    let raw = EncoderConfig::new()
        .with_threads(1)
        .encode_image(image)
        .unwrap();
    assert_eq!(declaration(&raw.data).0, Profile::CHigh444_12.codeword());
    let chigh = EncoderConfig::new()
        .with_profile(ProfileSelection::Require(Profile::CHigh444_12))
        .with_threads(1)
        .encode_image(image)
        .unwrap();
    assert_eq!(declaration(&chigh.data).0, Profile::CHigh444_12.codeword());
    assert!(matches!(
        EncoderConfig::new()
            .with_raw_mode_disabled(true)
            .with_profile(ProfileSelection::Require(Profile::CHigh444_12))
            .encode_image(image),
        Err(e) if matches!(e.error(), Error::ConformanceViolation(_))
    ));
    assert!(matches!(
        EncoderConfig::new()
            .with_profile(ProfileSelection::Require(Profile::High444_12))
            .encode_image(image),
        Err(e) if matches!(e.error(), Error::ConformanceViolation(_))
    ));
    let high = EncoderConfig::new()
        .with_raw_mode_disabled(true)
        .with_threads(1)
        .encode_image(image)
        .unwrap();
    assert_eq!(declaration(&high.data).0, Profile::High444_12.codeword());
    let unrestricted = EncoderConfig::new()
        .with_raw_mode_disabled(true)
        .with_profile(ProfileSelection::Unrestricted)
        .with_threads(1)
        .encode_image(image)
        .unwrap();
    assert_eq!(declaration(&unrestricted.data).0, 0);
    let require = EncoderConfig::new()
        .with_raw_mode_disabled(true)
        .with_profile(ProfileSelection::Require(Profile::Main444_12));
    assert!(matches!(
        require.clone().encode_image(image),
        Err(e) if matches!(e.error(), Error::ConformanceViolation(_))
    ));
    assert_eq!(
        declaration(
            &require
                .with_decomposition(5, 1)
                .with_threads(1)
                .encode_image(image)
                .unwrap()
                .data
        )
        .0,
        Profile::Main444_12.codeword()
    );
    let lossless = EncoderConfig::new()
        .with_lossless(true)
        .with_raw_mode_disabled(true)
        .with_threads(1)
        .encode_image(image)
        .unwrap();
    assert_eq!(declaration(&lossless.data).0, Profile::Mls12.codeword());
}

#[test]
fn long_packet_header_signaling_distinguishes_enforced_and_implied_long_headers() {
    fn encode(width: usize, format: ColourFormat) -> (u8, alloc::vec::Vec<u8>) {
        let height = 4usize;
        let planes: [alloc::vec::Vec<u8>; 4] = core::array::from_fn(|c| {
            let n = width * height;
            if c < 4 {
                (0..n).map(|i| ((i * 37 + c * 91) & 255) as u8).collect()
            } else {
                alloc::vec::Vec::new()
            }
        });
        let refs = [
            (&planes[0][..], width),
            (&planes[1][..], width),
            (&planes[2][..], width),
            (&planes[3][..], width),
        ];
        let output = EncoderSession::new(EncoderSessionConfig {
            width: width as u32,
            height: height as u32,
            format,
            bit_depth: 8,
            decom_h: 5,
            decom_v: 0,
            lossless: true,
            threads: 1,
            ..Default::default()
        })
        .and_then(|mut encoder| encoder.encode(crate::PlanesRef::U8(refs)))
        .unwrap();
        let mut h = crate::header::HeaderConst::default();
        let mut d = crate::header::HeaderDynamic::default();
        crate::header::get_header(
            &mut crate::reader::BitReader::new(&output.data),
            &mut h,
            &mut d,
        )
        .unwrap();
        (d.lh, output.data)
    }

    // 4094*4=16376: V0 requires explicit long packet headers, signalled by Lh=1.
    let (lh_enforced, enforced) = encode(4094, ColourFormat::Rgba);
    assert_eq!(lh_enforced, 1);
    zenjpegxs_cref::decode(&enforced, 1, false, 0, false, 0).unwrap();
    // 10918*3=32754: long packet headers are implied by Table C.3, so Lh remains 0.
    let (lh_implied, implied) = encode(10918, ColourFormat::Rgb);
    assert_eq!(lh_implied, 0);
    zenjpegxs_cref::decode(&implied, 1, false, 0, false, 0).unwrap();
    // Ordinary-width V0 streams retain short headers.
    let (lh_short, short) = encode(4094, ColourFormat::Rgb);
    assert_eq!(lh_short, 0);
    zenjpegxs_cref::decode(&short, 1, false, 0, false, 0).unwrap();
}

#[test]
fn level_admission_uses_frame_rate_and_actual_rounded_bytes() {
    use crate::{FrameRate, Level, LevelSelection};
    let mut cfg = crate::EncoderSessionConfig {
        width: 1920,
        height: 1080,
        bit_depth: 8,
        format: ColourFormat::Rgb,
        ..Default::default()
    };
    for (n, d, level) in [
        (60, 1, Level::L2k1),
        (120, 1, Level::L4k1),
        (60000, 1001, Level::L2k1),
    ] {
        assert_eq!(
            LevelSelection::Automatic
                .resolve(&cfg, Some(FrameRate::new(n, d).unwrap()), Some(1_036_800))
                .unwrap(),
            level.codeword() | 6
        );
    }
    assert_eq!(
        LevelSelection::Automatic
            .resolve(&cfg, None, Some(1_036_800))
            .unwrap(),
        6
    );
    assert!(matches!(
        LevelSelection::Require(Level::L2k1).resolve(
            &cfg,
            Some(FrameRate::new(120, 1).unwrap()),
            Some(1_036_800)
        ),
        Err(e) if matches!(e.error(), Error::ConformanceViolation(_))
    ));
    assert!(
        LevelSelection::Require(Level::L2k1)
            .resolve(&cfg, None, None)
            .is_err()
    );
    cfg.width = 3840;
    cfg.height = 2160;
    assert_eq!(
        LevelSelection::Automatic
            .resolve(&cfg, Some(FrameRate::new(60, 1).unwrap()), None)
            .unwrap(),
        Level::L4k2.codeword()
    );
    // Width*height*2 is not byte aligned: the actual 258-byte frame exceeds 2 bpp.
    cfg.width = 1031;
    cfg.height = 1;
    assert_eq!(
        LevelSelection::Automatic
            .resolve(&cfg, None, Some(258))
            .unwrap(),
        4
    );
    assert!(FrameRate::new(0, 1).is_err());
    assert!(FrameRate::new(1, 0).is_err());
    cfg.width = 10240;
    cfg.height = 10240;
    assert!(
        LevelSelection::Automatic
            .resolve(
                &cfg,
                Some(FrameRate::new(u32::MAX, u32::MAX).unwrap()),
                None
            )
            .is_ok()
    );
}

#[test]
fn strict_admission_failure_preserves_reusable_storage_and_prior_session() {
    use crate::{Profile, ProfileSelection};
    let plane = alloc::vec![128u8;128*96];
    let first = ImageRef::from_u8(
        128,
        96,
        ColourFormat::Rgb,
        [(&plane, 128), (&plane, 128), (&plane, 128), (&[], 0)],
    )
    .unwrap();
    let incompatible = ImageRef::from_u8(
        128,
        96,
        ColourFormat::Yuv444,
        [(&plane, 128), (&plane, 128), (&plane, 128), (&[], 0)],
    )
    .unwrap();
    let mut encoder = EncoderConfig::new()
        .with_transform(crate::ColorTransform::ReversibleRgb)
        .with_threads(1)
        .job()
        .encoder()
        .unwrap();
    let mut output = encoder.encode_image(first).unwrap();
    let expected = output.data.clone();
    let capacities = (output.data.capacity(), output.packets.capacity());
    assert!(
        encoder
            .encode_image_into(incompatible, &mut output)
            .is_err()
    );
    assert!(output.data.is_empty() && output.packets.is_empty());
    assert_eq!(
        (output.data.capacity(), output.packets.capacity()),
        capacities
    );
    assert_eq!(encoder.layout(), Some(first.layout()));
    encoder.encode_image_into(first, &mut output).unwrap();
    assert_eq!(output.data, expected);
    let mut rejected = EncoderConfig::new()
        .with_profile(ProfileSelection::Require(Profile::Main444_12))
        .job()
        .encoder()
        .unwrap();
    assert!(matches!(
        rejected.encode_image_into(first, &mut output),
        Err(e) if matches!(e.error(), Error::ConformanceViolation(_))
    ));
    assert!(output.data.is_empty() && output.packets.is_empty());
    assert_eq!(rejected.layout(), None);
}

#[test]
fn independent_c_decoder_accepts_strict_declarations_without_pixel_changes() {
    use crate::ProfileSelection;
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
        for depth in [8, 12, 14] {
            for lossless in [false, true] {
                for raw_disabled in [false, true] {
                    let cfg = crate::EncoderSessionConfig {
                        width: 128,
                        height: 96,
                        format,
                        bit_depth: depth,
                        bpp_numerator: 8,
                        lossless,
                        raw_mode_disabled: raw_disabled,
                        threads: 1,
                        ..Default::default()
                    };
                    let layout = EncoderSession::new(cfg.clone()).unwrap().layout();
                    let input = TestInput::new(layout, 113, false);
                    let options = EncoderConfig::new()
                        .with_lossless(lossless)
                        .with_raw_mode_disabled(raw_disabled)
                        .with_threads(1);
                    let options = if lossless {
                        options
                    } else {
                        options.with_bpp(8.0)
                    };
                    let strict = options.clone().encode_image(image(&input, &cfg)).unwrap();
                    let compatible = input.oracle(&cfg);
                    let actual =
                        zenjpegxs_cref::decode(&strict.data, 1, false, 0, false, 0).unwrap();
                    let expected =
                        zenjpegxs_cref::decode(&compatible, 1, false, 0, false, 0).unwrap();
                    assert_eq!(actual.planes, expected.planes, "{cfg:?}");
                    let ppih = declaration(&strict.data).0;
                    let expected = if depth == 14 {
                        0
                    } else if lossless {
                        if raw_disabled {
                            crate::Profile::Mls12.codeword()
                        } else {
                            0
                        }
                    } else if raw_disabled {
                        match format {
                            ColourFormat::Yuv420 => crate::Profile::High420_12.codeword(),
                            ColourFormat::FourComponents
                            | ColourFormat::Rgba
                            | ColourFormat::Yuv422Alpha => crate::Profile::High4444_12.codeword(),
                            _ => crate::Profile::High444_12.codeword(),
                        }
                    } else {
                        match format {
                            ColourFormat::Rgb
                            | ColourFormat::Yuv422
                            | ColourFormat::Yuv444
                            | ColourFormat::PackedYuv444OrRgb => {
                                crate::Profile::CHigh444_12.codeword()
                            }
                            _ => 0,
                        }
                    };
                    assert_eq!(ppih, expected, "{cfg:?}");
                    let explicit = options
                        .with_profile(ProfileSelection::Unrestricted)
                        .encode_image(image(&input, &cfg))
                        .unwrap();
                    assert_eq!(declaration(&explicit.data).0, 0);
                }
            }
        }
    }
}

#[test]
fn job_frame_rate_drives_the_emitted_level_and_budget_errors_are_specific() {
    use crate::{FrameRate, Level, LevelSelection};
    let plane = [128u8; 64 * 64];
    let image = ImageRef::from_u8(
        64,
        64,
        ColourFormat::Rgb,
        [(&plane, 64), (&plane, 64), (&plane, 64), (&[], 0)],
    )
    .unwrap();
    let result = EncoderConfig::new()
        .with_threads(1)
        .job()
        .with_frame_rate(FrameRate::new(60, 1).unwrap())
        .encoder()
        .unwrap()
        .encode_image(image)
        .unwrap();
    assert_eq!(declaration(&result.data).1, Level::L1k1.codeword() | 6);
    let unrestricted = EncoderConfig::new()
        .with_level(LevelSelection::Unrestricted)
        .with_threads(1)
        .job()
        .with_frame_rate(FrameRate::new(60, 1).unwrap())
        .encoder()
        .unwrap()
        .encode_image(image)
        .unwrap();
    assert_eq!(declaration(&unrestricted.data).1, 0);
    assert!(matches!(
        EncoderConfig::new()
            .with_level(LevelSelection::Require(Level::L1k1))
            .encode_image(image),
        Err(e) if matches!(e.error(), Error::ConformanceViolation(_))
    ));
    assert!(matches!(
        EncoderConfig::new().with_fixed_frame_bytes(1).encode_image(image),
        Err(e) if matches!(e.error(), Error::ImpossibleCompression)
    ));
}

#[test]
fn public_native_errors_carry_propagation_traces() {
    let plane = [128u8; 64 * 64];
    let image = ImageRef::from_u8(
        64,
        64,
        ColourFormat::Rgb,
        [(&plane, 64), (&plane, 64), (&plane, 64), (&[], 0)],
    )
    .unwrap();
    let err = EncoderConfig::new()
        .with_decomposition(0, 0)
        .encode_image(image)
        .unwrap_err();
    assert!(matches!(err.error(), Error::BadParameter));
    assert!(
        err.frame_count() >= 3,
        "public encoder propagation should extend the origin trace: {err:?}"
    );
}
