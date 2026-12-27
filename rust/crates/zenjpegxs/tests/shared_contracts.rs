#![cfg(feature = "zencodec")]
use jpeg_xs::{EncoderConfig, codec};
use zencodec::{Cicp, decode::DecoderConfig as _, encode::EncodeJob as _};
fn encoder() -> EncoderConfig {
    EncoderConfig::new()
        .with_lossless(true)
        .with_threads(1)
        .with_raw_mode_disabled(false)
        .with_decomposition(1, 1)
        .with_slice_height(65535)
}
fn decoder() -> codec::DecoderConfig {
    codec::DecoderConfig::default()
        .with_rgb_components()
        .with_source_color(zencodec::decode::SourceColor::default().with_cicp(Cicp::SRGB))
}

#[test]
fn shared_packed_orientation_reconciles_view_and_job() {
    use zencodec::{
        Metadata, Orientation, ResourceLimits,
        encode::{EncodeDeclaration, EncodeOrientation, Encoder as _, OrientationPlan},
    };
    use zenpixels::{
        AlphaMode, BitPacking, ColorSpace, PixelBuf, PixelFormat, Primaries, SampleLayout,
        SignalRange, Transfer, stream::FrameInfo,
    };

    let sdr = PixelBuf::from_samples(
        (0..64 * 32 * 3)
            .map(|i| ((i * 73 + i / 47) % 256) as u8)
            .collect::<Vec<_>>(),
        64,
        32,
        PixelFormat::RGB8_SRGB,
    )
    .unwrap();
    let sdr = sdr.with_hdr(zenpixels::HdrMetadata::new(
        Some(zenpixels::ContentLightLevel::new(1400, 400)),
        None,
    ));
    let hdr = PixelBuf::from_samples(
        (0..64 * 32 * 3)
            .map(|i| ((((i * 73 + i / 47) % 1024) as u16) << 6) | 63)
            .collect::<Vec<_>>(),
        64,
        32,
        PixelFormat::new(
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
        .unwrap(),
    )
    .unwrap();
    for input in [sdr, hdr] {
        let original = input.as_view();
        let bpp = original.format().layout().bytes_per_pixel();
        let declaration = EncodeDeclaration::new(64, 32, original.format().clone());
        let width_limit = ResourceLimits::none().with_max_width(32);
        for (view, metadata) in [
            (Orientation::Identity, Orientation::Rotate90),
            (Orientation::Rotate90, Orientation::Identity),
            (Orientation::Rotate90, Orientation::Rotate90),
        ] {
            let job = encoder()
                .shared_job()
                .with_unfiltered_metadata(Metadata::none().with_orientation(metadata));
            assert_eq!(
                job.plan_encode(&declaration).unwrap().orientation,
                Some(OrientationPlan::baked(metadata))
            );
            let out = job
                .encoder()
                .unwrap()
                .encode(input.as_view().with_orientation(view))
                .unwrap();
            let context = out.extensions().get::<FrameInfo<'static>>().unwrap();
            assert_eq!((context.width, context.height), (32, 64));
            assert!(context.orientation.is_identity());
            assert_eq!(
                context.packed_format().unwrap().transfer(),
                original.format().transfer()
            );
            assert_eq!(context.hdr, original.hdr());
            let decoded = codec::DecoderConfig::default()
                .with_frame_context(context.clone())
                .decode(out.data())
                .unwrap();
            let pixels = decoded.pixels();
            assert_eq!(pixels.size(), (32, 64));
            for y in 0..32 {
                for x in 0..64usize {
                    let dst = (31 - y) as usize * bpp;
                    let src = x * bpp;
                    let actual = &pixels.row(x as u32)[dst..dst + bpp];
                    let source = &original.row(y)[src..src + bpp];
                    if bpp == 3 {
                        assert_eq!(actual, source);
                    } else {
                        for (&a, &s) in actual
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .zip(source.as_chunks::<2>().0)
                        {
                            assert_eq!(u16::from_ne_bytes(a), u16::from_ne_bytes(s) >> 6);
                        }
                    }
                }
            }
        }
        let view = input.as_view().with_orientation(Orientation::Rotate90);
        let limited = encoder().shared_job().with_limits(width_limit);
        assert!(limited.plan_encode(&declaration).is_err());
        assert!(limited.encode(view.clone()).is_ok());
        let declared = encoder()
            .shared_job()
            .with_limits(width_limit)
            .with_unfiltered_metadata(Metadata::none().with_orientation(Orientation::Rotate90));
        assert!(declared.plan_encode(&declaration).is_ok());
        let conflict = encoder()
            .shared_job()
            .with_unfiltered_metadata(Metadata::none().with_orientation(Orientation::FlipH));
        assert!(conflict.encoder().unwrap().encode(view.clone()).is_err());
        let preserve = encoder()
            .shared_job()
            .try_with_orientation_mode(EncodeOrientation::PreserveStored)
            .unwrap();
        assert!(preserve.encoder().unwrap().encode(view).is_err());
    }
}

#[test]
fn shared_decode_rejects_mixed_depth_with_first_component_at_eight_bits() {
    use zencodec::decode::{DecodeJob as _, Input, StepError};

    let image = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let frame = encoder()
        .with_lossless(false)
        .shared_job()
        .encode(image.as_slice())
        .unwrap();
    let mut stream = frame.data().to_vec();
    let cdt = stream.windows(2).position(|b| b == [0xff, 0x13]).unwrap();
    stream[cdt + 6] = 10;
    let native = jpeg_xs::Decoder::new(&stream, jpeg_xs::DecoderConfig::default()).unwrap();
    assert_eq!(native.component_bit_depth(0), Some(8));
    assert_eq!(native.component_bit_depth(1), Some(10));
    assert!(decoder().job().probe(&stream).is_err());
    assert!(decoder().job().output_info(&stream).is_err());
    assert!(decoder().decode(&stream).is_err());
    let mut incremental = decoder().job().dyn_incremental_decoder(&[]).unwrap();
    let mut sink = zencodec_io::CollectSink::new();
    let input = Input::new(0, &stream).with_total_len(stream.len() as u64);
    assert!(matches!(
        incremental.step(input, &mut sink, None),
        Err(StepError::Codec(_))
    ));
    assert_eq!(sink.width(), 0);

    for c in 0..3 {
        stream[cdt + 4 + 2 * c] = 7;
    }
    assert!(jpeg_xs::Decoder::new(&stream, jpeg_xs::DecoderConfig::default()).is_err());
    assert!(decoder().job().probe(&stream).is_err());
}

#[test]
fn shared_rgb_probe_refuses_a_raw_v210_output_request() {
    use zencodec::decode::DecodeJob as _;

    let image = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let frame = encoder().shared_job().encode(image.as_slice()).unwrap();
    let shared = codec::DecoderConfig::new(jpeg_xs::DecoderConfig {
        output_format: jpeg_xs::DecoderOutputFormat::PackedV210,
        ..Default::default()
    })
    .with_rgb_components();
    assert!(shared.clone().decode(frame.data()).is_err());
    assert!(shared.job().probe(frame.data()).is_err());
}
#[test]
fn shared_image_testkit() {
    // The codec has a fixed 4 bpp lossy default. The testkit's 40x24 RGBA
    // fixture is refused by the native encoder; use one admitting all fidelity
    // requests, retaining the same independent testkit assertions.
    let img = zencodec_testkit::TestImage::rgba8_gradient(256, 128);
    let e = encoder();
    let d = decoder();
    zencodec_testkit::check_pixel_roundtrip(e.clone(), d.clone(), &img).unwrap();
    zencodec_testkit::check_cross_path_pixel_equivalence(e.clone(), d.clone(), &img).unwrap();
    zencodec_testkit::check_orientation_roundtrip(e.clone(), d.clone(), &img).unwrap();
    zencodec_testkit::check_metadata_no_leak(e.clone(), d.clone(), &img).unwrap();
    zencodec_testkit::check_capability_honesty(e.clone(), d.clone(), &img).unwrap();
    zencodec_testkit::check_streaming_output_honesty(e.clone(), d.clone(), &img).unwrap();
    zencodec_testkit::check_fidelity_honesty(e.clone(), d.clone(), &img).unwrap();
    zencodec_testkit::check_color_context_consistency(e.clone(), d.clone(), &img).unwrap();
    zencodec_testkit::check_color_authority_spec(e.clone(), d.clone(), &img).unwrap();
    zencodec_testkit::check_native_hdr_roundtrip(e.clone(), d.clone()).unwrap();
    zencodec_testkit::check_gain_map_roundtrip(e, d).unwrap();
}

#[test]
fn shared_decode_rejects_lossless_bw_outside_precision_bounds() {
    let image = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let bytes = zencodec::encode::EncoderConfig::job(encoder())
        .encode(image.as_slice())
        .unwrap();
    for bw in [7, 21] {
        let mut changed = bytes.data().to_vec();
        let pih = changed.windows(2).position(|p| p == [0xff, 0x12]).unwrap();
        changed[pih + 23] = bw;
        assert!(
            decoder().decode(changed.as_slice()).is_err(),
            "shared decode accepted lossless Bw {bw}"
        );
    }
}

#[test]
fn shared_decode_error_preserves_trace_category_and_native_detail() {
    use zencodec::CodecErrorExt;
    let error = decoder().decode(b"malformed").unwrap_err();
    assert!(
        error.frame_count() >= 2,
        "adapter conversion should preserve and extend the native trace: {error:?}"
    );
    assert_eq!(
        error.error_category(),
        Some(zencodec::ErrorCategory::Image(
            zencodec::errors::ImageError::Malformed
        ))
    );
    assert_eq!(error.error().codec(), Some("jpegxs"));
    assert!(matches!(
        error.find_cause::<jpeg_xs::Error>(),
        Some(jpeg_xs::Error::InvalidBitstream | jpeg_xs::Error::BitstreamTooShort)
    ));
}

#[test]
fn raw_color_is_unknown() {
    let image = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let bytes = zencodec::encode::EncoderConfig::job(encoder())
        .encode(image.as_slice())
        .unwrap();
    let output = codec::DecoderConfig::default()
        .with_rgb_components()
        .decode(bytes.data())
        .unwrap();
    assert_eq!(
        output.pixel_format(),
        &zencodec::helpers::codec_spec(zenpixels::SampleLayout::RGB8)
    );
    assert_eq!(
        output.pixel_format().color().transfer(),
        Some(zenpixels::Transfer::Unknown)
    );
    assert!(output.info().source_color.cicp.is_none());
}
#[test]
fn shared_error_and_prefix_testkits() {
    let image = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let bytes = zencodec::encode::EncoderConfig::job(encoder())
        .encode(image.as_slice())
        .unwrap();
    zencodec_testkit::check_decode_error_envelope(decoder(), b"malformed").unwrap();
    zencodec_testkit::check_decode_truncation_series(decoder(), bytes.data()).unwrap();
    zencodec_testkit::check_decode_policy_admission(
        decoder(),
        bytes.data(),
        zencodec::decode::DecodePolicy::none(),
        zencodec::decode::DecodePolicy::untrusted_minimal(),
        false,
        &zencodec::Metadata::none().with_cicp(Cicp::SRGB),
    )
    .unwrap();
}

#[test]
fn incremental_testkit_fixed_rate_and_lossless() {
    for (image, transform) in [
        (zencodec_testkit::TestImage::rgb8_gradient(256, 128), false),
        (zencodec_testkit::TestImage::rgb8_gradient(256, 128), true),
        (zencodec_testkit::TestImage::rgba8_gradient(256, 128), false),
    ] {
        for lossless in [false, true] {
            let bytes = encoder()
                .with_color_transform(transform)
                .with_slice_height(16)
                .with_lossless(lossless)
                .shared_job()
                .encode(image.as_slice())
                .unwrap();
            zencodec_testkit::check_incremental_capability_honesty(decoder(), bytes.data())
                .unwrap();
            zencodec_testkit::check_incremental_contract(decoder(), bytes.data()).unwrap();
        }
    }
}

#[test]
fn cancellation_from_sink_begin_stops_before_rows() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use zencodec::{
        CodecErrorExt,
        decode::{DecodeJob, DecodeRowSink, SinkError},
        enough::{Stop, StopReason},
    };
    struct Stopper(Arc<AtomicBool>);
    impl Stop for Stopper {
        fn check(&self) -> Result<(), StopReason> {
            if self.0.load(Ordering::SeqCst) {
                Err(StopReason::TimedOut)
            } else {
                Ok(())
            }
        }
    }
    struct Sink {
        flag: Arc<AtomicBool>,
        rows: usize,
        finish: usize,
    }
    impl DecodeRowSink for Sink {
        fn begin(&mut self, _w: u32, _h: u32, _d: zenpixels::PixelFormat) -> Result<(), SinkError> {
            self.flag.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn provide_next_buffer(
            &mut self,
            _strip: zencodec::decode::RowStrip,
            _d: &zenpixels::PixelFormat,
        ) -> Result<zenpixels::PixelViewMut<'_>, SinkError> {
            self.rows += 1;
            Err("rows must not be requested after a stop".into())
        }
        fn finish(&mut self) -> Result<(), SinkError> {
            self.finish += 1;
            Ok(())
        }
    }
    let img = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let bytes = encoder().shared_job().encode(img.as_slice()).unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let mut sink = Sink {
        flag: flag.clone(),
        rows: 0,
        finish: 0,
    };
    let p = zencodec::SharedPulse::new(zencodec::how_far::StopOnly::new(Stopper(flag)));
    let error = decoder()
        .job()
        .with_pulse(p)
        .push_decoder(std::borrow::Cow::Borrowed(bytes.data()), &mut sink, &[])
        .unwrap_err();
    assert_eq!(
        error.error_category(),
        Some(zencodec::ErrorCategory::Stopped(StopReason::TimedOut))
    );
    assert_eq!((sink.rows, sink.finish), (0, 0));
}

#[test]
fn checked_operation_boundary_and_storage() {
    use zencodec::decode::{BoundaryAction, ControlledProgress, DecodeJob, Event, StepError};
    use zencodec::operation::DecodeOptions;
    use zencodec::storage::StorageBudget;
    let image = zencodec_testkit::TestImage::rgb8_gradient(128, 64);
    for lossless in [false, true] {
        let bytes = encoder()
            .with_slice_height(16)
            .with_lossless(lossless)
            .shared_job()
            .encode(image.as_slice())
            .unwrap();
        let codecs = zencodec::CodecSet::new().with_decoder(decoder());
        let request = DecodeOptions::new().require_pixel_format(zenpixels::PixelFormat::RGB8_SRGB);
        let budget = StorageBudget::new(1 << 20, 256);
        let mut dec = request.start_controlled(&codecs, budget.clone()).unwrap();
        let mut sink = zencodec_io::CollectSink::new();
        let input = |at| {
            zencodec::decode::Input::new(at as u64, &bytes.data()[at..])
                .with_total_len(bytes.len() as u64)
        };
        let ControlledProgress::Suspended { consumed, boundary } =
            dec.step_controlled(input(0), &mut sink, None).unwrap()
        else {
            panic!("missing interpretation boundary")
        };
        assert_eq!(sink.rows_written(), 0);
        assert_eq!(sink.width(), 0);
        assert_eq!(
            boundary.facts().pixel_format,
            Some(zenpixels::PixelFormat::RGB8_SRGB)
        );
        assert!(budget.reserved_bytes() > 0);
        let ControlledProgress::Suspended {
            consumed: again,
            boundary: held,
        } = dec
            .step_controlled(input(consumed), &mut sink, None)
            .unwrap()
        else {
            panic!("suspension not retained")
        };
        assert_eq!(again, 0);
        assert_eq!(held.id(), boundary.id());
        assert_eq!(sink.width(), 0);
        dec.resume(boundary.id(), BoundaryAction::AdoptInterpretation, None)
            .unwrap();
        let mut at = consumed;
        let mut first_rows = None;
        let mut done = false;
        for _ in 0..bytes.len() * 4 + 1000 {
            match dec.step_controlled(input(at), &mut sink, None).unwrap() {
                ControlledProgress::Decode(progress) => {
                    at += progress.consumed;
                    match progress.event {
                        Event::Rows { .. } => {
                            first_rows.get_or_insert(at);
                        }
                        Event::Done(_) => {
                            done = true;
                            break;
                        }
                        _ => {}
                    }
                }
                _ => panic!("unexpected second interpretation boundary"),
            }
        }
        assert!(done);
        assert!(sink.finished());
        assert_eq!(sink.rows_written(), 64);
        assert_eq!(first_rows.unwrap() < bytes.len(), !lossless);
        let output = decoder().decode(bytes.data()).unwrap();
        assert_eq!(
            sink.bytes(),
            output.pixels().to_contiguous_bytes().unwrap().as_ref()
        );
        assert!(dec.take_details().is_some());
        assert!(dec.take_details().is_none());
        drop(dec);
        assert_eq!(budget.reserved_bytes(), 0);
        assert_eq!(budget.reserved_objects(), 0);
        let zero = StorageBudget::new(0, 0);
        let mut refused = decoder()
            .job()
            .dyn_controlled_decoder(&[], zero.clone())
            .unwrap();
        let mut empty = zencodec_io::CollectSink::new();
        assert!(matches!(
            refused.step_controlled(input(0), &mut empty, None),
            Err(StepError::Codec(_))
        ));
        assert_eq!(empty.width(), 0);
        assert!(matches!(
            refused.step_controlled(input(0), &mut empty, None),
            Err(StepError::Finished)
        ));
        drop(refused);
        assert_eq!(zero.reserved_bytes(), 0);
    }
}

#[test]
#[allow(deprecated)] // Verify legacy setters cannot erase checked obligations.
fn checked_metadata_limits_and_spatial_planning() {
    use zencodec::encode::{
        EncodeDeclaration, EncodeOrientation, InputRequirement, OrientationPlan,
    };
    use zencodec::{CodecErrorExt, Metadata, MetadataPolicy, UnsupportedOperation};
    let mut job = encoder().shared_job();
    job.try_set_metadata_policy(Metadata::none(), MetadataPolicy::PreserveExact)
        .unwrap();
    let refused = job
        .try_set_metadata_policy(
            Metadata::none().with_xmp([1, 2, 3]),
            MetadataPolicy::PreserveExact,
        )
        .unwrap_err();
    assert_eq!(
        refused.unsupported_operation(),
        Some(&UnsupportedOperation::MetadataRetention)
    );
    let plan = job
        .plan_encode(&EncodeDeclaration::new(
            64,
            32,
            zencodec::helpers::codec_spec(zenpixels::SampleLayout::RGB8),
        ))
        .unwrap();
    assert_eq!(plan.input, InputRequirement::WholeRaster);
    assert_eq!(
        plan.carriers,
        Some(zencodec::encode::ColorCarriers::default())
    );
    assert_eq!(
        plan.orientation,
        Some(OrientationPlan::baked(zencodec::Orientation::Identity))
    );
    let error = job
        .with_unfiltered_metadata(Metadata::none().with_xmp([4]))
        .encoder()
        .err()
        .unwrap();
    assert_eq!(
        error.unsupported_operation(),
        Some(&UnsupportedOperation::MetadataRetention)
    );
    let mut job = encoder().shared_job();
    job.try_set_orientation_mode(EncodeOrientation::PreserveStored)
        .unwrap();
    let error = job
        .with_unfiltered_metadata(
            Metadata::none().with_orientation(zencodec::Orientation::Rotate90),
        )
        .encoder()
        .err()
        .unwrap();
    assert_eq!(
        error.unsupported_operation(),
        Some(&UnsupportedOperation::EncodeOrientation)
    );
    let img = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let error = encoder()
        .shared_job()
        .with_limits(zencodec::ResourceLimits::none().with_max_width(63))
        .encode(img.as_slice())
        .unwrap_err();
    assert_eq!(
        error.limit_exceeded().unwrap().kind(),
        zencodec::errors::LimitKind::Width
    );
    let bytes = encoder().shared_job().encode(img.as_slice()).unwrap();
    use zencodec::decode::DecodeJob;
    let error = decoder()
        .job()
        .with_limits(zencodec::ResourceLimits::none().with_max_input_bytes(bytes.len() as u64 - 1))
        .decoder(std::borrow::Cow::Borrowed(bytes.data()), &[])
        .err()
        .unwrap();
    assert_eq!(
        error.limit_exceeded().unwrap().kind(),
        zencodec::errors::LimitKind::InputSize
    );
}

#[test]
fn strided_packed_pixels_match_independent_decoder() {
    use zencodec::encode::Encoder;
    let (w, h) = (256usize, 128usize);
    for alpha in [false, true] {
        for lossless in [false, true] {
            let channels = if alpha { 4 } else { 3 };
            let stride = (w + 17) * channels;
            let bytes: Vec<u8> = (0..stride * h)
                .map(|i| ((i * 13 + (i / stride) * 17) ^ 0xa5) as u8)
                .collect();
            let format = if alpha {
                zencodec::helpers::codec_spec(zenpixels::SampleLayout::RGBA8)
            } else {
                zencodec::helpers::codec_spec(zenpixels::SampleLayout::RGB8)
            };
            let pixels =
                zenpixels::PixelView::new(&bytes, w as u32, h as u32, stride, &format).unwrap();
            let output = encoder()
                .with_lossless(lossless)
                .shared_job()
                .encoder()
                .unwrap()
                .encode(pixels)
                .unwrap();
            let c = zenjpegxs_cref::decode(output.data(), 1, false, 0, false, 0).unwrap();
            assert_eq!(c.count, channels);
            let decoded = codec::DecoderConfig::default()
                .with_rgb_components()
                .decode(output.data())
                .unwrap();
            for y in 0..h {
                for x in 0..w {
                    for (ch, plane) in c.planes.iter().enumerate().take(channels) {
                        let actual = plane[y * w + x];
                        assert_eq!(actual, decoded.pixels().row(y as u32)[x * channels + ch]);
                        if lossless {
                            assert_eq!(actual, bytes[y * stride + x * channels + ch]);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn external_narrow_rgb_range_is_preserved() {
    let image = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let bytes = encoder().shared_job().encode(image.as_slice()).unwrap();
    let source = zencodec::decode::SourceColor::default().with_cicp(Cicp::new(1, 13, 0, false));
    let output = codec::DecoderConfig::default()
        .with_rgb_components()
        .with_source_color(source)
        .decode(bytes.data())
        .unwrap();
    assert_eq!(
        output.pixel_format().range(),
        Some(zenpixels::SignalRange::Narrow)
    );
    for y in 0..32 {
        assert_eq!(output.pixels().row(y), image.as_slice().row(y));
    }
}
#[test]
fn external_gray_icc_is_refused_for_rgb_pixels() {
    use zencodec::CodecErrorExt;
    let image = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let bytes = encoder().shared_job().encode(image.as_slice()).unwrap();
    let source = zencodec::decode::SourceColor::default().with_icc_profile({
        let mut icc = vec![0u8; 132];
        icc[..4].copy_from_slice(&132u32.to_be_bytes());
        icc[16..20].copy_from_slice(b"GRAY");
        icc[36..40].copy_from_slice(b"acsp");
        icc
    });
    let error = codec::DecoderConfig::default()
        .with_rgb_components()
        .with_source_color(source)
        .decode(bytes.data())
        .unwrap_err();
    assert_eq!(
        error.error_category(),
        Some(zencodec::ErrorCategory::Request(
            zencodec::errors::RequestError::CmsRequired
        ))
    );
}

#[test]
fn checked_orientation_bake_reports_effective_geometry() {
    use zencodec::encode::{EncodeDeclaration, EncodeOrientation, OrientationPlan};
    use zencodec::{Metadata, MetadataPolicy, Orientation};
    let meta = Metadata::none().with_orientation(Orientation::Rotate90);
    assert!(
        encoder()
            .shared_job()
            .try_with_metadata_policy(meta.clone(), MetadataPolicy::PreserveExact)
            .is_err()
    );
    let job = encoder()
        .shared_job()
        .try_with_orientation_mode(EncodeOrientation::Bake)
        .unwrap()
        .try_with_metadata_policy(meta, MetadataPolicy::PreserveExact)
        .unwrap();
    let plan = job
        .plan_encode(&EncodeDeclaration::new(
            64,
            32,
            zenpixels::PixelFormat::RGB8_SRGB,
        ))
        .unwrap();
    assert_eq!(
        plan.orientation,
        Some(OrientationPlan::baked(Orientation::Rotate90))
    );
    assert!(
        job.plan_encode(&EncodeDeclaration::new(
            64,
            1,
            zenpixels::PixelFormat::RGB8_SRGB
        ))
        .is_err()
    );
    let image = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let bytes = job.encode(image.as_slice()).unwrap();
    let output = decoder().decode(bytes.data()).unwrap();
    assert_eq!((output.width(), output.height()), (32, 64));
    for y in 0..32 {
        for x in 0..64 {
            let (dx, dy) = Orientation::Rotate90.map_pixel_coordinates((x, y), (64, 32));
            assert_eq!(
                &output.pixels().row(dy)[dx as usize * 3..dx as usize * 3 + 3],
                &image.as_slice().row(y)[x as usize * 3..x as usize * 3 + 3]
            );
        }
    }
}

#[test]
fn format_registration_describes_raw_codestreams() {
    // IANA image/jxsc describes SOC-based codestreams; image/jxs is boxed.
    assert_eq!(codec::FORMAT.preferred_mime_type, "image/jxsc");
    assert_eq!(codec::FORMAT.preferred_extension, "jxsc");
    assert!((codec::FORMAT.detect)(&[0xff, 0x10, 0xff, 0x50]));
    assert!(!(codec::FORMAT.detect)(&[
        0, 0, 0, 12, b'J', b'X', b'S', b' ', 13, 10, 135, 10
    ]));
}

#[test]
fn shared_probe_and_output_info_report_wide_packing_from_header() {
    use zencodec::decode::DecodeJob as _;
    use zenpixels::{AlphaMode, BitPacking, ColorSpace, PixelBuf, PixelFormat, SampleLayout};

    let format = PixelFormat::new(
        SampleLayout::RGBA16
            .try_with_packing(BitPacking::U10_LSB)
            .unwrap(),
        ColorSpace::untagged(4, AlphaMode::Straight),
    )
    .unwrap();
    let mut pixels = PixelBuf::new_raw_zeroed(64, 32, &format).unwrap();
    for y in 0..32 {
        let row = pixels.row_mut(y);
        for (i, chunk) in row.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let v = ((i as u16).wrapping_mul(17) ^ (y as u16)) & 0x3ff;
            *chunk = v.to_ne_bytes();
        }
    }
    let encoded = encoder()
        .with_lossless(false)
        .with_color_transform(false)
        .shared_job()
        .encode(pixels.as_view())
        .unwrap();

    // Probe and output_info should resolve MSB vs LSB packing directly from the header
    // without requiring a full frame or constructing a native Decoder.
    let msb_dec = codec::DecoderConfig::new(
        jpeg_xs::DecoderConfig::new()
            .with_threads(1)
            .with_msb_aligned(true),
    )
    .with_rgb_components();
    let out_info = msb_dec.clone().job().output_info(encoded.data()).unwrap();
    assert_eq!(out_info.native_format.layout().packing(), BitPacking::P010);
    let probed = msb_dec.clone().job().probe(encoded.data()).unwrap();
    assert_eq!((probed.width, probed.height), (64, 32));
    assert_eq!(probed.source_color.bit_depth, Some(10));

    let lsb_dec = codec::DecoderConfig::new(jpeg_xs::DecoderConfig::new().with_threads(1))
        .with_rgb_components();
    let lsb_info = lsb_dec.job().output_info(encoded.data()).unwrap();
    assert_eq!(
        lsb_info.native_format.layout().packing(),
        BitPacking::U10_LSB
    );

    // Also verify RCT (cpih=1) RGB16 resolves MSB packing directly from the header.
    let rgb_format = PixelFormat::new(
        SampleLayout::RGB16
            .try_with_packing(BitPacking::U10_LSB)
            .unwrap(),
        ColorSpace::untagged(3, AlphaMode::None),
    )
    .unwrap();
    let rgb_pixels = PixelBuf::new_raw_zeroed(64, 32, &rgb_format).unwrap();
    let rgb_encoded = encoder()
        .with_lossless(false)
        .with_color_transform(true)
        .shared_job()
        .encode(rgb_pixels.as_view())
        .unwrap();
    let rgb_msb_info = codec::DecoderConfig::new(
        jpeg_xs::DecoderConfig::new()
            .with_threads(1)
            .with_msb_aligned(true),
    )
    .job()
    .output_info(rgb_encoded.data())
    .unwrap();
    assert_eq!(
        rgb_msb_info.native_format.layout().packing(),
        BitPacking::P010
    );
}
