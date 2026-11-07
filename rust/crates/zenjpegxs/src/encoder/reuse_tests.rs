use super::*;
use crate::test_input::TestInput;

fn check_packets(encoder: &Encoder, frame: &EncodedFrame) {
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
                                    let cfg = EncoderConfig {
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
        verify_reuse(EncoderConfig {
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

fn verify_reuse(cfg: EncoderConfig) {
    let mut encoder = Encoder::new(cfg.clone()).unwrap();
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
    let cfg = EncoderConfig {
        width: 1024,
        height: 768,
        bit_depth: 8,
        bpp_numerator: 4,
        slice_height: 16,
        format: ColourFormat::Rgb,
        cpu_profile: profile,
        color_transform: profile == CpuProfile::LowLatency,
        threads: parameter("XS_REUSE_THREADS", 1),
        ..Default::default()
    };
    let mut encoder = Encoder::new(cfg.clone()).unwrap();
    let first = TestInput::new(encoder.layout(), 17, false);
    let changed = TestInput::new(encoder.layout(), 307, false);
    let expected = [first.oracle(&cfg), changed.oracle(&cfg)];
    let mut frame = encoder.encode(first.planes()).unwrap();
    encoder.encode_into(changed.planes(), &mut frame).unwrap();
    encoder.encode_into(first.planes(), &mut frame).unwrap();
    assert_eq!(frame.data, expected[0]);
    for i in 0..n {
        let input = if i & 1 == 0 { &first } else { &changed };
        encoder.encode_into(input.planes(), &mut frame).unwrap();
        std::hint::black_box(&frame);
    }
    assert_eq!(frame.data, expected[(n - 1) & 1]);
}
