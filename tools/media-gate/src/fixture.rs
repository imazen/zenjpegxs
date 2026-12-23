//! Deterministic changing-frame inputs and native decoded controls for frameworks.
use crate::Result;
use jpeg_xs::{ColourFormat, Decoder, DecoderConfig, EncodedFrame};
use jpeg_xs::raw::{EncoderSession, EncoderSessionConfig, PlanesMut, PlanesRef};
use std::io::Write;

pub fn generate(args: &[String]) -> Result<()> {
    if args.len() != 9 {
        return Err(
            "fixture prefix rgb|420|422|444|444a|422a depth width height frames bpp".into(),
        );
    }
    let format = match args[3].as_str() {
        "rgb" => ColourFormat::Rgb,
        "420" => ColourFormat::Yuv420,
        "422" => ColourFormat::Yuv422,
        "444" => ColourFormat::Yuv444,
        "444a" => ColourFormat::FourComponents,
        "422a" => ColourFormat::Yuv422Alpha,
        _ => return Err("unknown fixture format".into()),
    };
    let bit_depth: u8 = args[4].parse()?;
    let width: u32 = args[5].parse()?;
    let height: u32 = args[6].parse()?;
    let frames: usize = args[7].parse()?;
    let bpp_numerator: u32 = args[8].parse()?;
    if frames == 0 || u64::from(width) * u64::from(height) * 8 > super::FRAME_LIMIT as u64 {
        return Err("fixture needs nonzero frames and at most 256 MiB of plane storage".into());
    }
    let mut encoder = EncoderSession::new(EncoderSessionConfig {
        width,
        height,
        format,
        bit_depth,
        bpp_numerator,
        threads: 1,
        color_transform: format == ColourFormat::Rgb,
        ..Default::default()
    })?;
    let layout = encoder.layout();
    let strides = layout.planes.map(|p| p.width as usize + 7);
    let mut words: [Vec<u16>; 4] =
        core::array::from_fn(|c| vec![0xa55a; strides[c] * layout.planes[c].height as usize]);
    let mut bytes: [Vec<u8>; 4] = core::array::from_fn(|c| vec![0xa5; words[c].len()]);
    let mut decoded_words = words.clone();
    let mut decoded_bytes = bytes.clone();
    let mut encoded = EncodedFrame {
        data: Vec::new(),
        packets: Vec::new(),
    };
    let mut decoder = None;
    let mut input = create(&format!("{}.input.raw", args[2]))?;
    let mut output = create(&format!("{}.jxs", args[2]))?;
    let mut reference = create(&format!("{}.decoded.raw", args[2]))?;
    let order = if format == ColourFormat::Rgb {
        [1, 2, 0, 3]
    } else {
        [0, 1, 2, 3]
    };
    for i in 0..frames {
        let seed = [1usize, 7, 19, 1][i % 4];
        for c in 0..layout.plane_count as usize {
            for y in 0..layout.planes[c].height as usize {
                for x in 0..layout.planes[c].width as usize {
                    let value = ((x * 13 + y * seed + c * 37 + seed * 3) * 17 + (x ^ y) * seed)
                        & ((1usize << bit_depth) - 1);
                    words[c][y * strides[c] + x] = value as u16;
                    bytes[c][y * strides[c] + x] = value as u8;
                }
            }
        }
        write_planes(&mut input, &order, layout, &strides, &bytes, &words)?;
        if bit_depth <= 8 {
            encoder.encode_into(
                PlanesRef::U8(core::array::from_fn(|c| (bytes[c].as_slice(), strides[c]))),
                &mut encoded,
            )?;
        } else {
            encoder.encode_into(
                PlanesRef::U16(core::array::from_fn(|c| (words[c].as_slice(), strides[c]))),
                &mut encoded,
            )?;
        }
        output.write_all(&encoded.data)?;
        if decoder.is_none() {
            decoder = Some(Decoder::new(&encoded.data, DecoderConfig::default())?);
        }
        let decoder = decoder.as_mut().unwrap();
        if bit_depth <= 8 {
            let mut c = 0;
            decoder.decode_raw(
                &encoded.data,
                PlanesMut::U8(decoded_bytes.each_mut().map(|p| {
                    let view = (p.as_mut_slice(), strides[c]);
                    c += 1;
                    view
                })),
            )?;
        } else {
            let mut c = 0;
            decoder.decode_raw(
                &encoded.data,
                PlanesMut::U16(decoded_words.each_mut().map(|p| {
                    let view = (p.as_mut_slice(), strides[c]);
                    c += 1;
                    view
                })),
            )?;
        }
        write_planes(
            &mut reference,
            &order,
            layout,
            &strides,
            &decoded_bytes,
            &decoded_words,
        )?;
    }
    let suffix = if bit_depth == 8 {
        String::new()
    } else {
        format!("{bit_depth}le")
    };
    let pixel_format = match format {
        ColourFormat::Rgb => format!("gbrp{suffix}"),
        ColourFormat::Yuv420 => format!("yuv420p{suffix}"),
        ColourFormat::Yuv422 => format!("yuv422p{suffix}"),
        ColourFormat::Yuv444 => format!("yuv444p{suffix}"),
        ColourFormat::FourComponents => format!("yuva444p{suffix}"),
        ColourFormat::Yuv422Alpha => format!("yuva422p{suffix}"),
        _ => unreachable!(),
    };
    let mut meta = create(&format!("{}.json", args[2]))?;
    writeln!(
        meta,
        "{{\"width\":{width},\"height\":{height},\"bit_depth\":{bit_depth},\"frames\":{frames},\"bpp\":{bpp_numerator},\"pixel_format\":\"{pixel_format}\",\"color_transform\":{}}}",
        format == ColourFormat::Rgb
    )?;
    Ok(())
}
fn create(path: &str) -> Result<std::fs::File> {
    Ok(std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?)
}
fn write_planes(
    output: &mut impl Write,
    order: &[usize; 4],
    layout: jpeg_xs::ImageLayout,
    strides: &[usize; 4],
    bytes: &[Vec<u8>; 4],
    words: &[Vec<u16>; 4],
) -> Result<()> {
    for &c in order.iter().take(layout.plane_count as usize) {
        for y in 0..layout.planes[c].height as usize {
            let at = y * strides[c];
            let end = at + layout.planes[c].width as usize;
            if layout.bit_depth <= 8 {
                output.write_all(&bytes[c][at..end])?;
            } else {
                for value in &words[c][at..end] {
                    output.write_all(&value.to_le_bytes())?;
                }
            }
        }
    }
    Ok(())
}
