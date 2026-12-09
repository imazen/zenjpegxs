//! NltDec.c: inverse linear, quadratic and extended scaling.
use crate::{
    error::{Error, Result},
    header::HeaderDynamic,
};
pub(crate) fn sample(value: i32, depth: u8, d: &HeaderDynamic) -> Result<u16> {
    let bw = d.bw as u32;
    if bw >= 31 || depth == 0 || depth > 16 || bw < depth as u32 {
        return crate::error::located(Error::InvalidBitstream);
    }
    let max = (1i64 << depth) - 1;
    let value = if d.tnlt == 0 {
        let dzeta = bw - depth as u32;
        let v = value.wrapping_add((1i32 << bw) >> 1) as i64;
        (v + ((1i64 << dzeta) >> 1)) >> dzeta
    } else {
        let dzeta = 2 * bw - depth as u32;
        let clamp = (1i64 << bw) - 1;
        let mut v = value as i64 + ((1i64 << bw) >> 1);
        if d.tnlt == 1 {
            v = v.clamp(0, clamp);
            v = (v * v + ((1i64 << dzeta) >> 1)) >> dzeta;
            v + d.tnlt_alpha as i64 - (d.tnlt_sigma as i64 * (1 << 15))
        } else if d.tnlt == 2 {
            if bw <= d.tnlt_e as u32 {
                return crate::error::located(Error::InvalidBitstream);
            }
            let eps = bw - d.tnlt_e as u32;
            let t1 = d.tnlt_t1 as i64;
            let t2 = d.tnlt_t2 as i64;
            let b1 = t1 + (1 << (eps - 1));
            let b2 = t1 * t1;
            let b3 = t2 - (1 << (eps - 1));
            let a1 = b2 + (t1 << eps) + (1 << (2 * eps - 2));
            let a3 = b2 + (t2 << eps) - (1 << (2 * eps - 2));
            v = if v < t1 {
                let x = (b1 - v).clamp(0, clamp);
                a1 - x * x
            } else if v < t2 {
                (v << eps) + b2
            } else {
                let x = (v - b3).clamp(0, clamp);
                a3 + x * x
            };
            (v + ((1i64 << dzeta) >> 1)) >> dzeta
        } else {
            return crate::error::located(Error::InvalidBitstream);
        }
    };
    Ok(value.clamp(0, max) as u16)
}
