//! Reuse encoded output while reading three borrowed planes with padded rows.
use jpeg_xs::{ColourFormat, Encoder, EncoderConfig, Error, PlanesRef};

fn main() -> Result<(), Error> {
    let config = EncoderConfig {
        width: 64,
        height: 64,
        bit_depth: 8,
        format: ColourFormat::Rgb,
        bpp_numerator: 4,
        color_transform: true,
        threads: 1,
        ..Default::default()
    };
    let mut encoder = Encoder::new(config)?;
    let stride = 72;
    let plane = vec![128u8; stride * 64];
    let planes = PlanesRef::U8([
        (&plane, stride),
        (&plane, stride),
        (&plane, stride),
        (&[], 0),
    ]);
    let mut output = encoder.encode(planes)?;
    assert!(!output.data.is_empty());
    encoder.encode_into(planes, &mut output)?;
    Ok(())
}
