use crate::{
    ColourFormat, Decoder, DecoderConfig, DecoderOutputFormat, EncoderConfig, EncoderSession,
    EncoderSessionConfig, Error, ImageRef, PlanesRef, ProxyMode, test_input::TestInput,
};
use alloc::vec;
use zenpixels::{
    BitPacking, ChannelOrder, ColorSpace, DepthKind, GridRegistration, ImageView, Orientation,
    PixelFormat, PixelRect, PixelView, PlanarBuf, PlanarView, PlanarViewMut, PlaneFormat,
    PlaneGroupView, PlaneRole, PlaneView, PlaneViewMut, RowAlign, SampleLayout, SampleStride,
    SampleType, SignalRange,
};

#[test]
fn strided_typed_planes_match_c_with_subsampling_alpha_and_high_precision() {
    use PlaneRole::*;
    for (format, height, depth, alignment, lossless, proxy, roles, chroma) in [
        (
            ColourFormat::Yuv422Alpha,
            35,
            14,
            false,
            true,
            ProxyMode::Full,
            &[Y, Cb, Cr, Alpha][..],
            (2, 1),
        ),
        (
            ColourFormat::Yuv420,
            38,
            10,
            true,
            false,
            ProxyMode::Half,
            &[Y, Cb, Cr][..],
            (2, 2),
        ),
    ] {
        let config = EncoderSessionConfig {
            format,
            width: 66,
            height,
            bit_depth: depth,
            msb_aligned: alignment,
            lossless,
            bpp_numerator: 8,
            threads: 1,
            ..Default::default()
        };
        let layout = EncoderSession::new(config.clone()).unwrap().layout();
        let input = TestInput::new(layout, 107, alignment);
        let PlanesRef::U16(samples) = input.planes() else {
            unreachable!()
        };
        let packing = if alignment {
            BitPacking::msb(depth)
        } else {
            BitPacking::lsb(depth)
        }
        .unwrap();
        let view_for = |i: usize| {
            let (sx, sy) = if matches!(roles[i], Cb | Cr) {
                chroma
            } else {
                (1, 1)
            };
            let (w, h) = (66u32.div_ceil(sx), height.div_ceil(sy));
            let plane = PlaneFormat::new(roles[i], SampleType::U16)
                .with_subsampling(sx as u8, sy as u8)
                .try_with_packing(packing)
                .unwrap();
            let (data, stride) = samples[i];
            // Leave the final row's padding outside the borrow.
            let data = &data[..(h as usize - 1) * stride + w as usize];
            PlaneView::from_samples_strided(data, w, h, SampleStride(stride), plane).unwrap()
        };
        let mut views = [view_for(2), view_for(0), view_for(1), view_for(0)];
        if roles.len() == 4 {
            views[3] = view_for(3);
        }
        let planar = PlanarView::new(66, height, &views[..roles.len()])
            .unwrap()
            .with_range_override(SignalRange::Narrow);
        let image = ImageRef::from_image(&ImageView::from_primary(planar.clone())).unwrap();
        assert_eq!(image.layout(), layout);
        assert_eq!(image.is_msb_aligned(), alignment);
        let PlanesRef::U16(borrowed) = image.planes() else {
            unreachable!()
        };
        for i in 0..roles.len() {
            assert_eq!(borrowed[i].0.as_ptr(), samples[i].0.as_ptr());
            assert_eq!(borrowed[i].1, samples[i].1);
        }
        assert_eq!(planar.effective_range(), Some(SignalRange::Narrow));
        let wrong_phase = planar.crop(PixelRect::new(1, 0, 64, height)).unwrap();
        assert!(ImageRef::from_planar(&wrong_phase).is_err());
        assert!(ImageRef::from_planar(&planar.with_orientation(Orientation::Rotate180)).is_err());
        let encoded = EncoderConfig::from_native_for_test(config.clone())
            .encode(image)
            .unwrap();
        assert_eq!(encoded.data, input.oracle(&config));

        let c_proxy = u32::from(proxy == ProxyMode::Half);
        let reference =
            zenjpegxs_cref::decode(&encoded.data, 1, false, c_proxy, alignment, 7).unwrap();
        let mut decoder = Decoder::new(
            &encoded.data,
            DecoderConfig {
                proxy,
                msb_aligned: alignment,
                threads: 1,
                ..Default::default()
            },
        )
        .unwrap();
        let (owned, info) = decoder.decode_planar(&encoded.data).unwrap();
        assert_eq!(info.bytes_consumed, encoded.data.len());
        assert_eq!(owned.size(), (reference.width, reference.height));
        assert_eq!(owned.effective_range(), None);
        let strides = reference.widths.map(|w| w as usize + 7);
        for (i, plane) in owned.as_view().planes().iter().enumerate() {
            assert_eq!(decoder.component_bit_depth(i), Some(depth));
            assert_eq!(plane.size(), (reference.widths[i], reference.heights[i]));
            assert_eq!(plane.format(), view_for(i).format());
            for y in 0..plane.height() {
                let start = y as usize * strides[i] * 2;
                let end = start + plane.width() as usize * 2;
                assert_eq!(plane.row(y), &reference.planes[i][start..end]);
            }
        }
        assert_eq!(decoder.component_bit_depth(roles.len()), None);

        let mut wrong_formats: alloc::vec::Vec<_> = (0..roles.len())
            .map(|i| decoder.plane_format(i).unwrap())
            .collect();
        wrong_formats[0] = wrong_formats[0].try_with_packing(BitPacking::Full).unwrap();
        let mut wrong = PlanarBuf::new_zeroed(
            reference.width,
            reference.height,
            &wrong_formats,
            RowAlign::Tight,
        )
        .unwrap();
        assert!(
            matches!(decoder.decode_into_planar(&encoded.data, &mut wrong.as_view_mut()),
            Err(e) if matches!(e.error(), Error::BadParameter))
        );
        assert!(
            wrong
                .as_view()
                .planes()
                .iter()
                .all(|p| p.row(0).iter().all(|&b| b == 0))
        );

        let mut output = reference
            .planes
            .each_ref()
            .map(|p| vec![0xa5a5u16; p.len() / 2]);
        let mut views = [const { None }; 4];
        for (i, data) in output.iter_mut().take(roles.len()).enumerate() {
            views[i] = Some(
                PlaneViewMut::from_samples_strided(
                    data,
                    reference.widths[i],
                    reference.heights[i],
                    SampleStride(strides[i]),
                    decoder.plane_format(i).unwrap(),
                )
                .unwrap(),
            );
        }
        let [y, cb, cr, alpha] = views;
        let mut target = match alpha {
            Some(alpha) => PlanarViewMut::from_array(
                reference.width,
                reference.height,
                [cr.unwrap(), y.unwrap(), alpha, cb.unwrap()],
            ),
            None => PlanarViewMut::from_array(
                reference.width,
                reference.height,
                [cr.unwrap(), y.unwrap(), cb.unwrap()],
            ),
        }
        .unwrap()
        .with_range_override(SignalRange::Narrow);
        decoder
            .decode_into_planar(&encoded.data, &mut target)
            .unwrap();
        assert_eq!(target.effective_range(), Some(SignalRange::Narrow));
        for (i, data) in output.iter().take(roles.len()).enumerate() {
            assert_eq!(bytemuck::cast_slice::<_, u8>(data), reference.planes[i]);
        }
    }
}

#[test]
fn packed_zenpixels_input_matches_c_on_odd_rasters() {
    for (sample, depth, packing) in [
        (SampleType::U8, 8, BitPacking::Full),
        (SampleType::U16, 9, BitPacking::lsb(9).unwrap()),
        (SampleType::U16, 14, BitPacking::lsb(14).unwrap()),
    ] {
        let config = EncoderSessionConfig {
            width: 65,
            height: 35,
            bit_depth: depth,
            format: ColourFormat::PackedYuv444OrRgb,
            threads: 1,
            lossless: true,
            ..Default::default()
        };
        let layout = EncoderSession::new(config.clone()).unwrap().layout();
        let input = TestInput::new(layout, 131, false);
        let pixels = PixelFormat::new(
            SampleLayout::new(sample, ChannelOrder::Rgb)
                .try_with_packing(packing)
                .unwrap(),
            ColorSpace::untagged(3, zenpixels::AlphaMode::None),
        )
        .unwrap();
        let (data, stride) = match input.planes() {
            PlanesRef::U8(p) => p[0],
            PlanesRef::U16(p) => (bytemuck::cast_slice(p[0].0), p[0].1 * 2),
            _ => unreachable!(),
        };
        let view = PixelView::new(data, 65, 35, stride, &pixels).unwrap();
        if depth > 8 {
            let full = PixelFormat::new(
                SampleLayout::new(sample, ChannelOrder::Rgb),
                ColorSpace::untagged(3, zenpixels::AlphaMode::None),
            )
            .unwrap();
            let unsupported = PixelView::new(data, 65, 35, stride, &full).unwrap();
            assert!(matches!(ImageRef::from_pixels(&unsupported), Err(e)
                if matches!(e.error(), Error::UnsupportedConfiguration(_))));
        }
        assert!(
            ImageRef::from_pixels(&view.clone().with_orientation(Orientation::Rotate180)).is_err()
        );
        let encoded = EncoderConfig::from_native_for_test(config.clone())
            .encode(ImageRef::from_image(&ImageView::from_primary(view)).unwrap())
            .unwrap();
        assert_eq!(encoded.data, input.oracle(&config));
        let mut decoder = Decoder::new(
            &encoded.data,
            DecoderConfig {
                threads: 1,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(decoder.decode_planar(&encoded.data[..4]).is_err());
        let (decoded, _) = decoder.decode_planar(&encoded.data).unwrap();
        assert_eq!(decoded.size(), (65, 35));
        let view = decoded.as_view();
        for (c, plane) in view.planes().iter().enumerate() {
            assert_eq!(plane.format().role(), PlaneRole::Generic(c as u16));
            for y in 0..35 {
                let lane = sample.byte_size();
                for x in 0..65 {
                    let source = y as usize * stride + (x * 3 + c) * lane;
                    assert_eq!(
                        &plane.row(y)[x * lane..(x + 1) * lane],
                        &data[source..source + lane]
                    );
                }
            }
        }
    }
}

#[test]
fn typed_admission_rejects_precision_loss_group_loss_and_mislabeled_output() {
    let planes = [100u8; 64 * 64];
    let wide = [400u16; 64 * 64];
    let green = PlaneView::from_samples(
        &wide,
        64,
        64,
        PlaneFormat::new(PlaneRole::G, SampleType::U16)
            .try_with_packing(BitPacking::U10_LSB)
            .unwrap(),
    )
    .unwrap();
    let plane = |role| {
        PlaneView::from_samples(&planes, 64, 64, PlaneFormat::new(role, SampleType::U8)).unwrap()
    };
    let rgb = PlanarView::new(64, 64, &[plane(PlaneRole::R), green, plane(PlaneRole::B)]).unwrap();
    assert!(matches!(ImageRef::from_planar(&rgb), Err(e)
        if matches!(e.error(), Error::UnsupportedConfiguration(_))));

    let rgb = PlanarView::new(
        64,
        64,
        &[
            plane(PlaneRole::R),
            plane(PlaneRole::G),
            plane(PlaneRole::B),
        ],
    )
    .unwrap();
    let depth = PlanarView::new(64, 64, &[plane(PlaneRole::Generic(0))]).unwrap();
    let groups = [PlaneGroupView::depth(
        depth,
        DepthKind::Linear,
        GridRegistration::CoSited,
    )];
    let grouped = ImageView::with_groups(rgb.clone(), &groups).unwrap();
    assert!(matches!(ImageRef::from_image(&grouped), Err(e)
        if matches!(e.error(), Error::UnsupportedConfiguration(_))));

    let stream = EncoderConfig::new()
        .with_threads(1)
        .encode(ImageRef::from_planar(&rgb).unwrap())
        .unwrap();
    let mut decoder = Decoder::new(
        &stream.data,
        DecoderConfig {
            threads: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let mut data = [[0xa5u8; 64 * 64]; 3];
    let [r, g, b] = data.each_mut();
    let target = |buf, role| {
        PlaneViewMut::from_samples(buf, 64, 64, PlaneFormat::new(role, SampleType::U8)).unwrap()
    };
    let mut target = PlanarViewMut::from_array(
        64,
        64,
        [
            target(r, PlaneRole::R),
            target(g, PlaneRole::G),
            target(b, PlaneRole::B),
        ],
    )
    .unwrap();
    // Without RCT, the stream declares three generic components.
    target.set_orientation(Orientation::Rotate180);
    assert!(
        matches!(decoder.decode_into_planar(&stream.data, &mut target), Err(e)
        if matches!(e.error(), Error::BadParameter))
    );
    target.set_orientation(Orientation::Identity);
    assert!(
        matches!(decoder.decode_into_planar(&stream.data, &mut target), Err(e)
        if matches!(e.error(), Error::BadParameter))
    );
    assert_eq!(data, [[0xa5; 64 * 64]; 3]);
}

#[test]
fn typed_precision_checks_do_not_change_legacy_mixed_depth_decode() {
    let rgb = [100u8; 64 * 64];
    let layout = [(&rgb[..], 64); 4];
    let mut stream = EncoderConfig::new()
        .with_threads(1)
        .encode(ImageRef::from_u8(64, 64, ColourFormat::Rgb, layout).unwrap())
        .unwrap()
        .data;
    let marker = stream
        .windows(2)
        .position(|b| b == crate::header::CDT.to_be_bytes())
        .unwrap();
    stream[marker + 6] = 10; // Second component, leaving the first at 8.
    let mut decoder = Decoder::new(
        &stream,
        DecoderConfig {
            threads: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(decoder.component_bit_depth(0), Some(8));
    assert_eq!(decoder.component_bit_depth(1), Some(10));
    assert!(decoder.plane_format(0).is_none());
    assert!(matches!(decoder.decode_planar(&stream), Err(e)
        if matches!(e.error(), Error::UnsupportedConfiguration(_))));
    let mut output = [[0u8; 64 * 64]; 4];
    decoder
        .decode(
            &stream,
            crate::PlanesMut::U8(output.each_mut().map(|p| (&mut p[..], 64))),
        )
        .unwrap();
    let reference = zenjpegxs_cref::decode(&stream, 1, false, 0, false, 0).unwrap();
    for (c, data) in output.iter().take(reference.count).enumerate() {
        assert_eq!(data[..], reference.planes[c]);
    }
    assert!(
        Decoder::new(
            &stream,
            DecoderConfig {
                output_format: DecoderOutputFormat::PackedV210,
                threads: 1,
                ..Default::default()
            }
        )
        .is_err()
    );
}

#[test]
fn typed_msb_padding_is_ignored_in_planar_encoding() {
    for profile in [crate::CpuProfile::LowLatency, crate::CpuProfile::LowCpu] {
        check_typed_msb_padding(ColourFormat::Rgb, profile, false);
    }
}

#[test]
fn typed_msb_padding_is_ignored_in_packed_encoding() {
    check_typed_msb_padding(
        ColourFormat::PackedYuv444OrRgb,
        crate::CpuProfile::LowLatency,
        false,
    );
}

#[test]
fn typed_msb_padding_is_ignored_before_reversible_rgb_transform() {
    check_typed_msb_padding(ColourFormat::Rgb, crate::CpuProfile::LowLatency, true);
}

fn check_typed_msb_padding(
    colour: ColourFormat,
    profile: crate::CpuProfile,
    color_transform: bool,
) {
    let (width, height) = (64, 64);
    let packed = colour == ColourFormat::PackedYuv444OrRgb;
    let config = EncoderSessionConfig {
        width,
        height,
        format: colour,
        bit_depth: 10,
        msb_aligned: true,
        color_transform,
        cpu_profile: profile,
        threads: 4,
        bpp_numerator: 8,
        slice_packetization: true,
        ..Default::default()
    };
    let columns = if packed {
        width as usize * 3
    } else {
        width as usize
    };
    let stride = columns + 7;
    let make_planes = |padding| {
        core::array::from_fn::<_, 4, _>(|c| {
            if c >= if packed { 1 } else { 3 } {
                return alloc::vec::Vec::new();
            }
            (0..stride * (height as usize - 1) + columns)
                .map(|i| {
                    let x = i % stride;
                    let y = i / stride;
                    let (x, c) = if packed { (x / 3, x % 3) } else { (x, c) };
                    let code = ((x * 39 + y * 67 + x * y + c * 101) % 1024) as u16;
                    (code << 6) | padding
                })
                .collect::<alloc::vec::Vec<_>>()
        })
    };
    let clean = make_planes(0);
    let dirty = make_planes(63);
    let c_encode = |planes: &[alloc::vec::Vec<u16>; 4]| {
        let bytes = planes
            .each_ref()
            .map(|p| bytemuck::cast_slice::<u16, u8>(p).to_vec());
        zenjpegxs_cref::encode(
            &crate::oracle_config::c_config(&config, false, 1),
            &bytes,
            [stride as u32; 4],
        )
        .unwrap()
    };
    let expected = c_encode(&clean);
    let raw_dirty = c_encode(&dirty);
    assert_ne!(raw_dirty, expected, "raw padding witness for {config:?}");
    let raw = ImageRef::from_u16(
        width,
        height,
        10,
        colour,
        dirty.each_ref().map(|p| (&p[..], stride)),
    )
    .unwrap()
    .with_msb_alignment(true)
    .unwrap();
    let packing = BitPacking::P010;
    let pixel_format = PixelFormat::new(
        SampleLayout::new(SampleType::U16, ChannelOrder::Rgb)
            .try_with_packing(packing)
            .unwrap(),
        ColorSpace::untagged(3, zenpixels::AlphaMode::None),
    )
    .unwrap();
    let [typed_clean, typed_dirty] = [&clean, &dirty].map(|planes| {
        if packed {
            let view = PixelView::new(
                bytemuck::cast_slice(planes[0].as_slice()),
                width,
                height,
                stride * 2,
                &pixel_format,
            )
            .unwrap();
            ImageRef::from_pixels(&view).unwrap()
        } else {
            let plane = |c: usize, role| {
                PlaneView::from_samples_strided(
                    &planes[c],
                    width,
                    height,
                    SampleStride(stride),
                    PlaneFormat::new(role, SampleType::U16)
                        .try_with_packing(packing)
                        .unwrap(),
                )
                .unwrap()
            };
            let view = PlanarView::new(
                width,
                height,
                &[
                    plane(0, PlaneRole::R),
                    plane(1, PlaneRole::G),
                    plane(2, PlaneRole::B),
                ],
            )
            .unwrap();
            ImageRef::from_planar(&view).unwrap()
        }
    });
    let mut lossless = config.clone();
    lossless.lossless = true;
    lossless.slice_packetization = false;
    assert!(EncoderSession::new(lossless.clone()).is_err());
    let mut lossless_encoder = EncoderConfig::from_native_for_test(lossless.clone())
        .job()
        .encoder()
        .unwrap();
    assert!(lossless_encoder.encode(raw).is_err());
    lossless.msb_aligned = false;
    let lsb = clean
        .each_ref()
        .map(|p| p.iter().map(|v| v >> 6).collect::<alloc::vec::Vec<_>>());
    let lsb_codes = lsb.each_ref().map(|p| (&p[..], stride));
    let lsb_image = ImageRef::from_u16(width, height, 10, colour, lsb_codes).unwrap();
    let oracle_input = lsb
        .each_ref()
        .map(|p| bytemuck::cast_slice::<u16, u8>(p).to_vec());
    let lossless_expected = zenjpegxs_cref::encode(
        &crate::oracle_config::c_config(&lossless, false, 1),
        &oracle_input,
        [stride as u32; 4],
    )
    .unwrap();
    let mut lossless_output = lossless_encoder.encode(lsb_image).unwrap();
    for image in [typed_clean, typed_dirty, lsb_image, typed_dirty] {
        lossless_encoder
            .encode_into(image, &mut lossless_output)
            .unwrap();
        assert!(
            lossless_output.data == lossless_expected,
            "lossless input for {lossless:?}"
        );
    }
    assert!(
        lossless_encoder
            .encode_into(raw, &mut lossless_output)
            .is_err()
    );
    assert!(lossless_output.data.is_empty());
    let options = EncoderConfig::from_native_for_test(config.clone());
    let mut retained = options.clone().job().encoder().unwrap();
    let mut output = retained.encode(typed_clean).unwrap();
    assert!(output.data == expected, "clean input for {config:?}");
    retained.encode_into(raw, &mut output).unwrap();
    assert!(output.data == raw_dirty, "raw input for {config:?}");
    retained.encode_into(typed_dirty, &mut output).unwrap();
    assert!(output.data == expected, "typed padded input for {config:?}");
    let direct = options.encode(typed_dirty).unwrap();
    assert!(direct.data == expected, "one-shot encoding for {config:?}");
    retained.encode_into(raw, &mut output).unwrap();
    assert!(
        output.data == raw_dirty,
        "switch back to raw input for {config:?}"
    );
    let mut packets = retained.packets(typed_dirty).unwrap();
    let mut streamed = alloc::vec::Vec::new();
    while let Some(packet) = packets.next_packet().unwrap() {
        streamed.extend_from_slice(packet);
    }
    assert!(streamed == expected, "packet encoding for {config:?}");
    drop(packets);
    retained.encode_into(typed_dirty, &mut output).unwrap();
    let c_pixels = zenjpegxs_cref::decode(&expected, 1, false, 0, false, 0).unwrap();
    let mut decoder = Decoder::new(
        &output.data,
        DecoderConfig {
            threads: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let (pixels, _) = decoder.decode_planar(&output.data).unwrap();
    for (i, plane) in pixels.as_view().planes().iter().enumerate() {
        assert!(
            plane.tight_bytes_eq(&c_pixels.planes[i]),
            "component {i} for {config:?}"
        );
    }
}
