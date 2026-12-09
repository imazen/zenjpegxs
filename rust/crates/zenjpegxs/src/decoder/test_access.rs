//! Safe, private access to reconstruction for the unpublished upstream adapter.
//! Compiled only by that adapter's custom cfg; not a shipped feature or API.
use super::*;

pub(crate) fn scale_lines(
    h: HeaderConst,
    d: HeaderDynamic,
    input: &[i32],
    stride: usize,
    output: PlanesMut<'_>,
    msb_aligned: bool,
) -> Result<()> {
    let decoder = Decoder::from_header(
        h,
        DecoderConfig {
            threads: 1,
            msb_aligned,
            ..Default::default()
        },
    )?;
    let mut output = Output::new(output);
    let w = decoder.pi.components[0].width as usize;
    for y in 0..decoder.pi.components[0].height as usize {
        decoder.write_line(
            0,
            y,
            input
                .get(y * stride..y * stride + w)
                .ok_or_else(|| whereat::at!(Error::BadParameter))?,
            &d,
            &mut output,
        )?;
    }
    Ok(())
}

pub(crate) fn validate(h: HeaderConst) -> Result<()> {
    Decoder::from_header(
        h,
        DecoderConfig {
            threads: 1,
            ..Default::default()
        },
    )
    .map(|_| ())
}

pub(crate) fn reconstruct(
    h: HeaderConst,
    d: HeaderDynamic,
    bands: [&[u16]; 4],
    offsets: [[u32; 10]; 4],
    output: PlanesMut<'_>,
) -> Result<()> {
    let decoder = Decoder::from_header(
        h,
        DecoderConfig {
            threads: 1,
            ..Default::default()
        },
    )?;
    let pi = &decoder.pi;
    let mut coeff = Coefficients::new(pi)?;
    // Only layout adaptation: original fixtures store complete bands; the real
    // decoder stores precinct-major rows. No transform or rounding is copied.
    for c in 0..pi.comps_num as usize {
        for b in 0..pi.components[c].bands_num as usize {
            let band = pi.components[c].bands[b];
            let w = band.width as usize;
            let rows = band.height_lines_num as usize;
            for y in 0..band.height as usize {
                let src = offsets[c][b] as usize + y * w;
                let dst = y / rows * coeff.stride + coeff.offsets[c][b] + y % rows * w;
                coeff.data[dst..dst + w].copy_from_slice(
                    bands[c]
                        .get(src..src + w)
                        .ok_or_else(|| whereat::at!(Error::BadParameter))?,
                );
            }
        }
    }
    let mut output = Output::new(output);
    if decoder.header.cpih != 0 && !decoder.rct_precinct {
        let mut buffers = TransformBuffers::new(pi, true, false, false)?;
        let mut planes = Default::default();
        decoder.whole_frame(&coeff, &d, &mut output, &mut buffers, &mut planes)
    } else {
        let mut state = Reconstruction::new(pi, decoder.rct_precinct, decoder.output_v210())?;
        decoder.slices_range(
            &coeff,
            &d,
            0,
            pi.slice_num as usize,
            &mut output,
            &mut state,
        )
    }
}
