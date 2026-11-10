#![cfg(feature = "media")]
use jpegxs::codec::media::{VideoDecoder as Dec, VideoEncoder as Enc};
use std::sync::Arc;
use zencodec::{
    ResourceLimits,
    time::{TimeBase, Timestamp},
};
use zencodec_media::{
    frame::{
        Frame, FrameGeometry, FrameInterpretation, FrameTiming, OwnedPlane, OwnedPlanes,
        Presentation,
    },
    limits::MediaLimits,
    packet::Packet,
    session::{Receive, SendStatus, VideoDecoder, VideoEncoder},
};
use zenpixels::{
    ChannelType,
    plane::{PlanarLayout, PlaneBuf, PlaneEncoding, PlaneRole, PlaneSpec},
    sample::{ChromaSiting, ChromaSubsampling as Sub, SampleEncoding},
};
fn interpretation(depth: u8, shift: u8, roles: &[PlaneRole], sub: Sub) -> Arc<FrameInterpretation> {
    let code = SampleEncoding::new(
        if depth == 8 {
            ChannelType::U8
        } else {
            ChannelType::U16
        },
        depth,
        shift,
    )
    .unwrap();
    Arc::new(FrameInterpretation::new(
        FrameGeometry::full(64, 32),
        PlanarLayout::new(
            roles
                .iter()
                .map(|&r| PlaneSpec::new(r, PlaneEncoding::Code(code)))
                .collect(),
            sub,
            ChromaSiting::Left,
        )
        .unwrap(),
    ))
}
fn frame(i: Arc<FrameInterpretation>, seed: u16) -> Frame {
    let enc = i.uniform_code_encoding().unwrap();
    let mask = (1u16 << enc.code_bits()) - 1;
    let p = (0..i.layout.planes().len())
        .map(|c| {
            let (w, h) = i.layout.plane_size(c, 64, 32).unwrap();
            let stride = w as usize + 7;
            if enc.storage() == ChannelType::U8 {
                OwnedPlane::U8(
                    PlaneBuf::new(
                        (0..stride * h as usize)
                            .map(|x| (x as u16 * 17 + seed + c as u16 * 39) as u8)
                            .collect(),
                        w as usize,
                        h as usize,
                        stride,
                    )
                    .unwrap(),
                )
            } else {
                OwnedPlane::U16(
                    PlaneBuf::new(
                        (0..stride * h as usize)
                            .map(|x| {
                                ((x as u16 * 17 + seed + c as u16 * 39) & mask) << enc.bit_shift()
                            })
                            .collect(),
                        w as usize,
                        h as usize,
                        stride,
                    )
                    .unwrap(),
                )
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
        Arc::new(OwnedPlanes::new(p, enc).unwrap()),
        i,
        time,
        Presentation::default(),
    )
}
fn settings() -> jpegxs::EncoderConfig {
    jpegxs::EncoderConfig::new()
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
        jpegxs::DecoderConfig {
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
            let code = zenpixels::sample::CodePlane::new(
                p,
                f.interpretation().uniform_code_encoding().unwrap(),
            )
            .unwrap();
            let (w, h) = f.interpretation().layout.plane_size(c, 64, 32).unwrap();
            (0..h as usize)
                .flat_map(|y| (0..w as usize).map(move |x| code.code(x, y).unwrap()))
                .collect()
        })
        .collect()
}
#[test]
fn media_testkits_and_independent_pixels() {
    use PlaneRole::*;
    for depth in [8, 10, 12, 14] {
        for (roles, sub) in [
            (&[Red, Green, Blue][..], Sub::Yuv444),
            (&[Red, Green, Blue, Alpha][..], Sub::Yuv444),
            (&[Luma, Cb, Cr][..], Sub::Yuv422),
            (&[Luma, Cb, Cr][..], Sub::Yuv420),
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
