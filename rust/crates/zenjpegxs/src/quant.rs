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
        return crate::error::located(Error::BadParameter);
    }
    if kind == QuantType::Deadzone {
        if gcli[..coeff.len().div_ceil(4)].iter().any(|&g| g > 15) {
            return crate::error::located(Error::BadParameter);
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
    attuned!(uniform_quant(coeff, gcli, gtli), [_v3, _scalar])
}

#[attune(_scalar_t)]
fn uniform_quant(_token: Token, coeff: &mut [u16], gcli: &[u8], gtli: u8) -> Result<()> {
    for (i, v) in coeff.iter_mut().enumerate() {
        let g = gcli[i / 4];
        if g > 15 {
            return crate::error::located(Error::BadParameter);
        }
        if g <= gtli {
            *v = 0;
            continue;
        }
        let sign = *v & 0x8000;
        let d = (*v & 0x7fff) as u32;
        let d = (((d << (g - gtli + 1)) - d + (1 << g)) >> (g + 1)) << gtli;
        *v = d as u16;
        if *v != 0 {
            *v |= sign;
        }
    }
    Ok(())
}

#[attune(_*_t, +v4(cfg(avx512)), +v4x(cfg(avx512)), define(u16x16))]
fn k_dequant_inv_sign_deadzone(token: Token, coeff: &mut [u16], gcli: &[u8], gtli: u8) {
    let midpoint = if gtli == 0 { 0 } else { 1u16 << (gtli - 1) };
    let zero = u16x16::zero_t(token);
    let magnitude = u16x16::splat_t(token, 0x7fff);
    let sign_bit = u16x16::splat_t(token, 0x8000);
    let midpoint_v = u16x16::splat_t(token, midpoint);
    let threshold = u16x16::splat_t(token, gtli as u16);
    let signed_limit = u16x16::splat_t(token, 128);
    let n = coeff.len() / 16 * 16;
    let (head, tail) = coeff.as_chunks_mut::<16>();
    for (out, groups) in head.iter_mut().zip(gcli.as_chunks::<4>().0) {
        let g = u16x16::from_array_t(token, core::array::from_fn(|i| groups[i / 4] as u16));
        let data = u16x16::load_t(token, out);
        let mag = data & magnitude;
        // GCLI values 128..255 are inactive negative signed codes in the C contract.
        let active = g.simd_gt(threshold) & g.simd_lt(signed_limit) & mag.simd_ne(zero);
        let dequantized = data | (active & midpoint_v);
        let negative = (dequantized & sign_bit).simd_ne(zero);
        let negated = zero - (dequantized & magnitude);
        u16x16::blend(negative, negated, dequantized).store(out);
    }
    for (group, data) in tail.chunks_mut(4).enumerate() {
        let active = (gcli[n / 4 + group] as i8) > gtli as i8;
        for v in data {
            if active && gtli != 0 && *v & 0x7fff != 0 {
                *v |= midpoint;
            }
            *v = if *v & 0x8000 != 0 {
                (*v & 0x7fff).wrapping_neg()
            } else {
                *v
            };
        }
    }
}

/// Deadzone reconstruction and sign-magnitude inversion in one row-local pass.
/// This deliberately preserves the separate implementation's validation and
/// corrupt-GCLI rules while avoiding a second walk over the coefficient row.
pub(crate) fn dequantize_inv_sign_deadzone(coeff: &mut [u16], gcli: &[u8], gtli: u8) -> Result<()> {
    if gtli > 15 || gcli.len() < coeff.len().div_ceil(4) {
        return crate::error::located(Error::InvalidBitstream);
    }
    attuned!(
        k_dequant_inv_sign_deadzone(coeff, gcli, gtli),
        [
            _v4x(cfg(avx512)),
            _v4(cfg(avx512)),
            _v3,
            _neon,
            _wasm128,
            _scalar
        ]
    );
    Ok(())
}

pub(crate) fn dequantize(coeff: &mut [u16], gcli: &[u8], gtli: u8, uniform: bool) -> Result<()> {
    if gtli > 15 || gcli.len() < coeff.len().div_ceil(4) {
        return crate::error::located(Error::InvalidBitstream);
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
    attuned!(uniform_dequant(coeff, gcli, gtli), [_v3, _scalar])
}

#[attune(_scalar_t)]
fn uniform_dequant(_token: Token, coeff: &mut [u16], gcli: &[u8], gtli: u8) -> Result<()> {
    for (i, v) in coeff.iter_mut().enumerate() {
        let g = gcli[i / 4] as i8 as i32;
        if g > gtli as i32 && *v & 0x7fff != 0 {
            {
                let scale = g - gtli as i32 + 1;
                if !(1..32).contains(&scale) {
                    return crate::error::located(Error::InvalidBitstream);
                }
                let sign = *v & 0x8000;
                let mut val = *v & 0x7fff;
                *v = 0;
                while val > 0 {
                    *v = v.wrapping_add(val);
                    val = ((val as u32) >> scale) as u16;
                }
                *v |= sign;
            }
        }
    }
    Ok(())
}

// AVX2 has no per-lane u16 variable shift. Match SVT's high-multiply
// formulation rather than widening every coefficient. Translated from Intel's
// a809b6a0 / 2db52f07 kernels (BSD-2-Clause-Patent); see LICENSE-UPSTREAM-BSD-2-Clause-Patent.md.
#[attune(_v3_t)]
fn uniform_factors(_token: Token, groups: &[u8; 4], gtli: u8) -> (__m256i, __m256i) {
    let spread = _mm256_setr_epi8(
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3,
        3, 3,
    );
    let above = _mm256_shuffle_epi8(
        _mm256_subs_epu8(
            _mm256_set1_epi32(i32::from_le_bytes(*groups)),
            _mm256_set1_epi8(gtli as i8),
        ),
        spread,
    );
    let lo = _mm256_setr_epi8(
        0, 0, 0, 0, 0, 0, 0, 0, -128, 64, 32, 16, 8, 4, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, -128, 64, 32,
        16, 8, 4, 2, 0,
    );
    let hi = _mm256_setr_epi8(
        0, 64, 32, 16, 8, 4, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 32, 16, 8, 4, 2, 1, 0, 0, 0, 0,
        0, 0, 0, 0,
    );
    let mult = _mm256_or_si256(
        _mm256_and_si256(_mm256_shuffle_epi8(lo, above), _mm256_set1_epi16(255)),
        _mm256_slli_epi16::<8>(_mm256_shuffle_epi8(hi, above)),
    );
    (above, mult)
}

#[attune(_v3_t)]
fn uniform_quant(token: Token, coeff: &mut [u16], gcli: &[u8], gtli: u8) -> Result<()> {
    if gtli == 0 || gcli[..coeff.len().div_ceil(4)].iter().any(|&g| g > 15) {
        return uniform_quant_scalar_t(ScalarToken::summon().unwrap(), coeff, gcli, gtli);
    }
    let zero = _mm256_setzero_si256();
    let sign_mask = _mm256_set1_epi16(i16::MIN);
    let rounding = _mm256_set1_epi16(((1u16 << (gtli - 1)) - 1) as i16);
    let clear = _mm256_set1_epi16((u16::MAX << gtli) as i16);
    let n = coeff.len() / 16 * 16;
    for (data, groups) in coeff[..n]
        .as_chunks_mut::<16>()
        .0
        .iter_mut()
        .zip(gcli.as_chunks::<4>().0)
    {
        let (above, mult) = uniform_factors_v3_t(token, groups, gtli);
        let input = _mm256_loadu_si256(data);
        let d = _mm256_andnot_si256(sign_mask, input);
        let u = _mm256_mulhi_epu16(d, mult);
        let r_zero = _mm256_cmpeq_epi16(_mm256_mullo_epi16(d, mult), zero);
        let q = _mm256_sub_epi16(_mm256_add_epi16(_mm256_sub_epi16(d, u), rounding), r_zero);
        let q = _mm256_andnot_si256(_mm256_cmpeq_epi16(above, zero), _mm256_and_si256(q, clear));
        let sign = _mm256_and_si256(
            _mm256_and_si256(input, sign_mask),
            _mm256_cmpgt_epi16(q, zero),
        );
        _mm256_storeu_si256(data, _mm256_or_si256(q, sign));
    }
    uniform_quant_scalar_t(
        ScalarToken::summon().unwrap(),
        &mut coeff[n..],
        &gcli[n / 4..],
        gtli,
    )
}

#[attune(_v3_t)]
fn uniform_dequant(token: Token, coeff: &mut [u16], gcli: &[u8], gtli: u8) -> Result<()> {
    // Retain scalar-C signed-GCLI semantics, wrapping and partial writes on
    // malformed input. Valid groups need no per-coefficient validation.
    if gcli[..coeff.len().div_ceil(4)].iter().any(|&g| g > 15) {
        return uniform_dequant_scalar_t(ScalarToken::summon().unwrap(), coeff, gcli, gtli);
    }
    let sign_mask = _mm256_set1_epi16(i16::MIN);
    for (chunk, groups) in coeff.chunks_mut(32).zip(gcli.chunks(8)) {
        let mut padded = [0u16; 32];
        let mut gs = [0u8; 8];
        padded[..chunk.len()].copy_from_slice(chunk);
        gs[..groups.len()].copy_from_slice(groups);
        let (_, m0) = uniform_factors_v3_t(token, gs[..4].try_into().unwrap(), gtli);
        let (_, m1) = uniform_factors_v3_t(token, gs[4..].try_into().unwrap(), gtli);
        let m02 = _mm256_mulhi_epu16(m0, m0);
        let m12 = _mm256_mulhi_epu16(m1, m1);
        let input0 = _mm256_loadu_si256(padded.first_chunk::<16>().unwrap());
        let input1 = _mm256_loadu_si256(padded.last_chunk::<16>().unwrap());
        let mut rest0 = _mm256_andnot_si256(sign_mask, input0);
        let mut rest1 = _mm256_andnot_si256(sign_mask, input1);
        let mut rho0 = rest0;
        let mut rho1 = rest1;
        loop {
            rho0 = _mm256_add_epi16(rho0, _mm256_mulhi_epu16(rest0, m0));
            rho1 = _mm256_add_epi16(rho1, _mm256_mulhi_epu16(rest1, m1));
            rest0 = _mm256_mulhi_epu16(rest0, m02);
            rest1 = _mm256_mulhi_epu16(rest1, m12);
            rho0 = _mm256_add_epi16(rho0, rest0);
            rho1 = _mm256_add_epi16(rho1, rest1);
            let more = _mm256_or_si256(rest0, rest1);
            if _mm256_testz_si256(more, more) != 0 {
                break;
            }
        }
        _mm256_storeu_si256(
            padded.first_chunk_mut::<16>().unwrap(),
            _mm256_or_si256(rho0, _mm256_and_si256(input0, sign_mask)),
        );
        _mm256_storeu_si256(
            padded.last_chunk_mut::<16>().unwrap(),
            _mm256_or_si256(rho1, _mm256_and_si256(input1, sign_mask)),
        );
        chunk.copy_from_slice(&padded[..chunk.len()]);
    }
    Ok(())
}

#[cfg(test)]
mod parity {
    use super::*;
    use alloc::vec::Vec;
    #[test]
    fn uniform_tiers_match_scalar_c_all_magnitudes_and_tails() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for gtli in 0..=15 {
                for g in 0..=15 {
                    for inverse in [false, true] {
                        let input: Vec<u16> = (0..=u16::MAX).collect();
                        let groups = alloc::vec![g; input.len()/4];
                        let mut expected = input.clone();
                        zenjpegxs_cref::kernels::quant(&mut expected, &groups, gtli, true, inverse);
                        let mut actual = input;
                        if inverse {
                            dequantize(&mut actual, &groups, gtli, true).unwrap();
                        } else {
                            quantize(&mut actual, &groups, gtli, QuantType::Uniform).unwrap();
                        }
                        assert_eq!(
                            actual, expected,
                            "g={g} gtli={gtli} inverse={inverse} {permutation}"
                        );
                    }
                }
                for n in 0usize..=97 {
                    let data: Vec<u16> = (0..n).map(|i| (i * 7919 + n * 37) as u16).collect();
                    let groups: Vec<u8> = (0..n.div_ceil(4))
                        .map(|i| ((i * 7 + n) & 15) as u8)
                        .collect();
                    for inverse in [false, true] {
                        let mut expected = data.clone();
                        zenjpegxs_cref::kernels::quant(&mut expected, &groups, gtli, true, inverse);
                        let mut actual = data.clone();
                        if inverse {
                            dequantize(&mut actual, &groups, gtli, true).unwrap();
                        } else {
                            quantize(&mut actual, &groups, gtli, QuantType::Uniform).unwrap();
                        }
                        assert_eq!(
                            actual, expected,
                            "tail n={n} gtli={gtli} inverse={inverse} {permutation}"
                        );
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }

    #[test]
    fn uniform_malformed_tiers_preserve_scalar_error_and_partial_writes() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for gtli in 1..=15 {
                for g in 16..=255 {
                    let groups = [15, 14, 13, 12, g, 15, 14, 13, 12];
                    let input: Vec<u16> = (0..35).map(|i| (i * 7919 + 32767) as u16).collect();
                    let mut expected = input.clone();
                    let e = attuned!(uniform_dequant(&mut expected, &groups, gtli), [_scalar]);
                    let mut actual = input.clone();
                    assert_eq!(
                        dequantize(&mut actual, &groups, gtli, true),
                        e,
                        "g={g} {permutation}"
                    );
                    assert_eq!(actual, expected, "g={g} {permutation}");
                    let mut expected = input.clone();
                    let e = attuned!(uniform_quant(&mut expected, &groups, gtli), [_scalar]);
                    let mut actual = input;
                    assert_eq!(quantize(&mut actual, &groups, gtli, QuantType::Uniform), e);
                    assert_eq!(actual, expected);
                }
            }
        });
        std::eprintln!("{report}");
    }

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
    fn fused_deadzone_inv_sign_matches_separate_passes_exactly() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for gtli in 0..=15 {
                for n in 0usize..=257 {
                    let data: Vec<u16> = (0..n)
                        .map(|i| match i % 9 {
                            0 => 0,
                            1 => 0x8000,
                            2 => 0x7fff,
                            3 => 0xffff,
                            4 => 1,
                            _ => (i * 7919 + n * 37 + gtli as usize) as u16,
                        })
                        .collect();
                    let gcli: Vec<u8> = (0..n.div_ceil(4))
                        .map(|i| match (i + n + gtli as usize) % 11 {
                            0 => 0,
                            1 => 15,
                            2 => 127,
                            3 => 128,
                            4 => 255,
                            x => (x * 3 + gtli as usize) as u8,
                        })
                        .collect();
                    let mut expected = data.clone();
                    dequantize(&mut expected, &gcli, gtli, false).unwrap();
                    crate::kernels::inv_sign(&mut expected);
                    let mut actual = data;
                    dequantize_inv_sign_deadzone(&mut actual, &gcli, gtli).unwrap();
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
