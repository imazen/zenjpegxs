#![cfg(feature = "media")]
use jpeg_xs::codec::media::{VideoDecoder as Dec, VideoEncoder as Enc};
use std::num::NonZeroU8;
use std::sync::Arc;
use zencodec::{
    ResourceLimits,
    time::{TimeBase, Timestamp},
};
use zencodec_media::{
    frame::{Frame, FrameGeometry, FrameInterpretation, FrameTiming, OwnedPlanes, Presentation},
    limits::MediaLimits,
    packet::Packet,
    session::{Receive, SendStatus, VideoDecoder, VideoEncoder},
};
use zenpixels::{
    BitPacking, ChromaSiting, ChromaSubsampling as Sub, PlanarLayout, PlaneBuf, PlaneFormat,
    PlaneRole, SampleStride, SampleType,
};
fn interpretation(depth: u8, shift: u8, roles: &[PlaneRole], sub: Sub) -> Arc<FrameInterpretation> {
    let sample = if depth == 8 {
        SampleType::U8
    } else {
        SampleType::U16
    };
    let packing = if depth == 8 {
        BitPacking::Full
    } else if shift == 0 {
        BitPacking::Lsb {
            bits: NonZeroU8::new(depth).unwrap(),
        }
    } else if depth + shift == 16 {
        BitPacking::Msb {
            bits: NonZeroU8::new(depth).unwrap(),
        }
    } else {
        BitPacking::Shifted {
            bits: NonZeroU8::new(depth).unwrap(),
            shift: NonZeroU8::new(shift).unwrap(),
        }
    };
    let specs: Vec<PlaneFormat> = roles
        .iter()
        .map(|&r| {
            let (hx, vy) = match sub {
                Sub::Yuv444 => (1, 1),
                Sub::Yuv422 if r.is_chroma() => (2, 1),
                Sub::Yuv420 if r.is_chroma() => (2, 2),
                _ => (1, 1),
            };
            PlaneFormat::new(r, sample)
                .try_with_packing(packing)
                .unwrap()
                .with_subsampling(hx, vy)
        })
        .collect();
    let layout = PlanarLayout::new(&specs, sub, ChromaSiting::Left).unwrap();
    let has_alpha = layout.has_alpha();
    let mut interp = FrameInterpretation::new(FrameGeometry::full(64, 32), layout);
    if has_alpha {
        interp = interp.with_alpha_mode(zenpixels::AlphaMode::Straight);
    }
    Arc::new(interp)
}
fn frame(i: Arc<FrameInterpretation>, seed: u16) -> Frame {
    let enc = i.uniform_code_encoding().unwrap();
    let mask = (1u16 << enc.code_bits()) - 1;
    let p = (0..i.layout.planes().len())
        .map(|c| {
            let (w, h) = i.layout.plane_dimensions(c, 64, 32).unwrap();
            let stride = w as usize + 7;
            let plane_fmt = i.layout.planes()[c];
            if enc.storage() == SampleType::U8 {
                PlaneBuf::from_samples_strided(
                    (0..stride * h as usize)
                        .map(|x| (x as u16 * 17 + seed + c as u16 * 39) as u8)
                        .collect(),
                    w,
                    h,
                    SampleStride(stride),
                    plane_fmt,
                )
                .unwrap()
            } else {
                PlaneBuf::from_samples_strided(
                    (0..stride * h as usize)
                        .map(|x| ((x as u16 * 17 + seed + c as u16 * 39) & mask) << enc.bit_shift())
                        .collect(),
                    w,
                    h,
                    SampleStride(stride),
                    plane_fmt,
                )
                .unwrap()
            }
        })
        .collect();
    let mut time = FrameTiming::default();
    time.pts = Some(Timestamp::new(
        seed as i64,
        TimeBase::new(1, 60000).unwrap(),
    ));
    time.duration_ticks = Some(1001);
    Frame::new(
        Arc::new(OwnedPlanes::new(p)),
        i,
        time,
        Presentation::default(),
    )
}
fn settings() -> jpeg_xs::EncoderConfig {
    jpeg_xs::EncoderConfig::new()
        .with_lossless(true)
        .with_threads(1)
}
fn enc(i: Arc<FrameInterpretation>) -> Enc {
    Enc::new(
        settings(),
        i,
        TimeBase::new(1, 60000).unwrap(),
        ResourceLimits::none(),
        MediaLimits::default(),
    )
    .unwrap()
}
fn dec(i: Arc<FrameInterpretation>) -> Dec {
    Dec::new(
        jpeg_xs::DecoderConfig {
            threads: 1,
            ..Default::default()
        },
        i,
        ResourceLimits::none(),
        MediaLimits::default(),
    )
    .unwrap()
}
fn codes(f: &Frame) -> Vec<Vec<u16>> {
    let m = f.map().unwrap();
    (0..m.plane_count())
        .map(|c| {
            let p = m.plane(c).unwrap();
            let code = zenpixels::sample::CodePlane::from_plane_view(
                p,
                0,
                f.interpretation().uniform_code_encoding().unwrap(),
            )
            .unwrap();
            let (w, h) = f
                .interpretation()
                .layout
                .plane_dimensions(c, 64, 32)
                .unwrap();
            (0..h as usize)
                .flat_map(|y| (0..w as usize).map(move |x| code.code(x, y).unwrap()))
                .collect()
        })
        .collect()
}

#[test]
fn media_hdr_uses_external_color_and_preserves_msb_and_lsb_codes() {
    use zencodec_media::frame::ColorClaim;
    use zenpixels::{AlphaMode, Cicp, ColorSpace, DiffuseWhite, Primaries, SignalRange, Transfer};
    for (depth, shift, tc, full) in [(10, 6, 16, false), (10, 3, 16, false), (12, 0, 18, true)] {
        let bare = interpretation(
            depth,
            shift,
            &[PlaneRole::Y, PlaneRole::Cb, PlaneRole::Cr],
            Sub::Yuv422,
        );
        let cicp = Cicp::new(9, tc, 9, full);
        let transfer = Transfer::from_cicp(tc).unwrap();
        let range = if full {
            SignalRange::Full
        } else {
            SignalRange::Narrow
        };
        let value = ColorSpace::rgb(
            Primaries::Bt2020,
            transfer,
            range,
            AlphaMode::None,
            Some(DiffuseWhite::BT2408),
        );
        let active = Arc::new(
            (*bare)
                .clone()
                .with_color(ColorClaim::new(Some(Cicp::SRGB), None, Some(cicp)))
                .with_color_space(value),
        );
        let mut encoder = enc(active.clone());
        let config = encoder.output_config().unwrap().clone();
        assert_eq!(
            config.video.as_ref().unwrap().color,
            Some(Cicp::new(9, tc, 9, full))
        );
        let input = frame(active, 17);
        assert_eq!(encoder.send(&input, None).unwrap(), SendStatus::Accepted);
        let Receive::Ready(mut packet) = encoder.receive(None).unwrap() else {
            panic!("missing packet")
        };
        let c = zenjpegxs_cref::decode(packet.bytes(), 1, false, 0, false, 0).unwrap();
        for (i, row) in codes(&input).iter().enumerate() {
            assert_eq!(
                row.iter()
                    .flat_map(|code| code.to_ne_bytes())
                    .collect::<Vec<_>>(),
                c.planes[i]
            );
        }
        let mut decoder = dec(bare.clone());
        decoder.configure(&config, None).unwrap();
        assert_eq!(
            decoder.send(&mut packet, None).unwrap(),
            SendStatus::Accepted
        );
        let Receive::Ready(output) = decoder.receive(None).unwrap() else {
            panic!("missing frame")
        };
        assert_eq!(codes(&output), codes(&input));
        let i = output.interpretation();
        assert_eq!(i.color.bitstream, None);
        assert_eq!(i.color.container, Some(cicp));
        assert_eq!(i.color.resolved, Some(cicp));
        let color = i.color_space.as_ref().unwrap();
        assert_eq!(color.primaries(), Some(Primaries::Bt2020));
        assert_eq!(color.transfer(), Some(transfer));
        assert_eq!(color.range(), Some(range));
        assert_eq!(color.diffuse_white(), None);
        assert_eq!(i.layout.siting(), ChromaSiting::Left);
        let conflict = Arc::new((*bare).clone().with_color(ColorClaim::new(
            None,
            None,
            Some(Cicp::new(1, 1, 1, false)),
        )));
        assert!(dec(conflict).configure(&config, None).is_err());
        let mut untagged = config.clone();
        let g = bare.geometry;
        untagged.video = Some(zencodec_media::track::VideoTrackInfo::new(
            g.coded_width,
            g.coded_height,
        ));
        let mut no_color = dec(bare);
        no_color.configure(&untagged, None).unwrap();
        assert!(
            no_color
                .stream_info()
                .unwrap()
                .interpretation
                .color_space
                .is_none()
        );
    }
}
#[test]
fn media_testkits_and_independent_pixels() {
    use PlaneRole::*;
    for depth in [8, 10, 12, 14] {
        for (roles, sub) in [
            (&[R, G, B][..], Sub::Yuv444),
            (&[R, G, B, Alpha][..], Sub::Yuv444),
            (&[Y, Cb, Cr][..], Sub::Yuv422),
            (&[Y, Cb, Cr][..], Sub::Yuv420),
        ] {
            let i = interpretation(depth, if depth == 8 { 0 } else { 16 - depth }, roles, sub);
            let frames = [
                frame(i.clone(), 0),
                frame(i.clone(), 19),
                frame(i.clone(), 41),
            ];
            zencodec_media_testkit::check_video_encoder_contract(|| enc(i.clone()), &frames)
                .unwrap();
            let mut encoder = enc(i.clone());
            let config = encoder.output_config().unwrap().clone();
            let mut packets = Vec::<Packet>::new();
            for f in &frames {
                assert_eq!(encoder.send(f, None).unwrap(), SendStatus::Accepted);
                let Receive::Ready(p) = encoder.receive(None).unwrap() else {
                    panic!("missing packet")
                };
                let c = zenjpegxs_cref::decode(p.bytes(), 1, false, 0, false, 0).unwrap();
                let expected = codes(f);
                assert_eq!(c.count, expected.len());
                for (ch, expected) in expected.iter().enumerate() {
                    let actual: Vec<u16> = if depth == 8 {
                        c.planes[ch].iter().map(|&v| u16::from(v)).collect()
                    } else {
                        c.planes[ch]
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|v| u16::from_ne_bytes([v[0], v[1]]))
                            .collect()
                    };
                    assert_eq!(&actual, expected);
                }
                packets.push(p);
            }
            zencodec_media_testkit::check_video_decoder_contract(
                || dec(i.clone()),
                &config,
                &packets,
            )
            .unwrap();
            let mut decoder = dec(i.clone());
            decoder.configure(&config, None).unwrap();
            for (f, mut p) in frames.iter().zip(packets) {
                decoder.send(&mut p, None).unwrap();
                let Receive::Ready(out) = decoder.receive(None).unwrap() else {
                    panic!("missing frame")
                };
                assert_eq!(codes(&out), codes(f));
                assert_eq!(out.timing().duration_ticks, Some(1001));
                assert_eq!(out.timing().pts, f.timing().pts);
            }
        }
    }
}

#[test]
fn media_pulse_testkit() {
    use zencodec_media::session::SessionError;
    let i = interpretation(
        10,
        6,
        &[PlaneRole::Y, PlaneRole::Cb, PlaneRole::Cr],
        Sub::Yuv422,
    );
    let f = frame(i.clone(), 19);
    let limit = zencodec_testkit::pulse::Limits {
        checkpoints: 256,
        trace_capacity: 4096,
    };
    zencodec_testkit::pulse::check_checkpoints(
        limit,
        |p| {
            let mut e = enc(i.clone());
            e.send(&f, Some(p))?;
            e.receive(Some(p))?;
            Ok(())
        },
        |e: &SessionError<zencodec::At<zencodec::CodecError>>| match e {
            SessionError::Cancelled(r) => Some(*r),
            _ => None,
        },
        |_, _| Ok(()),
    )
    .unwrap();
    let mut e = enc(i.clone());
    let config = e.output_config().unwrap().clone();
    e.send(&f, None).unwrap();
    let Receive::Ready(packet) = e.receive(None).unwrap() else {
        panic!("missing packet")
    };
    zencodec_testkit::pulse::check_checkpoints(
        limit,
        |p| {
            let mut d = dec(i.clone());
            d.configure(&config, Some(p))?;
            let mut packet = packet.clone();
            d.send(&mut packet, Some(p))?;
            d.receive(Some(p))?;
            Ok(())
        },
        |e: &SessionError<zencodec::At<zencodec::CodecError>>| match e {
            SessionError::Cancelled(r) => Some(*r),
            _ => None,
        },
        |_, _| Ok(()),
    )
    .unwrap();
}

#[test]
fn direct_session_errors_are_terminal_until_decoder_reset() {
    use zencodec::{
        NoPulse,
        enough::{Stop, StopReason},
        how_far::StopOnly,
    };
    use zencodec_media::session::{ProtocolViolation, SessionError};
    struct Stopped;
    impl Stop for Stopped {
        fn check(&self) -> Result<(), StopReason> {
            Err(StopReason::Cancelled)
        }
    }
    let i = interpretation(
        8,
        0,
        &[PlaneRole::R, PlaneRole::G, PlaneRole::B],
        Sub::Yuv444,
    );
    let f = frame(i.clone(), 0);
    let p = StopOnly::new(Stopped);
    let mut e = enc(i.clone());
    assert!(matches!(
        e.send(&f, Some(&p)),
        Err(SessionError::Cancelled(StopReason::Cancelled))
    ));
    assert!(matches!(
        e.send(&f, Some(&NoPulse)),
        Err(SessionError::Finished)
    ));
    assert!(matches!(e.receive(None), Err(SessionError::Finished)));
    assert!(matches!(e.end_input(None), Err(SessionError::Finished)));
    let mut e = enc(i.clone());
    let config = e.output_config().unwrap().clone();
    e.send(&f, None).unwrap();
    let Receive::Ready(mut packet) = e.receive(None).unwrap() else {
        panic!("missing packet")
    };
    let mut d = dec(i);
    d.configure(&config, None).unwrap();
    let mut wrong = packet.clone().with_config_epoch(config.epoch + 1);
    assert!(matches!(
        d.send(&mut wrong, None),
        Err(SessionError::Protocol(ProtocolViolation::EpochMismatch))
    ));
    assert!(!wrong.is_taken());
    assert!(matches!(
        d.send(&mut packet, None),
        Err(SessionError::Finished)
    ));
    d.reset(None).unwrap();
    assert_eq!(d.send(&mut packet, None).unwrap(), SendStatus::Accepted);
    assert!(matches!(d.receive(None), Ok(Receive::Ready(_))));
}
