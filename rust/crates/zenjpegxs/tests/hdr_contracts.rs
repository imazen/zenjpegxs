use jpeg_xs::{Decoder, DecoderConfig, EncoderConfig};
use zenpixels::{
    AlphaMode, BitPacking, ChromaSiting, Cicp, ColorOrigin, ColorSpace, ContentLightLevel,
    DiffuseWhite, HdrMetadata, HlgMode, ImageView, MasteringDisplay, MatrixCoefficients,
    PlanarView, PlaneFormat, PlaneRole, PlaneView, PlaneViewMut, Primaries, SampleStride,
    SampleType, SignalRange, Transfer, stream::SignalInfo,
};

#[test]
fn native_packed_encode_returns_hdr_context_for_direct_readback() {
    use zenpixels::{PixelFormat, PixelView, SampleLayout};

    for (depth, packing, transfer) in [
        (10, BitPacking::P010, Transfer::Pq),
        (12, BitPacking::U12_LSB, Transfer::Hlg(HlgMode::Scene)),
    ] {
        let spec = PixelFormat::new(
            SampleLayout::RGB16.try_with_packing(packing).unwrap(),
            ColorSpace::rgb(
                Primaries::Bt2020,
                transfer,
                SignalRange::Narrow,
                AlphaMode::None,
                Some(DiffuseWhite::BT2408),
            ),
        )
        .unwrap();
        let stride = 64 * 3 + 9;
        let code = |x: usize, y: usize, c: usize| {
            ((x * 71 + y * 173 + x * y + c * 93) as u16) & ((1 << depth) - 1)
        };
        let source: Vec<u16> = (0..stride * 31 + 64 * 3)
            .map(|i| {
                let (x, y) = (i % stride, i / stride);
                let code = code(x / 3, y, x % 3);
                if depth == 10 {
                    (code << 6) | 63
                } else {
                    code | 0xf000
                }
            })
            .collect();
        let origin = ColorOrigin::from_cicp(Cicp::SRGB);
        let hdr = HdrMetadata::new(
            Some(ContentLightLevel::new(1375, 380)),
            Some(MasteringDisplay::DISPLAY_P3_1000),
        );
        let view = PixelView::new(bytemuck::cast_slice(&source), 64, 32, stride * 2, &spec)
            .unwrap()
            .with_hdr(hdr.clone())
            .with_origin(&origin);
        for rct in [false, true] {
            let settings = EncoderConfig::new()
                .with_threads(1)
                .with_lossless(true)
                .with_color_transform(rct);
            let (frame, context) = settings
                .clone()
                .encode(ImageView::from_primary(view.clone()))
                .unwrap();
            assert_eq!(context.packed_format(), Some(&spec));
            let mut retained = jpeg_xs::Encoder::new(settings.clone()).unwrap();
            let mut output = jpeg_xs::EncodedFrame::default();
            let actual = retained
                .encode_into(ImageView::from_primary(view.clone()), &mut output)
                .unwrap();
            assert_eq!(actual.packed_format(), context.packed_format());
            assert_eq!(actual.hdr, context.hdr);
            assert_eq!(output.data, frame.data);
            let oriented = view
                .clone()
                .with_orientation(zenpixels::Orientation::Rotate90);
            assert!(
                retained
                    .encode_into(ImageView::from_primary(oriented), &mut output)
                    .is_err()
            );
            assert!(output.data.is_empty() && output.packets.is_empty());
            let mut decoder = Decoder::new(&frame.data, DecoderConfig::default()).unwrap();
            let (mut planar, _) = decoder.decode_with_context(&frame.data, &context).unwrap();
            decoder
                .decode_into_with_context(&frame.data, &context, &mut planar.as_view_mut())
                .unwrap();
            let (same_bytes, returned) = settings
                .encode(ImageView::from_primary(planar.as_view()))
                .unwrap();
            assert_eq!(same_bytes.data, frame.data);
            assert_eq!(returned.hdr, hdr);
            assert_eq!(planar.hdr(), hdr);
            assert_eq!(planar.origin(), Some(&origin));
            assert_eq!(planar.color().unwrap().transfer(), Some(transfer));
            assert_eq!(planar.effective_range(), Some(SignalRange::Narrow));
            assert_eq!(
                planar.color().unwrap().diffuse_white(),
                Some(DiffuseWhite::BT2408)
            );
            let reference = zenjpegxs_cref::decode(&frame.data, 1, false, 0, false, 0).unwrap();
            for (c, plane) in planar.as_view().planes().iter().enumerate() {
                assert!(plane.tight_bytes_eq(&reference.planes[c]));
                for y in 0..32 {
                    let words: &[u16] = bytemuck::cast_slice(plane.row(y));
                    assert!(
                        words
                            .iter()
                            .enumerate()
                            .all(|(x, &actual)| actual == code(x, y as usize, c))
                    );
                }
            }
        }
    }
}

#[test]
fn planar_hdr_roundtrips_codes_and_explicit_external_context() {
    use PlaneRole::*;
    for (transfer, depth, matrix, range, roles, sampling) in [
        (
            Transfer::Pq,
            10,
            MatrixCoefficients::BT2020_NCL,
            SignalRange::Narrow,
            [Y, Cb, Cr],
            2,
        ),
        (
            Transfer::Pq,
            10,
            MatrixCoefficients::BT2020_NCL,
            SignalRange::Narrow,
            [Y, Cb, Cr],
            1,
        ),
        (
            Transfer::Hlg(HlgMode::Scene),
            10,
            MatrixCoefficients::BT2020_NCL,
            SignalRange::Full,
            [Y, Cb, Cr],
            1,
        ),
        (
            Transfer::Hlg(HlgMode::Scene),
            12,
            MatrixCoefficients::IDENTITY,
            SignalRange::Full,
            [R, G, B],
            1,
        ),
    ] {
        let color = ColorSpace::rgb(
            Primaries::Bt2020,
            transfer,
            range,
            AlphaMode::None,
            Some(DiffuseWhite::BT2408),
        );
        let hdr = HdrMetadata::new(
            Some(ContentLightLevel::new(1367, 375)),
            Some(MasteringDisplay::new(
                [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]],
                [0.3127, 0.3290],
                2500.0,
                0.005,
            )),
        );
        let origin = ColorOrigin::from_cicp(Cicp::SRGB);
        let make_planes = |shift: u8| {
            core::array::from_fn::<_, 3, _>(|c| {
                let w = if c == 0 { 64 } else { 64 / sampling };
                let stride = w as usize + 7;
                let levels = if depth == 10 {
                    [64, 65, 512, 938, 939, 940, 959, 960]
                } else {
                    [0, 1, 256, 4092, 4093, 4094, 4095, 3000]
                };
                (0..stride * 32)
                    .map(|i| {
                        if i % stride < w as usize {
                            levels[(i % stride + i / stride + 2 * c) % levels.len()] << shift
                        } else {
                            0xdead
                        }
                    })
                    .collect::<Vec<u16>>()
            })
        };
        let lsb = make_planes(0);
        let msb = make_planes(16 - depth);
        let views = [&lsb, &msb]
            .into_iter()
            .enumerate()
            .map(|(alignment, planes)| {
                let views = core::array::from_fn::<_, 3, _>(|i| {
                    let sx = if i == 0 { 1 } else { sampling };
                    let packing = if alignment == 0 {
                        BitPacking::lsb(depth)
                    } else {
                        BitPacking::msb(depth)
                    };
                    let format = PlaneFormat::new(roles[i], SampleType::U16)
                        .with_subsampling(sx as u8, 1)
                        .try_with_packing(packing.unwrap())
                        .unwrap();
                    let w = 64 / sx;
                    PlaneView::from_samples_strided(
                        &planes[i],
                        w,
                        32,
                        SampleStride(w as usize + 7),
                        format,
                    )
                    .unwrap()
                });
                PlanarView::new(64, 32, &views)
                    .unwrap()
                    .with_color(color.clone())
                    .with_matrix_coefficients(matrix)
                    .with_range_override(range)
                    .with_chroma_siting(if sampling == 2 {
                        ChromaSiting::Left
                    } else {
                        ChromaSiting::Unknown
                    })
                    .with_hdr(hdr.clone())
                    .with_origin(&origin)
            })
            .collect::<Vec<_>>();
        let options = EncoderConfig::new().with_threads(1);
        let (stream, context) = options
            .clone()
            .with_lossless(true)
            .encode(ImageView::from_primary(views[0].clone()))
            .unwrap();
        assert_eq!(
            stream.data,
            options
                .clone()
                .with_lossless(true)
                .encode(ImageView::from_primary(
                    PlanarView::new(64, 32, views[0].planes()).unwrap(),
                ))
                .unwrap()
                .0
                .data
        );
        let mut decoder = Decoder::new(&stream.data, DecoderConfig::default()).unwrap();
        assert_eq!(
            jpeg_xs::probe_frame(&stream.data, false, jpeg_xs::ProxyMode::Full)
                .unwrap()
                .layout
                .unwrap()
                .bit_depth,
            depth
        );
        let bare = decoder.decode(&stream.data).unwrap().0;
        assert!(bare.color().is_none());
        assert!(bare.effective_range().is_none());
        assert!(bare.origin().is_none());
        assert!(bare.hdr().is_empty());
        let tagged = decoder
            .decode_with_context(&stream.data, &context)
            .unwrap()
            .0;
        let mut reuse = decoder
            .decode_with_context(&stream.data, &context)
            .unwrap()
            .0;
        decoder
            .decode_into_with_context(&stream.data, &context, &mut reuse.as_view_mut())
            .unwrap();
        assert_eq!(reuse.hdr(), tagged.hdr());
        assert_eq!(reuse.origin(), tagged.origin());
        let mut padded: [Vec<u16>; 3] = core::array::from_fn(|c| {
            let w = tagged.planes()[c].width() as usize;
            vec![0xabcd; (w + 7) * 32]
        });
        let strips = padded
            .iter_mut()
            .zip(tagged.planes())
            .map(|(data, plane)| {
                PlaneViewMut::from_samples_strided(
                    data,
                    plane.width(),
                    plane.height(),
                    SampleStride(plane.width() as usize + 7),
                    plane.format(),
                )
                .unwrap()
            })
            .collect();
        let wrong_range = if range == SignalRange::Full {
            SignalRange::Narrow
        } else {
            SignalRange::Full
        };
        let mut dst = zenpixels::PlanarViewMut::new(64, 32, strips)
            .unwrap()
            .with_range_override(wrong_range);
        assert!(
            decoder
                .decode_into_with_context(&stream.data, &context, &mut dst)
                .is_err()
        );
        assert!(dst.planes().iter().all(|p| {
            p.row(0)
                .as_chunks::<2>()
                .0
                .iter()
                .all(|&v| u16::from_ne_bytes(v) == 0xabcd)
        }));
        let mut dst = dst.with_range_override(range);
        decoder
            .decode_into_with_context(&stream.data, &context, &mut dst)
            .unwrap();
        for (values, plane) in padded.iter().zip(tagged.as_view().planes()) {
            let width = plane.width() as usize;
            for (y, row) in values.chunks_exact(width + 7).enumerate() {
                assert_eq!(
                    bytemuck::cast_slice::<_, u8>(&row[..width]),
                    plane.row(y as u32)
                );
                assert_eq!(row[width..], [0xabcd; 7]);
            }
        }
        let (reencoded, returned) = options
            .clone()
            .with_lossless(true)
            .encode(ImageView::from_primary(tagged.as_view()))
            .unwrap();
        assert_eq!(stream.data, reencoded.data);
        assert_eq!(returned.hdr, context.hdr);
        assert_eq!(returned.origin, context.origin);
        let (msb_lossless, _) = options
            .clone()
            .with_lossless(true)
            .encode(ImageView::from_primary(views[1].clone()))
            .unwrap();
        assert_eq!(stream.data, msb_lossless.data);
        let mut decoder_msb = Decoder::new(
            &stream.data,
            DecoderConfig {
                msb_aligned: true,
                ..Default::default()
            },
        )
        .unwrap();
        let (tagged_msb, _) = decoder_msb
            .decode_with_context(&stream.data, &context)
            .unwrap();
        let (reencoded_msb, returned_msb) = options
            .clone()
            .with_lossless(true)
            .encode(ImageView::from_primary(tagged_msb.as_view()))
            .unwrap();
        assert_eq!(stream.data, reencoded_msb.data);
        assert_eq!(returned_msb.hdr, context.hdr);
        assert_eq!(returned_msb.origin, context.origin);
        assert_eq!(tagged.color().unwrap().primaries(), Some(Primaries::Bt2020));
        assert_eq!(tagged.color().unwrap().transfer(), Some(transfer));
        assert_eq!(
            tagged.color().unwrap().diffuse_white(),
            Some(DiffuseWhite::BT2408)
        );
        assert_eq!(tagged.matrix_coefficients(), Some(matrix));
        assert_eq!(tagged.effective_range(), Some(range));
        assert_eq!(
            tagged.chroma_siting(),
            if sampling == 2 {
                ChromaSiting::Left
            } else {
                ChromaSiting::Unknown
            }
        );
        assert_eq!(tagged.origin().unwrap().cicp(), Some(Cicp::SRGB));
        assert_eq!(
            tagged
                .hdr()
                .content_light_level
                .unwrap()
                .max_content_light_level,
            1367
        );
        let master = tagged.hdr().mastering.unwrap();
        assert_eq!(
            (master.max_luminance, master.min_luminance),
            (2500.0, 0.005)
        );
        assert_eq!(master.white_point_xy, [0.3127, 0.3290]);
        let c = zenjpegxs_cref::decode(&stream.data, 1, false, 0, false, 0).unwrap();
        for (i, plane) in tagged.as_view().planes().iter().enumerate() {
            assert_eq!(plane.format().role(), roles[i]);
            assert_eq!(plane.format().sample_encoding().unwrap().code_bits(), depth);
            assert!(plane.tight_bytes_eq(&c.planes[i]));
            for y in 0..32 {
                assert_eq!(plane.row(y), views[0].planes()[i].row(y));
            }
        }
        let mut wrong_geometry = context.clone();
        wrong_geometry.height += 1;
        assert!(
            decoder
                .decode_with_context(&stream.data, &wrong_geometry)
                .is_err()
        );
        let mut conflict = context.clone();
        let SignalInfo::Planar(ref mut conflicting) = conflict.signal else {
            unreachable!()
        };
        conflicting.matrix_coefficients = Some(if roles[0] == Y {
            MatrixCoefficients::IDENTITY
        } else {
            MatrixCoefficients::BT2020_NCL
        });
        assert!(
            decoder
                .decode_with_context(&stream.data, &conflict)
                .is_err()
        );
        let mut conflict = context.clone();
        let SignalInfo::Planar(ref mut conflicting) = conflict.signal else {
            unreachable!()
        };
        conflicting.alpha_override = Some(AlphaMode::Straight);
        assert!(
            decoder
                .decode_with_context(&stream.data, &conflict)
                .is_err()
        );
        let conflicting_input = views[0].clone().with_alpha_override(AlphaMode::Straight);
        assert!(
            options
                .clone()
                .with_lossless(true)
                .encode(ImageView::from_primary(conflicting_input))
                .is_err()
        );
        let mut gray_icc = vec![0; 132];
        gray_icc[..4].copy_from_slice(&132u32.to_be_bytes());
        gray_icc[12..20].copy_from_slice(b"mntrGRAY");
        gray_icc[36..40].copy_from_slice(b"acsp");
        for gray in [
            ColorSpace::gray_full(Transfer::Srgb),
            ColorSpace::from_icc(
                gray_icc.into(),
                AlphaMode::None,
                zenpixels::RenderingIntent::default(),
            )
            .unwrap(),
        ] {
            let mut conflict = context.clone();
            let SignalInfo::Planar(ref mut conflicting) = conflict.signal else {
                unreachable!()
            };
            conflicting.color = Some(std::borrow::Cow::Owned(gray.clone()));
            conflicting.range_override = None;
            assert!(
                decoder
                    .decode_with_context(&stream.data, &conflict)
                    .is_err()
            );
            let wrong_color = PlanarView::new(64, 32, views[0].planes())
                .unwrap()
                .with_color(gray);
            assert!(
                options
                    .clone()
                    .with_lossless(true)
                    .encode(ImageView::from_primary(wrong_color))
                    .is_err()
            );
        }
        let mut conflict = context.clone();
        let SignalInfo::Planar(ref mut conflicting) = conflict.signal else {
            unreachable!()
        };
        conflicting.range_override = Some(if range == SignalRange::Full {
            SignalRange::Narrow
        } else {
            SignalRange::Full
        });
        assert!(
            decoder
                .decode_with_context(&stream.data, &conflict)
                .is_err()
        );
        let lossy = options.with_bpp(8.0);
        let a = lossy
            .clone()
            .encode(ImageView::from_primary(views[0].clone()))
            .unwrap()
            .0;
        let (b, context_msb) = lossy
            .encode(ImageView::from_primary(views[1].clone()))
            .unwrap();
        assert_eq!(a.data, b.data);
        let mut decoder = Decoder::new(
            &b.data,
            DecoderConfig {
                msb_aligned: true,
                ..Default::default()
            },
        )
        .unwrap();
        let out = decoder
            .decode_with_context(&b.data, &context_msb)
            .unwrap()
            .0;
        let c_msb = zenjpegxs_cref::decode(&b.data, 1, false, 0, true, 0).unwrap();
        for (i, plane) in out.as_view().planes().iter().enumerate() {
            assert!(
                matches!(plane.format().packing(), BitPacking::Msb { bits } if bits.get() == depth)
            );
            assert!(plane.tight_bytes_eq(&c_msb.planes[i]));
        }
    }
}

#[test]
fn planar_yuva444_can_be_reencoded_with_its_context() {
    use PlaneRole::*;
    use std::borrow::Cow;
    use zenpixels::stream::{FrameInfo, PlanarInfo};

    let mut codes = [[0u8; 64 * 32]; 4];
    for (c, plane) in codes.iter_mut().enumerate() {
        for (i, value) in plane.iter_mut().enumerate() {
            *value = ((i * 11 + i / 47 + c * 33) % 256) as u8;
        }
    }
    let options = EncoderConfig::new().with_threads(1).with_lossless(true);
    let generic = core::array::from_fn::<_, 4, _>(|c| {
        PlaneView::from_samples(
            &codes[c],
            64,
            32,
            PlaneFormat::new(Generic(c as u16), SampleType::U8),
        )
        .unwrap()
    });
    let (raw, _) = options
        .clone()
        .encode(ImageView::from_primary(
            PlanarView::new(64, 32, &generic).unwrap(),
        ))
        .unwrap();
    let formats = [Y, Cb, Cr, Alpha].map(|role| PlaneFormat::new(role, SampleType::U8));
    let context = FrameInfo::new(
        64,
        32,
        SignalInfo::Planar(
            PlanarInfo::new(Cow::Borrowed(&formats))
                .with_matrix_coefficients(Some(MatrixCoefficients::BT709))
                .with_alpha_override(Some(AlphaMode::Straight)),
        ),
    );
    let mut decoder = Decoder::new(&raw.data, DecoderConfig::default()).unwrap();
    let (mut typed, _) = decoder.decode_with_context(&raw.data, &context).unwrap();
    decoder
        .decode_into_with_context(&raw.data, &context, &mut typed.as_view_mut())
        .unwrap();
    let (reencoded, returned) = options
        .encode(ImageView::from_primary(typed.as_view()))
        .unwrap();
    let returned = returned.planar_info().unwrap();
    assert_eq!(returned.planes.as_ref(), &formats);
    assert_eq!(
        returned.matrix_coefficients,
        Some(MatrixCoefficients::BT709)
    );
    assert_eq!(returned.alpha_override, Some(AlphaMode::Straight));
    assert_eq!(raw.data, reencoded.data);
    let reference = zenjpegxs_cref::decode(&reencoded.data, 1, false, 0, false, 0).unwrap();
    for (plane, (code, cref)) in typed
        .as_view()
        .planes()
        .iter()
        .zip(codes.iter().zip(&reference.planes))
    {
        assert!(plane.tight_bytes_eq(cref));
        assert_eq!(&code[..], cref);
    }
}

#[test]
fn planar_alpha_interpretation_survives_typed_reencode() {
    use PlaneRole::*;

    let codes = [29u8, 79, 117, 127].map(|code| [code; 64 * 32]);
    let planes = core::array::from_fn::<_, 4, _>(|c| {
        PlaneView::from_samples(
            &codes[c],
            64,
            32,
            PlaneFormat::new([R, G, B, Alpha][c], SampleType::U8),
        )
        .unwrap()
    });
    let view = PlanarView::new(64, 32, &planes).unwrap();
    let options = EncoderConfig::new().with_threads(1).with_lossless(true);
    for mode in [AlphaMode::Straight, AlphaMode::Premultiplied] {
        let (encoded, context) = options
            .clone()
            .encode(ImageView::from_primary(
                view.clone().with_alpha_override(mode),
            ))
            .unwrap();
        let mut decoder = Decoder::new(&encoded.data, DecoderConfig::default()).unwrap();
        let (mut restored, _) = decoder
            .decode_with_context(&encoded.data, &context)
            .unwrap();
        decoder
            .decode_into_with_context(&encoded.data, &context, &mut restored.as_view_mut())
            .unwrap();
        assert_eq!(restored.effective_alpha(), Some(mode));
        for (plane, codes) in restored.as_view().planes().iter().zip(&codes) {
            assert!(plane.tight_bytes_eq(codes));
        }
        let (reencoded, returned) = options
            .clone()
            .encode(ImageView::from_primary(restored.as_view()))
            .unwrap();
        assert_eq!(reencoded.data, encoded.data);
        assert_eq!(returned.planar_info().unwrap().alpha_override, Some(mode));
    }
    for mode in [AlphaMode::None, AlphaMode::Undefined] {
        assert!(
            options
                .clone()
                .encode(ImageView::from_primary(
                    view.clone().with_alpha_override(mode)
                ))
                .is_err()
        );
    }
}

#[cfg(feature = "zencodec")]
#[test]
fn wide_sdr_alpha_and_proxy_follow_the_declared_packing() {
    use jpeg_xs::codec;
    use std::borrow::Cow;
    use zencodec::{
        decode::{DecodeJob as _, DecoderConfig as _, SourceColor},
        encode::EncodeJob as _,
    };
    use zenpixels::{PixelFormat, PixelView, SampleLayout, stream::FrameInfo};

    let layout = SampleLayout::RGBA16
        .try_with_packing(BitPacking::U12_LSB)
        .unwrap();
    let color = ColorSpace::rgb(
        Primaries::Bt709,
        Transfer::Bt709,
        SignalRange::Full,
        AlphaMode::Straight,
        None,
    );
    let spec = PixelFormat::new(layout, color).unwrap();
    let data = [91u16, 511, 2048, 4095].repeat(64 * 32);
    let view = PixelView::new(bytemuck::cast_slice(&data), 64, 32, 64 * 8, &spec).unwrap();
    let encoder = EncoderConfig::new().with_threads(1);
    let stream = encoder
        .clone()
        .with_lossless(true)
        .shared_job()
        .encode(view.clone())
        .unwrap();
    assert!(stream.extensions().get::<FrameInfo<'static>>().is_none());
    let context = FrameInfo::new(64, 32, SignalInfo::Packed(Cow::Owned(spec.clone())));
    let dec = codec::DecoderConfig::new(DecoderConfig {
        threads: 1,
        ..Default::default()
    });
    let restore = dec
        .clone()
        .with_frame_context(context.clone())
        .decode(stream.data())
        .unwrap();
    assert_eq!(restore.pixel_format().layout(), layout);
    assert_eq!(restore.pixel_format().color().alpha(), AlphaMode::Straight);
    assert_eq!(
        restore.pixels().row(0),
        &bytemuck::cast_slice::<_, u8>(&data)[..64 * 8]
    );
    let wrong_depth = SourceColor::default().with_bit_depth(10);
    assert!(
        dec.with_rgb_components()
            .with_source_color(wrong_depth)
            .job()
            .probe(stream.data())
            .is_err()
    );
    let lossy = encoder.with_bpp(8.0).shared_job().encode(view).unwrap();
    let proxy_config = codec::DecoderConfig::new(DecoderConfig {
        proxy: jpeg_xs::ProxyMode::Half,
        threads: 1,
        ..Default::default()
    });
    let mut proxy_context = context.clone();
    proxy_context.width = 32;
    proxy_context.height = 16;
    assert!(
        proxy_config
            .clone()
            .with_frame_context(proxy_context)
            .job()
            .probe(lossy.data())
            .is_err()
    );
    let proxy = proxy_config
        .with_frame_context(context)
        .decode(lossy.data())
        .unwrap();
    assert_eq!((proxy.pixels().width(), proxy.pixels().height()), (32, 16));
    assert_eq!(proxy.pixel_format().layout().effective_bits(), 12);
}

#[cfg(feature = "zencodec")]
#[test]
fn shared_hdr_jobs_fill_absent_facts_for_the_active_signal() {
    use zencodec::{Metadata, decode::DecoderConfig as _, encode::EncodeJob as _};
    use zenpixels::{PixelFormat, PixelView, SampleLayout, stream::FrameInfo};

    let format = PixelFormat::new(
        SampleLayout::RGB16
            .try_with_packing(BitPacking::P010)
            .unwrap(),
        ColorSpace::rgb(
            Primaries::Bt2020,
            Transfer::Pq,
            SignalRange::Narrow,
            AlphaMode::None,
            None,
        ),
    )
    .unwrap();
    let codes = [64u16, 512, 940].repeat(64 * 32);
    let words: Vec<_> = codes.iter().map(|code| (code << 6) | 63).collect();
    let origin = ColorOrigin::from_cicp(Cicp::SRGB);
    let pixel_cll = ContentLightLevel::new(1400, 400);
    let job_cll = ContentLightLevel::new(1700, 420);
    let mastering = MasteringDisplay::DISPLAY_P3_1000;
    let view = PixelView::new(bytemuck::cast_slice(&words), 64, 32, 64 * 6, &format)
        .unwrap()
        .with_origin(&origin);
    let encode = |view, cicp| {
        let mut metadata = Metadata::none()
            .with_content_light_level(job_cll)
            .with_mastering_display(mastering)
            .with_diffuse_white(DiffuseWhite::BT2408);
        metadata.cicp = cicp;
        EncoderConfig::new()
            .with_threads(1)
            .with_lossless(true)
            .shared_job()
            .with_unfiltered_metadata(metadata)
            .encode(view)
            .unwrap()
    };
    let active = Cicp::new(9, 16, 0, false);
    for (view, cicp, expected_cll, expected_mastering, expected_white) in [
        (
            view.clone(),
            Some(active),
            Some(job_cll),
            Some(mastering),
            Some(DiffuseWhite::BT2408),
        ),
        (
            view.clone()
                .with_hdr(HdrMetadata::new(Some(pixel_cll), None)),
            None,
            Some(pixel_cll),
            Some(mastering),
            Some(DiffuseWhite::BT2408),
        ),
        (
            view.with_hdr(HdrMetadata::new(Some(pixel_cll), None)),
            Some(Cicp::SRGB),
            Some(pixel_cll),
            None,
            None,
        ),
    ] {
        let encoded = encode(view, cicp);
        let context = encoded.extensions().get::<FrameInfo<'static>>().unwrap();
        assert_eq!(context.hdr.content_light_level, expected_cll);
        assert_eq!(context.hdr.mastering, expected_mastering);
        let decoded = jpeg_xs::codec::DecoderConfig::default()
            .with_frame_context(context.clone())
            .decode(encoded.data())
            .unwrap();
        assert_eq!(decoded.pixel_format().transfer(), Some(Transfer::Pq));
        assert_eq!(decoded.pixel_format().range(), Some(SignalRange::Narrow));
        assert_eq!(decoded.pixel_format().diffuse_white(), expected_white);
        assert_eq!(decoded.pixels().origin().unwrap().cicp(), Some(Cicp::SRGB));
        assert_eq!(decoded.pixels().hdr(), context.hdr);
        let row: &[u16] = bytemuck::cast_slice(decoded.pixels().row(0));
        assert_eq!(row, &codes[..64 * 3]);
    }
}

#[cfg(feature = "zencodec")]
#[test]
fn shared_rgb_keeps_high_depth_codes_and_supplied_hdr_facts() {
    use zencodec::{
        decode::{DecodeJob as _, DecoderConfig as _, SourceColor},
        encode::EncodeJob as _,
    };
    use zenpixels::{
        PixelFormat, PixelView, SampleLayout,
        hdr::{HlgRendering, HlgRenderingParams, Nits},
    };

    for (depth, tc, full, packing) in [
        (10, 16, false, BitPacking::P010),
        (12, 18, true, BitPacking::U12_LSB),
    ] {
        let cicp = Cicp::new(9, tc, 0, full);
        let active_transfer = if tc == 16 {
            Transfer::Pq
        } else {
            let rendering = HlgRendering::new(HlgRenderingParams::new(
                Nits::new_positive(1400.0).unwrap(),
                0.025,
                1.27,
            ))
            .unwrap();
            Transfer::Hlg(HlgMode::Display(rendering))
        };
        let active_range = if full {
            SignalRange::Full
        } else {
            SignalRange::Narrow
        };
        let color = ColorSpace::rgb(
            Primaries::Bt2020,
            active_transfer,
            active_range,
            AlphaMode::None,
            Some(DiffuseWhite::BT2408),
        );
        let original_cicp = Cicp::new(1, 1, 1, true);
        let origin = ColorOrigin::from_cicp(original_cicp);
        let layout = SampleLayout::RGB16.try_with_packing(packing).unwrap();
        let spec = PixelFormat::new(layout, color).unwrap();
        let stride = 64 * 3 + 7;
        let words: Vec<u16> = (0..stride * 32)
            .map(|i| {
                let levels: [u16; 6] = if depth == 10 {
                    [64, 65, 939, 940, 256, 768]
                } else {
                    [0, 1, 4094, 4095, 2048, 64]
                };
                let val = levels[(i % stride + i / stride) % levels.len()];
                if depth == 10 {
                    (val << 6) | 63
                } else {
                    val | 0xf000
                }
            })
            .collect();
        let view = PixelView::new(bytemuck::cast_slice(&words), 64, 32, stride * 2, &spec).unwrap();
        let view = view.with_origin(&origin).with_hdr(HdrMetadata::new(
            Some(ContentLightLevel::new(1367, 375)),
            Some(MasteringDisplay::DISPLAY_P3_1000),
        ));
        let stream = EncoderConfig::new()
            .with_threads(1)
            .with_lossless(true)
            .shared_job()
            .encode(view)
            .unwrap();
        let external = stream
            .extensions()
            .get::<zenpixels::stream::FrameInfo<'static>>()
            .unwrap();
        let encoded_format = external.packed_format().unwrap();
        assert_eq!(encoded_format.transfer(), Some(active_transfer));
        assert_eq!(
            encoded_format.layout().packing(),
            BitPacking::lsb(depth).unwrap()
        );
        assert_eq!(
            external
                .hdr
                .content_light_level
                .unwrap()
                .max_content_light_level,
            1367
        );
        assert_eq!(external.hdr.mastering.unwrap().max_luminance, 1000.0);
        let from_context =
            jpeg_xs::codec::DecoderConfig::default().with_frame_context(external.clone());
        let info = from_context.clone().job().probe(stream.data()).unwrap();
        assert_eq!(info.source_color.cicp, Some(original_cicp));
        assert_eq!(info.source_color.bit_depth, Some(depth));
        zencodec_testkit::check_incremental_contract(from_context.clone(), stream.data()).unwrap();
        let restored = from_context.decode(stream.data()).unwrap();
        assert_eq!(restored.pixel_format().transfer(), Some(active_transfer));
        assert_eq!(restored.pixel_format().range(), Some(active_range));
        assert_eq!(
            restored.pixel_format().diffuse_white(),
            Some(DiffuseWhite::BT2408)
        );
        assert_eq!(
            restored.pixels().origin().unwrap().cicp(),
            Some(original_cicp)
        );
        assert_eq!(restored.pixels().hdr(), external.hdr);
        let mut wrong_context = external.clone();
        wrong_context.width += 1;
        assert!(
            jpeg_xs::codec::DecoderConfig::default()
                .with_frame_context(wrong_context)
                .job()
                .probe(stream.data())
                .is_err()
        );
        let mut source = SourceColor::default()
            .with_cicp(cicp)
            .with_bit_depth(depth)
            .with_content_light_level(ContentLightLevel::new(1367, 375))
            .with_mastering_display(MasteringDisplay::DISPLAY_P3_1000);
        source.diffuse_white = Some(DiffuseWhite::BT2408);
        let dec = jpeg_xs::codec::DecoderConfig::default().with_rgb_components();
        let bare = dec.clone().decode(stream.data()).unwrap();
        assert_eq!(bare.pixel_format().transfer(), None);
        assert_eq!(bare.pixel_format().primaries(), None);
        assert_eq!(bare.pixel_format().range(), None);
        assert!(bare.pixels().hdr().is_empty());

        let tagged = dec.clone().with_source_color(source.clone());
        let info = tagged.clone().job().probe(stream.data()).unwrap();
        assert_eq!(info.source_color.cicp, Some(Cicp::new(9, tc, 0, full)));
        assert_eq!(info.source_color.bit_depth, Some(depth));
        zencodec_testkit::check_incremental_contract(tagged.clone(), stream.data()).unwrap();
        let out = tagged.decode(stream.data()).unwrap();
        assert_eq!(out.pixel_format().layout().effective_bits(), depth);
        assert_eq!(out.pixel_format().primaries(), Some(Primaries::Bt2020));
        assert_eq!(out.pixel_format().transfer(), Transfer::from_cicp(tc));
        assert_eq!(
            out.pixel_format().range(),
            Some(if full {
                SignalRange::Full
            } else {
                SignalRange::Narrow
            })
        );
        assert_eq!(
            out.pixel_format().diffuse_white(),
            Some(DiffuseWhite::BT2408)
        );
        assert_eq!(out.pixels().origin().unwrap().cicp(), Some(cicp));
        assert_eq!(
            out.pixels().hdr().content_light_level.unwrap(),
            ContentLightLevel::new(1367, 375)
        );
        let master = out.pixels().hdr().mastering.unwrap();
        assert_eq!(
            (master.max_luminance, master.min_luminance),
            (1000.0, 0.0001)
        );
        let c = zenjpegxs_cref::decode(stream.data(), 1, false, 0, false, 0).unwrap();
        for y in 0..32usize {
            assert_eq!(restored.pixels().row(y as u32), out.pixels().row(y as u32));
            let row: &[u16] = bytemuck::cast_slice(out.pixels().row(y as u32));
            for x in 0..64 {
                for ch in 0..3 {
                    let expected = if depth == 10 {
                        words[y * stride + x * 3 + ch] >> 6
                    } else {
                        words[y * stride + x * 3 + ch] & 4095
                    };
                    let offset = 2 * (y * 64 + x);
                    assert_eq!(row[x * 3 + ch], expected);
                    assert_eq!(c.planes[ch][offset..offset + 2], expected.to_ne_bytes());
                }
            }
        }
        let mismatch = dec.with_source_color(source.with_cicp(Cicp::new(9, tc, 9, full)));
        assert!(mismatch.job().probe(stream.data()).is_err());
    }
}
