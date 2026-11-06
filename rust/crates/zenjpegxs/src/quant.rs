//! Quant.c, Dequant.c. Sign-magnitude coefficients, four coefficients per GCLI.
use crate::{
    error::{Error, Result},
    types::QuantType,
};

pub(crate) fn quantize(coeff: &mut [u16], gcli: &[u8], gtli: u8, kind: QuantType) -> Result<()> {
    if gtli > 15 || gcli.len() < coeff.len().div_ceil(4) {
        return Err(Error::BadParameter);
    }
    for (i, v) in coeff.iter_mut().enumerate() {
        let g = gcli[i / 4];
        if g > 15 {
            return Err(Error::BadParameter);
        }
        if g <= gtli {
            *v = 0;
            continue;
        }
        let sign = *v & 0x8000;
        let d = (*v & 0x7fff) as u32;
        let d = match kind {
            QuantType::Deadzone => (d >> gtli) << gtli,
            QuantType::Uniform => (((d << (g - gtli + 1)) - d + (1 << g)) >> (g + 1)) << gtli,
        };
        *v = d as u16;
        if *v != 0 {
            *v |= sign;
        }
    }
    Ok(())
}

pub(crate) fn dequantize(coeff: &mut [u16], gcli: &[u8], gtli: u8, uniform: bool) -> Result<()> {
    if gtli > 15 || gcli.len() < coeff.len().div_ceil(4) {
        return Err(Error::InvalidBitstream);
    }
    if gtli == 0 {
        return Ok(());
    }
    for (i, v) in coeff.iter_mut().enumerate() {
        let g = gcli[i / 4] as i8 as i32;
        if g > gtli as i32 && *v & 0x7fff != 0 {
            if uniform {
                let scale = g - gtli as i32 + 1;
                if !(1..32).contains(&scale) {
                    return Err(Error::InvalidBitstream);
                }
                let sign = *v & 0x8000;
                let mut val = *v & 0x7fff;
                *v = 0;
                while val > 0 {
                    *v = v.wrapping_add(val);
                    val = ((val as u32) >> scale) as u16;
                }
                *v |= sign;
            } else {
                *v |= 1 << (gtli - 1);
            }
        }
    }
    Ok(())
}
