//! Quant.c, Dequant.c. Sign-magnitude coefficients, four coefficients per GCLI.
use crate::{
    error::{Error, Result},
    types::QuantType,
};
use archmage::prelude::*;

#[attune(_*_t, +v4(cfg(avx512)), +v4x(cfg(avx512)), define(u16x16))]
fn k_quant_deadzone(token: Token, coeff: &mut [u16], gcli: &[u8], gtli: u8) {
    let magnitude_mask = (u16::MAX << gtli) & 0x7fff;
    let zero = u16x16::splat_t(token, 0);
    let magnitude = u16x16::splat_t(token, magnitude_mask);
    let keep_bits = u16x16::splat_t(token, magnitude_mask | 0x8000);
    let threshold = u16x16::splat_t(token, gtli as u16);
    let n = coeff.len() / 16 * 16;
    let (head, tail) = coeff.as_chunks_mut::<16>();
    for (out, groups) in head.iter_mut().zip(gcli.as_chunks::<4>().0) {
        let g = u16x16::from_array_t(token, core::array::from_fn(|i| groups[i / 4] as u16));
        let data = u16x16::from_array_t(token, *out);
        let active = g.simd_gt(threshold) & (data & magnitude).simd_ne(zero);
        *out = (data & keep_bits & active).to_array();
    }
    for (group, data) in tail.chunks_mut(4).enumerate() {
        if gcli[n / 4 + group] <= gtli {
            data.fill(0);
        } else {
            for v in data {
                let d = *v & magnitude_mask;
                *v = if d == 0 { 0 } else { d | (*v & 0x8000) };
            }
        }
    }
}

#[attune(_*_t, +v4(cfg(avx512)), +v4x(cfg(avx512)), define(u16x16))]
fn k_dequant_deadzone(token: Token, coeff: &mut [u16], gcli: &[u8], gtli: u8) {
    let midpoint = 1u16 << (gtli - 1);
    let zero = u16x16::splat_t(token, 0);
    let magnitude = u16x16::splat_t(token, 0x7fff);
    let midpoint_v = u16x16::splat_t(token, midpoint);
    let threshold = u16x16::splat_t(token, gtli as u16);
    let signed_limit = u16x16::splat_t(token, 128);
    let n = coeff.len() / 16 * 16;
    let (head, tail) = coeff.as_chunks_mut::<16>();
    for (out, groups) in head.iter_mut().zip(gcli.as_chunks::<4>().0) {
        let g = u16x16::from_array_t(token, core::array::from_fn(|i| groups[i / 4] as u16));
        let data = u16x16::from_array_t(token, *out);
        // The C decoder interprets GCLI as signed, including corrupt values.
        let active =
            g.simd_gt(threshold) & g.simd_lt(signed_limit) & (data & magnitude).simd_ne(zero);
        out.copy_from_slice(&(data | (active & midpoint_v)).to_array());
    }
    for (group, data) in tail.chunks_mut(4).enumerate() {
        if (gcli[n / 4 + group] as i8) > gtli as i8 {
            for v in data {
                if *v & 0x7fff != 0 {
                    *v |= midpoint;
                }
            }
        }
    }
}

pub(crate) fn quantize(coeff: &mut [u16], gcli: &[u8], gtli: u8, kind: QuantType) -> Result<()> {
    if gtli > 15 || gcli.len() < coeff.len().div_ceil(4) {
        return Err(Error::BadParameter);
    }
    if kind == QuantType::Deadzone {
        if gcli[..coeff.len().div_ceil(4)].iter().any(|&g| g > 15) {
            return Err(Error::BadParameter);
        }
        attuned!(
            k_quant_deadzone(coeff, gcli, gtli),
            [
                _v4x(cfg(avx512)),
                _v4(cfg(avx512)),
                _v3,
                _neon,
                _wasm128,
                _scalar
            ]
        );
        return Ok(());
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
    if !uniform {
        attuned!(
            k_dequant_deadzone(coeff, gcli, gtli),
            [
                _v4x(cfg(avx512)),
                _v4(cfg(avx512)),
                _v3,
                _neon,
                _wasm128,
                _scalar
            ]
        );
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

#[cfg(test)]
mod parity {
    use super::*;
    use alloc::vec::Vec;
    #[test]
    fn deadzone_quantization_tiers_match_c_at_all_tails() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for gtli in 0..=15 {
                for n in 0..=257 {
                    let data: Vec<u16> = (0..n)
                        .map(|i| match i % 7 {
                            0 => 0,
                            1 => 0x8000,
                            2 => 0x7fff,
                            3 => 0xffff,
                            _ => (i * 7919 + n * 37 + gtli as usize) as u16,
                        })
                        .collect();
                    let gcli: Vec<u8> = (0..n.div_ceil(4))
                        .map(|i| ((i * 13 + n + gtli as usize) & 15) as u8)
                        .collect();
                    let mut expected = data.clone();
                    zenjpegxs_cref::kernels::quant(&mut expected, &gcli, gtli, false, false);
                    let mut actual = data;
                    quantize(&mut actual, &gcli, gtli, QuantType::Deadzone).unwrap();
                    assert_eq!(actual, expected, "gtli={gtli} n={n} {permutation}");
                }
            }
        });
        std::eprintln!("{report}");
    }
    #[test]
    fn deadzone_tiers_preserve_signed_gcli_and_tails_against_c() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for gtli in 0..=15 {
                for n in 0..=257 {
                    let data: Vec<u16> = (0..n)
                        .map(|i| match i % 7 {
                            0 => 0,
                            1 => 0x8000,
                            2 => 0x7fff,
                            3 => 0xffff,
                            _ => (i * 7919 + n * 37 + gtli as usize) as u16,
                        })
                        .collect();
                    let gcli: Vec<u8> = (0..n.div_ceil(4))
                        .map(|i| (i * 37 + n + gtli as usize) as u8)
                        .collect();
                    let mut expected = data.clone();
                    zenjpegxs_cref::kernels::dequant_deadzone(&mut expected, &gcli, gtli);
                    let mut actual = data;
                    dequantize(&mut actual, &gcli, gtli, false).unwrap();
                    assert_eq!(actual, expected, "gtli={gtli} n={n} {permutation}");
                }
            }
        });
        std::eprintln!("{report}");
    }
    #[test]
    fn all_truncation_positions_match_real_c() {
        for gtli in 0..=15 {
            for kind in [QuantType::Deadzone, QuantType::Uniform] {
                for n in 1usize..=131 {
                    let data: Vec<u16> = (0..n)
                        .map(|i| ((i * 7919 + gtli as usize * 37) & 0xffff) as u16)
                        .collect();
                    let gcli: Vec<u8> = data
                        .chunks(4)
                        .map(|v| {
                            let merge = v.iter().fold(0u16, |a, &b| a | b) << 1;
                            if merge == 0 {
                                0
                            } else {
                                (15 - merge.leading_zeros()) as u8
                            }
                        })
                        .collect();
                    let mut ours = data.clone();
                    let mut c = data.clone();
                    quantize(&mut ours, &gcli, gtli, kind).unwrap();
                    zenjpegxs_cref::kernels::quant(
                        &mut c,
                        &gcli,
                        gtli,
                        kind == QuantType::Uniform,
                        false,
                    );
                    assert_eq!(ours, c);
                    dequantize(&mut ours, &gcli, gtli, kind == QuantType::Uniform).unwrap();
                    zenjpegxs_cref::kernels::quant(
                        &mut c,
                        &gcli,
                        gtli,
                        kind == QuantType::Uniform,
                        true,
                    );
                    assert_eq!(ours, c);
                }
            }
        }
    }
}
