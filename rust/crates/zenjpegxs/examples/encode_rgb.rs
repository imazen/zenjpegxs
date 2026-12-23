//! Geometry-free settings and output reuse with borrowed, padded RGB planes.
use jpeg_xs::zenpixels::{PlanarView, PlaneFormat, PlaneRole, PlaneView, SampleStride, SampleType};
use jpeg_xs::{Decoder, DecoderConfig, EncoderConfig, ImageRef};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = EncoderConfig::new()
        .with_target_bits_per_pixel(4.0)
        .with_color_transform(true)
        .with_threads(1);
    let stride = 72;
    let plane = vec![128u8; stride * 63 + 64];
    let borrow = |role| {
        PlaneView::from_samples_strided(
            &plane,
            64,
            64,
            SampleStride(stride),
            PlaneFormat::new(role, SampleType::U8),
        )
    };
    let pixels = PlanarView::new(
        64,
        64,
        &[
            borrow(PlaneRole::R)?,
            borrow(PlaneRole::G)?,
            borrow(PlaneRole::B)?,
        ],
    )?;
    let image = ImageRef::from_planar(&pixels)?;
    // A one-shot encode creates its own job and binds geometry at this call.
    let first = config.clone().encode(image)?;
    // A retained executor reuses native state for matching video frames.
    let mut encoder = config.job().encoder()?;
    let mut output = encoder.encode(image)?;
    assert_eq!(output.data, first.data);
    encoder.encode_into(image, &mut output)?;
    assert_eq!(output.data, first.data);
    let mut decoder = Decoder::new(&output.data, DecoderConfig::default())?;
    let (decoded, _) = decoder.decode_planar(&output.data)?;
    assert_eq!(decoded.size(), (64, 64));
    assert_eq!(decoded.planes()[0].format().role(), PlaneRole::R);
    Ok(())
}
