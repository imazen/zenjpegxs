//! WeightTable.c: sample tables and structural reduction for other decompositions.
use crate::{
    error::{Error, Result},
    pi::Pi,
    types::ColourFormat,
};
use alloc::vec::Vec;
include!("weight_tables.rs");

fn table(source: &[u8]) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    data.try_reserve_exact(source.len())
        .map_err(|_| whereat::at!(Error::OutOfMemory))?;
    data.extend_from_slice(source);
    Ok(data)
}

pub(crate) fn calculate(pi: &mut Pi, format: ColourFormat) -> Result<()> {
    let shape = match format {
        ColourFormat::Yuv420 => 420,
        ColourFormat::Yuv422 | ColourFormat::Yuv422Alpha | ColourFormat::PackedV210 => 422,
        ColourFormat::Gray => return crate::error::located(Error::BadParameter),
        _ => 444,
    };
    let (mut gain, mut priority): (Vec<u8>, Vec<u8>) =
        if let Some((g, p)) = sample(shape, pi.decom_v, pi.decom_h) {
            (table(g)?, table(p)?)
        } else {
            if shape == 420 {
                return crate::error::located(Error::BadParameter);
            }
            let (g, p) = sample(shape, 2, 5).ok_or_else(|| whereat::at!(Error::BadParameter))?;
            let (mut g, mut p) = (table(g)?, table(p)?);
            for _ in (pi.decom_v..2).rev() {
                // C's h remains five while reducing V.
                g.drain(12..15);
                p.drain(12..15);
                g.drain(..3);
                p.drain(..3);
            }
            let mut h = 5;
            while h > pi.decom_h {
                h -= 1;
                if h != 1 {
                    g.drain(..3);
                    p.drain(..3);
                } else {
                    g.truncate(g.len() - 3);
                    p.truncate(p.len() - 3);
                }
            }
            // Preserve C's one-element-at-a-time priority hole closure.
            for i in 0..p.len() as u8 {
                while !p.contains(&i) {
                    let j = p
                        .iter()
                        .position(|&v| v > i)
                        .ok_or_else(|| whereat::at!(Error::BadParameter))?;
                    p[j] -= 1;
                }
            }
            (g, p)
        };
    if pi.comps_num == 4 {
        let bpc = gain.len() / 3;
        let mut g = Vec::new();
        let mut p = Vec::new();
        g.try_reserve_exact(4 * bpc)
            .map_err(|_| whereat::at!(Error::OutOfMemory))?;
        p.try_reserve_exact(4 * bpc)
            .map_err(|_| whereat::at!(Error::OutOfMemory))?;
        for b in 0..bpc {
            g.extend_from_slice(&gain[3 * b..3 * b + 3]);
            p.extend_from_slice(&priority[3 * b..3 * b + 3]);
            g.push(gain[3 * b]);
            let rank = (0..bpc)
                .filter(|&j| priority[3 * j] < priority[3 * b])
                .count();
            p.push((3 * bpc + rank) as u8);
        }
        gain = g;
        priority = p;
    }
    for c in 0..pi.comps_num as usize {
        for b in 0..pi.components[c].bands_num as usize {
            let band = &mut pi.components[c].bands[b];
            let idx = band.band_id as usize;
            band.gain = *gain
                .get(idx)
                .ok_or_else(|| whereat::at!(Error::BadParameter))?;
            band.priority = priority[idx];
        }
    }
    Ok(())
}
