use super::*;

#[test]
fn dimensions_are_rejected_before_rate_size_arithmetic() {
    assert!(matches!(
        EncoderSession::new(EncoderSessionConfig {
            width: u32::MAX,
            height: u32::MAX,
            bit_depth: 8,
            format: ColourFormat::Yuv444,
            bpp_numerator: u32::MAX,
            threads: 1,
            ..Default::default()
        }),
        Err(Error::BadParameter)
    ));
}
use crate::test_input::TestInput;

fn check_packets(encoder: &EncoderSession, frame: &EncodedFrame) {
    if encoder.config.slice_packetization {
        assert_eq!(frame.packets.len(), encoder.pi.slice_num as usize + 1);
        assert_eq!(frame.packets[0], 0..encoder.header.len());
        let mut end = encoder.header.len();
        for range in &frame.packets[1..] {
            assert_eq!(range.start, end);
            assert!(range.end > range.start && range.end <= frame.data.len());
            assert_eq!(
                &frame.data[range.start..range.start + 2],
                &header::SLH.to_be_bytes()
            );
            end = range.end;
        }
        assert_eq!(end, frame.data.len());
    } else {
        assert_eq!(frame.packets.len(), 1);
        assert_eq!(frame.packets[0], 0..frame.data.len());
    }
}

#[test]
fn reused_output_matches_c_after_content_changes_and_errors() {
    for profile in [CpuProfile::LowLatency, CpuProfile::LowCpu] {
        for depth in [8, 12] {
            for threads in [1, 4] {
                for packets in [false, true] {
                    for rc in [
                        RateControl::PerPrecinct,
                        RateControl::PerPrecinctMovePadding,
                        RateControl::PerSlice,
                        RateControl::PerSliceMaxRate,
                    ] {
                        for signs in [SignHandling::Off, SignHandling::Fast, SignHandling::Full] {
                            for quantization in [QuantType::Deadzone, QuantType::Uniform] {
                                for vertical_prediction in [
                                    VerticalPrediction::Disabled,
                                    VerticalPrediction::ZeroResidual,
                                    VerticalPrediction::ZeroCoefficients,
                                ] {
                                    let cfg = EncoderSessionConfig {
                                        width: 128,
                                        height: 48,
                                        bit_depth: depth,
                                        bpp_numerator: 8,
                                        slice_height: 16,
                                        format: ColourFormat::Rgb,
                                        cpu_profile: profile,
                                        color_transform: profile == CpuProfile::LowLatency,
                                        threads,
                                        slice_packetization: packets,
                                        rate_control: rc,
                                        signs,
                                        quantization,
                                        vertical_prediction,
                                        ..Default::default()
                                    };
                                    verify_reuse(cfg);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    for depth in [8, 12] {
        verify_reuse(EncoderSessionConfig {
            width: 128,
            height: 35,
            bit_depth: depth,
            slice_height: 16,
            format: ColourFormat::Rgb,
            color_transform: true,
            lossless: true,
            threads: 4,
            ..Default::default()
        });
    }
}

#[test]
fn large_slices_recycle_precincts_with_changed_content() {
    for profile in [CpuProfile::LowLatency, CpuProfile::LowCpu] {
        for depth in [8, 12] {
            for rate_control in [
                RateControl::PerPrecinct,
                RateControl::PerPrecinctMovePadding,
            ] {
                for prediction in [
                    VerticalPrediction::Disabled,
                    VerticalPrediction::ZeroResidual,
                    VerticalPrediction::ZeroCoefficients,
                ] {
                    verify_reuse(EncoderSessionConfig {
                        width: 128,
                        height: 1025,
                        slice_height: 1025,
                        bpp_numerator: 8,
                        bit_depth: depth,
                        format: ColourFormat::Rgb,
                        cpu_profile: profile,
                        color_transform: profile == CpuProfile::LowLatency,
                        threads: if profile == CpuProfile::LowCpu { 4 } else { 1 },
                        signs: if depth == 12 {
                            SignHandling::Full
                        } else {
                            SignHandling::Fast
                        },
                        quantization: if depth == 12 {
                            QuantType::Uniform
                        } else {
                            QuantType::Deadzone
                        },
                        rate_control,
                        vertical_prediction: prediction,
                        slice_packetization: prediction != VerticalPrediction::Disabled,
                        ..Default::default()
                    });
                }
            }
        }
        verify_reuse(EncoderSessionConfig {
            width: 128,
            height: 1025,
            slice_height: 1025,
            bit_depth: 12,
            format: ColourFormat::Rgb,
            cpu_profile: profile,
            color_transform: profile == CpuProfile::LowLatency,
            threads: 4,
            lossless: true,
            ..Default::default()
        });
    }
}

fn verify_reuse(cfg: EncoderSessionConfig) {
    let mut encoder = EncoderSession::new(cfg.clone()).unwrap();
    let first = TestInput::new(encoder.layout(), 17, cfg.msb_aligned);
    let changed = TestInput::new(encoder.layout(), 307, cfg.msb_aligned);
    let expected = [first.oracle(&cfg), changed.oracle(&cfg)];
    let mut output = EncodedFrame {
        data: alloc::vec![0xa5; 17],
        packets: alloc::vec![99..100],
    };
    for (i, input) in [&first, &changed, &first].into_iter().enumerate() {
        output.data.fill(0xa5);
        encoder.encode_into(input.planes(), &mut output).unwrap();
        assert_eq!(output.data, expected[usize::from(i == 1)], "{cfg:?}");
        check_packets(&encoder, &output);
    }
    let capacities = (output.data.capacity(), output.packets.capacity());
    assert_eq!(
        encoder.encode_into(PlanesRef::U8([(&[], 0); 4]), &mut output),
        Err(Error::BadParameter)
    );
    assert!(output.data.is_empty() && output.packets.is_empty());
    assert_eq!(
        (output.data.capacity(), output.packets.capacity()),
        capacities
    );
    encoder.encode_into(first.planes(), &mut output).unwrap();
    assert_eq!(output.data, expected[0]);
    check_packets(&encoder, &output);
}

// Allocation attribution only: no latency or representative-image claim.
// Caller-controlled frame count makes whole-process Heaptrack differences useful.
#[test]
fn reused_output_allocation_control() {
    fn parameter(name: &str, default: usize) -> usize {
        std::env::var(name).map_or(default, |v| v.parse().unwrap())
    }
    let n = parameter("XS_REUSE_FRAMES", 10);
    assert!(n > 0);
    let profile = if parameter("XS_REUSE_PROFILE", 0) == 0 {
        CpuProfile::LowLatency
    } else {
        CpuProfile::LowCpu
    };
    let format = match std::env::var("XS_REUSE_FORMAT").as_deref().unwrap_or("rgb") {
        "rgb" => ColourFormat::Rgb,
        "420" => ColourFormat::Yuv420,
        "422" => ColourFormat::Yuv422,
        "444" => ColourFormat::Yuv444,
        "rgba" => ColourFormat::Rgba,
        "four" => ColourFormat::FourComponents,
        "422a" => ColourFormat::Yuv422Alpha,
        "packed" => ColourFormat::PackedYuv444OrRgb,
        other => panic!("unknown allocation-control format: {other}"),
    };
    let cfg = EncoderSessionConfig {
        width: parameter("XS_REUSE_WIDTH", 1024).try_into().unwrap(),
        height: parameter("XS_REUSE_HEIGHT", 768).try_into().unwrap(),
        bit_depth: parameter("XS_REUSE_DEPTH", 8).try_into().unwrap(),
        bpp_numerator: parameter("XS_REUSE_BPP", 4).try_into().unwrap(),
        slice_height: parameter("XS_REUSE_SLICE_HEIGHT", 16).try_into().unwrap(),
        format,
        cpu_profile: profile,
        color_transform: profile == CpuProfile::LowLatency && format == ColourFormat::Rgb,
        threads: parameter("XS_REUSE_THREADS", 1),
        rate_control: match parameter("XS_REUSE_RATE_CONTROL", 1) {
            0 => RateControl::PerPrecinct,
            1 => RateControl::PerPrecinctMovePadding,
            2 => RateControl::PerSlice,
            3 => RateControl::PerSliceMaxRate,
            other => panic!("unknown allocation-control rate mode: {other}"),
        },
        signs: match parameter("XS_REUSE_SIGNS", 0) {
            0 => SignHandling::Off,
            1 => SignHandling::Fast,
            2 => SignHandling::Full,
            other => panic!("unknown allocation-control sign mode: {other}"),
        },
        quantization: match parameter("XS_REUSE_QUANTIZATION", 0) {
            0 => QuantType::Deadzone,
            1 => QuantType::Uniform,
            other => panic!("unknown allocation-control quantizer: {other}"),
        },
        vertical_prediction: match parameter("XS_REUSE_PREDICTION", 0) {
            0 => VerticalPrediction::Disabled,
            1 => VerticalPrediction::ZeroResidual,
            2 => VerticalPrediction::ZeroCoefficients,
            other => panic!("unknown allocation-control predictor: {other}"),
        },
        lossless: parameter("XS_REUSE_LOSSLESS", 0) != 0,
        slice_packetization: parameter("XS_REUSE_PACKETS", 0) != 0,
        msb_aligned: parameter("XS_REUSE_MSB", 0) != 0,
        ..Default::default()
    };
    let mut encoder = EncoderSession::new(cfg.clone()).unwrap();
    let mut options = crate::EncoderConfig::new();
    options.bpp_numerator = cfg.bpp_numerator;
    options.bpp_denominator = cfg.bpp_denominator;
    options.decom_h = cfg.decom_h;
    options.decom_v = cfg.decom_v;
    options.slice_height = cfg.slice_height;
    options.quantization = cfg.quantization;
    options.rate_control = cfg.rate_control;
    options.signs = cfg.signs;
    options.significance = cfg.significance;
    options.vertical_prediction = cfg.vertical_prediction;
    options.raw_mode_disabled = cfg.raw_mode_disabled;
    options.cap_compat = cfg.cap_compat;
    options.lossless = cfg.lossless;
    options.color_transform = cfg.color_transform;
    options.cpu_profile = cfg.cpu_profile;
    options.threads = cfg.threads;
    options.slice_packetization = cfg.slice_packetization;
    options.profile_override = cfg.profile_override;
    options.level_override = cfg.level_override;
    let mut job_encoder = if std::env::var("XS_REUSE_API").as_deref() == Ok("job") {
        Some(options.job().encoder())
    } else {
        None
    };

    let first = TestInput::new(encoder.layout(), 17, cfg.msb_aligned);
    let changed = TestInput::new(encoder.layout(), 307, cfg.msb_aligned);
    let expected = [first.oracle(&cfg), changed.oracle(&cfg)];
    let metadata = EncoderSession::new(cfg.clone()).unwrap();
    let mut frame = EncodedFrame::default();
    fn view<'a>(input: &'a TestInput, cfg: &EncoderSessionConfig) -> crate::ImageRef<'a> {
        crate::ImageRef::new(
            cfg.width,
            cfg.height,
            cfg.bit_depth,
            cfg.format,
            input.planes(),
        )
        .unwrap()
        .with_msb_alignment(cfg.msb_aligned)
        .unwrap()
    }
    let mut encode = |input: &TestInput, frame: &mut EncodedFrame| match &mut job_encoder {
        Some(e) => e.encode_into(view(input, &cfg), frame),
        None => encoder.encode_into(input.planes(), frame),
    };
    encode(&first, &mut frame).unwrap();
    assert_eq!(frame.data, expected[0]);
    encode(&changed, &mut frame).unwrap();
    assert_eq!(frame.data, expected[1]);
    encode(&first, &mut frame).unwrap();
    assert_eq!(frame.data, expected[0]);
    for i in 0..n {
        let input = if i & 1 == 0 { &first } else { &changed };
        encode(input, &mut frame).unwrap();
        assert_eq!(frame.data, expected[i & 1]);
        check_packets(&metadata, &frame);
        std::hint::black_box(&frame);
    }
    assert_eq!(frame.data, expected[(n - 1) & 1]);
}
