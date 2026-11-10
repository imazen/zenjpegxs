#![cfg(feature = "zencodec")]
use jpegxs::{EncoderConfig, codec};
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
fn shared_image_testkit() {
    // The codec has a fixed 4 bpp lossy default. The testkit's 40x24 RGBA
    // fixture cannot meet that budget; use a raster that admits all fidelity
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
fn raw_color_is_unknown() {
    let image = zencodec_testkit::TestImage::rgb8_gradient(64, 32);
    let bytes = zencodec::encode::EncoderConfig::job(encoder())
        .encode(image.as_slice())
        .unwrap();
    let output = codec::DecoderConfig::default()
        .with_rgb_components()
        .decode(bytes.data())
        .unwrap();
    assert_eq!(output.descriptor(), zenpixels::PixelDescriptor::RGB8);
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
        zencodec::decode::DecodePolicy::strict(),
        false,
        &zencodec::Metadata::none().with_cicp(Cicp::SRGB),
    )
    .unwrap();
}

#[test]
fn incremental_testkit_fixed_rate_and_lossless() {
    let image = zencodec_testkit::TestImage::rgb8_gradient(128, 64);
    for lossless in [false, true] {
        let bytes = encoder()
            .with_slice_height(16)
            .with_lossless(lossless)
            .shared_job()
            .encode(image.as_slice())
            .unwrap();
        zencodec_testkit::check_incremental_capability_honesty(decoder(), bytes.data()).unwrap();
        zencodec_testkit::check_incremental_contract(decoder(), bytes.data()).unwrap();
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
        fn begin(
            &mut self,
            _w: u32,
            _h: u32,
            _d: zenpixels::PixelDescriptor,
        ) -> Result<(), SinkError> {
            self.flag.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn provide_next_buffer(
            &mut self,
            _y: u32,
            _h: u32,
            _w: u32,
            _d: zenpixels::PixelDescriptor,
        ) -> Result<zenpixels::PixelSliceMut<'_>, SinkError> {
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
