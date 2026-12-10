//! Geometry-free settings and output reuse with borrowed, padded RGB planes.
use jpeg_xs::{At, ColourFormat, EncoderConfig, Error, ImageRef};

fn main() -> Result<(), At<Error>> {
    let config = EncoderConfig::new()
        .with_target_bits_per_pixel(4.0)
        .with_color_transform(true)
        .with_threads(1);
    let stride = 72;
    let plane = vec![128u8; stride * 63 + 64];
    let image = ImageRef::from_u8(
        64,
        64,
        ColourFormat::Rgb,
        [
            (&plane, stride),
            (&plane, stride),
            (&plane, stride),
            (&[], 0),
        ],
    )?;
    // A one-shot encode creates its own job and binds geometry at this call.
    let first = config.clone().encode(image)?;
    // A retained executor reuses native state for matching video frames.
    let mut encoder = config.job().encoder()?;
    let mut output = encoder.encode(image)?;
    assert_eq!(output.data, first.data);
    encoder.encode_into(image, &mut output)?;
    assert_eq!(output.data, first.data);
    Ok(())
}
