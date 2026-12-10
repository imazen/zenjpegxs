use crate::{
    dwt,
    encoder::EncoderSessionConfig,
    error::Result,
    pi::Pi,
    pi_enc::PiEnc,
    rc::Precinct,
    types::{ColourFormat, PlanesRef},
    weights,
};
use core::ffi::c_void;

fn parameters(width: u32, height: u32, horizontal: u32, vertical: u32) -> Result<(Pi, PiEnc)> {
    let mut pi = Pi::compute(
        false, 3, 4, 8, width, height, horizontal, vertical, 0, &[1; 4], &[1; 4], 0, 16,
    )?;
    weights::calculate(&mut pi, ColourFormat::PackedYuv444OrRgb)?;
    let pe = PiEnc::new(&pi);
    Ok((pi, pe))
}

#[unsafe(no_mangle)]
pub extern "C" fn xs_rust_dwt_validate(
    width: u32,
    height: u32,
    horizontal: u32,
    vertical: u32,
) -> i32 {
    crate::called();
    match parameters(width, height, horizontal, vertical) {
        Ok(_) => 0,
        Err(_) => 1,
    }
}

/// # Safety
/// src contains height strided rows of width u8/u16 samples according to depth.
/// dst is a disjoint, initialized writable coefficient buffer of capacity u16s.
/// Numerical arguments follow the original transform_component_test_V* contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_dwt_frame(
    src: *const c_void,
    width: u32,
    height: u32,
    stride: u32,
    depth: u8,
    horizontal: u32,
    vertical: u32,
    bw: u8,
    fq: u8,
    convert_per_slice: u8,
    independent_precincts: u8,
    dst: *mut u16,
    capacity: usize,
) -> i32 {
    crate::called();
    // SAFETY: buffers and their disjointness are the fixture's contract.
    let result = unsafe {
        (|| {
            let (pi, pe) = parameters(width, height, horizontal, vertical)?;
            let expected = pe.coeff_size[0] * pi.precincts_line_num as usize;
            if capacity < expected || stride < width || depth == 0 || depth > 16 || bw < depth {
                return crate::error::located(crate::Error::BadParameter);
            }
            let count = (height as usize - 1) * stride as usize + width as usize;
            let input = if depth <= 8 {
                let plane = crate::input(src.cast::<u8>(), count);
                PlanesRef::U8([(plane, stride as usize); 4])
            } else {
                let plane = crate::input(src.cast::<u16>(), count);
                PlanesRef::U16([(plane, stride as usize); 4])
            };
            let output = crate::output(dst, expected);
            let cfg = EncoderSessionConfig {
                width,
                height,
                bit_depth: depth,
                format: ColourFormat::Yuv444,
                ..Default::default()
            };
            if convert_per_slice == 0 {
                // Rust's component-major LowCpu scheduling is a distinct real
                // implementation path; its state is advanced in frame order.
                let mut context = dwt::LowCpuContext::new(&pi)?;
                for (idx, row) in output.chunks_exact_mut(pe.coeff_size[0]).enumerate() {
                    context.calculate(&pi, &pe, &cfg, &input, 0, idx, bw, fq, row)?;
                }
            } else {
                let mut context = dwt::DwtContext::new(&pi, false, false)?;
                let mut precinct = Precinct::new(&pi, &pe, 0, false)?;
                for (idx, row) in output.chunks_exact_mut(pe.coeff_size[0]).enumerate() {
                    precinct.reuse(&pi, idx);
                    context.calculate(
                        &pi,
                        &pe,
                        &cfg,
                        &input,
                        idx,
                        idx == 0 || independent_precincts != 0,
                        bw,
                        fq,
                        &mut precinct,
                    )?;
                    row.copy_from_slice(precinct.component_mut(0));
                }
            }
            Ok(())
        })()
    };
    match result {
        Ok(()) => 0,
        Err(_) => 1,
    }
}
