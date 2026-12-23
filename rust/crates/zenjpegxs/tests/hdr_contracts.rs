use jpeg_xs::{Decoder, DecoderConfig, EncoderConfig};
use zenpixels::{
    AlphaMode, BitPacking, ChromaSiting, Cicp, ColorOrigin, ColorSpace, ContentLightLevel,
    DiffuseWhite, HdrMetadata, HlgMode, MasteringDisplay, MatrixCoefficients, PlanarView,
    PlaneFormat, PlaneRole, PlaneView, Primaries, SampleStride, SampleType, SignalRange, Transfer,
    stream::SignalInfo,
};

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
            .encode_planar(&views[0])
            .unwrap();
        assert_eq!(
            stream.data,
            options
                .clone()
                .with_lossless(true)
                .encode(
                    jpeg_xs::ImageRef::from_planar(
                        &PlanarView::new(64, 32, views[0].planes()).unwrap(),
                    )
                    .unwrap()
                )
                .unwrap()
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
        let bare = decoder.decode_planar(&stream.data).unwrap().0;
        assert!(bare.color().is_none());
        assert!(bare.effective_range().is_none());
        assert!(bare.origin().is_none());
        assert!(bare.hdr().is_empty());
        let tagged = decoder
            .decode_planar_with_context(&stream.data, &context)
            .unwrap()
            .0;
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
                .decode_planar_with_context(&stream.data, &wrong_geometry)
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
                .decode_planar_with_context(&stream.data, &conflict)
                .is_err()
        );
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
                .decode_planar_with_context(&stream.data, &conflict)
                .is_err()
        );
        let lossy = options.with_bpp(8.0);
        let a = lossy.clone().encode_planar(&views[0]).unwrap().0;
        let (b, context_msb) = lossy.encode_planar(&views[1]).unwrap();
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
            .decode_planar_with_context(&b.data, &context_msb)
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
    let proxy = codec::DecoderConfig::new(DecoderConfig {
        proxy: jpeg_xs::ProxyMode::Half,
        threads: 1,
        ..Default::default()
    })
    .with_frame_context(context)
    .decode(lossy.data())
    .unwrap();
    assert_eq!((proxy.pixels().width(), proxy.pixels().height()), (32, 16));
    assert_eq!(proxy.pixel_format().layout().effective_bits(), 12);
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
