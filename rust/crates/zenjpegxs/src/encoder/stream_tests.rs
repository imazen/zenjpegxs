use super::*;

#[test]
fn pull_packets_match_c_and_aborted_frame_reuse() {
    for profile in [CpuProfile::LowLatency, CpuProfile::LowCpu] {
        for v in 0..=2 {
            for (depth, threads) in [
                (8, 1),
                (10, 1),
                (12, 1),
                (14, 1),
                (8, 4),
                (10, 4),
                (12, 4),
                (14, 4),
            ] {
                for rate in [
                    RateControl::PerPrecinct,
                    RateControl::PerPrecinctMovePadding,
                    RateControl::PerSlice,
                    RateControl::PerSliceMaxRate,
                ] {
                    let cfg = EncoderSessionConfig {
                        width: 128,
                        height: 97,
                        bit_depth: depth,
                        format: ColourFormat::Rgb,
                        cpu_profile: profile,
                        color_transform: profile == CpuProfile::LowLatency,
                        decom_v: v,
                        slice_height: 16,
                        bpp_numerator: 8,
                        rate_control: rate,
                        slice_packetization: true,
                        threads,
                        ..Default::default()
                    };
                    let mut encoder = EncoderSession::new(cfg.clone()).unwrap();
                    for seed in [19, 23, 19] {
                        let input =
                            crate::test_input::TestInput::new(encoder.layout(), seed, false);
                        let expected = input.oracle(&cfg);
                        {
                            let mut aborted = encoder.packets(input.planes()).unwrap();
                            assert!(aborted.next_packet().unwrap().is_some());
                            assert!(aborted.next_packet().unwrap().is_some());
                        }
                        let mut stream = encoder.packets(input.planes()).unwrap();
                        let mut bytes = Vec::new();
                        let mut packets = 0;
                        while let Some(p) = stream.next_packet().unwrap() {
                            bytes.extend_from_slice(p);
                            packets += 1;
                        }
                        assert!(stream.next_packet().unwrap().is_none());
                        assert_eq!(packets, cfg.height.div_ceil(cfg.slice_height) as usize + 1);
                        assert_eq!(
                            bytes, expected,
                            "profile={profile:?} V={v} depth={depth} rate={rate:?} seed={seed}"
                        );
                    }
                }
            }
        }
    }
}
