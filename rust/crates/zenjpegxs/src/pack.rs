//! PackPrecinct.c and QuantStageProcess.c.
use crate::{
    error::{Error, Result},
    pi::*,
    rc::Precinct,
    types::*,
    writer::{BitWriter, RunWriter},
};
use archmage::prelude::*;

#[cfg(zenjpegxs_internal_tests)]
pub(crate) mod test_access {
    use super::*;

    pub(crate) fn data(
        w: &mut BitWriter<'_>,
        coeff: &[u16],
        gcli: &[u8],
        gtli: u8,
        signs: SignHandling,
    ) {
        let mut run = w.run_writer();
        super::pack_data(&mut run, coeff, gcli, gtli, signs);
        run.finish();
    }

    pub(crate) fn single_group(w: &mut BitWriter<'_>, coeff: &[u16], gcli: u8, gtli: u8) {
        // The C single-group primitive inserts data nibbles into its generic
        // writer without a line-level accumulator flush. Serialize through the
        // actual packer, then adapt that output through the actual generic
        // writer, retaining the primitive's untouched-byte/cursor contract.
        let mut bytes = [0; 8];
        data(
            &mut BitWriter::new(&mut bytes),
            coeff,
            &[gcli],
            gtli,
            SignHandling::Full,
        );
        let mut reader = crate::reader::BitReader::new(&bytes);
        for _ in gtli..gcli {
            w.bits4(reader.nibble());
        }
    }
}

/// Spread a coefficient's bits into the low bit of sixteen four-bit planes.
#[attune(_v3)]
#[inline]
fn spread(value: u16) -> u64 {
    _pdep_u64(value as u64, 0x1111_1111_1111_1111)
}

#[attune(_scalar)]
#[inline]
fn spread(value: u16) -> u64 {
    let mut value = value as u64;
    value = (value | (value << 24)) & 0x0000_00ff_0000_00ff;
    value = (value | (value << 12)) & 0x000f_000f_000f_000f;
    value = (value | (value << 6)) & 0x0303_0303_0303_0303;
    (value | (value << 3)) & 0x1111_1111_1111_1111
}

#[inline(always)]
fn deadzone_mask(gtli: u8) -> u16 {
    if gtli < 15 {
        0x7fff & !((1u16 << gtli) - 1)
    } else {
        0
    }
}

#[inline(always)]
fn deadzone_lane(value: u16, mask: u16, fused: bool) -> u16 {
    if fused && value & mask == 0 { 0 } else { value }
}

// This helper has no ISA requirements, so it can always inline inside the
// selected leaf. An outlined closure here adds a call to every code group and
// prevents the writer's local accumulator/cursor from staying in registers.
#[inline(always)]
fn put_group_planes<const PADDED: bool>(
    w: &mut RunWriter<'_, '_, PADDED>,
    planes: u64,
    g: u8,
    gtli: u8,
    signs: SignHandling,
) {
    let mut n = u32::from(g - gtli) * 4;
    let mut bits = (planes >> (u32::from(gtli) * 4)) & ((1u64 << n) - 1);
    if signs == SignHandling::Off {
        bits |= (planes >> 60) << n;
        n += 4;
    }
    if n > 32 {
        n -= 32;
        w.put(bits >> n, 32);
        bits &= (1u64 << n) - 1;
    }
    w.put(bits, n);
}

#[attune(dispatch, +v4(cfg(avx512)), +v4x(cfg(avx512)))]
fn pack_data_standard<const PADDED: bool>(
    w: &mut RunWriter<'_, '_, PADDED>,
    coeff: &[u16],
    gcli: &[u8],
    gtli: u8,
    signs: SignHandling,
    fused_deadzone: bool,
) {
    let dz_mask = deadzone_mask(gtli);
    let mut local = w.local();
    let (groups, tail) = coeff.as_chunks::<4>();
    for (data, &g) in groups.iter().zip(gcli) {
        if g > gtli {
            let planes = (attuned!(
                spread(deadzone_lane(data[0], dz_mask, fused_deadzone)),
                [_v3, _scalar]
            ) << 3)
                | (attuned!(
                    spread(deadzone_lane(data[1], dz_mask, fused_deadzone)),
                    [_v3, _scalar]
                ) << 2)
                | (attuned!(
                    spread(deadzone_lane(data[2], dz_mask, fused_deadzone)),
                    [_v3, _scalar]
                ) << 1)
                | attuned!(
                    spread(deadzone_lane(data[3], dz_mask, fused_deadzone)),
                    [_v3, _scalar]
                );
            put_group_planes(&mut local, planes, g, gtli, signs);
        }
    }
    if !tail.is_empty() {
        let mut data = [0; 4];
        data[..tail.len()].copy_from_slice(tail);
        let g = gcli[groups.len()];
        if g > gtli {
            let planes = (attuned!(
                spread(deadzone_lane(data[0], dz_mask, fused_deadzone)),
                [_v3, _scalar]
            ) << 3)
                | (attuned!(
                    spread(deadzone_lane(data[1], dz_mask, fused_deadzone)),
                    [_v3, _scalar]
                ) << 2)
                | (attuned!(
                    spread(deadzone_lane(data[2], dz_mask, fused_deadzone)),
                    [_v3, _scalar]
                ) << 1)
                | attuned!(
                    spread(deadzone_lane(data[3], dz_mask, fused_deadzone)),
                    [_v3, _scalar]
                );
            put_group_planes(&mut local, planes, g, gtli, signs);
        }
    }
    let state = local.into_state();
    w.restore_state(state);
}

fn pack_data_impl<const PADDED: bool>(
    w: &mut RunWriter<'_, '_, PADDED>,
    coeff: &[u16],
    gcli: &[u8],
    gtli: u8,
    signs: SignHandling,
    fused_deadzone: bool,
) {
    attuned!(
        pack_data_gfni(w, coeff, gcli, gtli, signs, fused_deadzone),
        [_v3_gfni_crypto, _scalar]
    );
}

fn pack_data<const PADDED: bool>(
    w: &mut RunWriter<'_, '_, PADDED>,
    coeff: &[u16],
    gcli: &[u8],
    gtli: u8,
    signs: SignHandling,
) {
    pack_data_impl(w, coeff, gcli, gtli, signs, false);
}

fn pack_data_deadzone<const PADDED: bool>(
    w: &mut RunWriter<'_, '_, PADDED>,
    coeff: &[u16],
    gcli: &[u8],
    gtli: u8,
    signs: SignHandling,
) {
    pack_data_impl(w, coeff, gcli, gtli, signs, true);
}

#[attune(_scalar_t)]
fn pack_data_gfni<const PADDED: bool>(
    _token: Token,
    w: &mut RunWriter<'_, '_, PADDED>,
    coeff: &[u16],
    gcli: &[u8],
    gtli: u8,
    signs: SignHandling,
    fused_deadzone: bool,
) {
    pack_data_standard(w, coeff, gcli, gtli, signs, fused_deadzone);
}

// Four groups per transpose, translated from SVT's GFNI packer
// (BSD-2-Clause-Patent); see LICENSE-UPSTREAM-BSD-2-Clause-Patent.md.
// Keep our guarded writer: the transpose does not require overstore padding.
#[attune(_v3_gfni_crypto_t)]
fn pack_data_gfni<const PADDED: bool>(
    _token: Token,
    w: &mut RunWriter<'_, '_, PADDED>,
    coeff: &[u16],
    gcli: &[u8],
    gtli: u8,
    signs: SignHandling,
    fused_deadzone: bool,
) {
    let byte_order = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        0, 2, 4, 6, 1, 3, 5, 7, 8, 10, 12, 14, 9, 11, 13, 15,
    ));
    let unit = _mm256_set1_epi64x(0x8040201008040201u64 as i64);
    let even_planes = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        0, 2, 4, 6, 0, 2, 4, 6, 8, 10, 12, 14, 8, 10, 12, 14,
    ));
    let odd_planes = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        1, 3, 5, 7, 1, 3, 5, 7, 9, 11, 13, 15, 9, 11, 13, 15,
    ));
    let low = _mm256_set1_epi8(15);
    let n = coeff.len() / 16 * 16;
    let mut local = w.local();
    for (data, groups) in coeff[..n]
        .as_chunks::<16>()
        .0
        .iter()
        .zip(gcli.as_chunks::<4>().0)
    {
        if groups.iter().all(|&g| g <= gtli) {
            continue;
        }
        let raw = _mm256_loadu_si256(data);
        let coefficients = if fused_deadzone {
            let zero = _mm256_setzero_si256();
            let active = _mm256_cmpeq_epi16(
                _mm256_and_si256(raw, _mm256_set1_epi16(deadzone_mask(gtli) as i16)),
                zero,
            );
            _mm256_andnot_si256(active, raw)
        } else {
            raw
        };
        let t =
            _mm256_gf2p8affine_epi64_epi8::<0>(unit, _mm256_shuffle_epi8(coefficients, byte_order));
        let swapped = _mm256_or_si256(
            _mm256_and_si256(_mm256_srli_epi16::<4>(t), low),
            _mm256_andnot_si256(low, _mm256_slli_epi16::<4>(t)),
        );
        let even = _mm256_blend_epi32::<0x55>(
            _mm256_shuffle_epi8(t, even_planes),
            _mm256_shuffle_epi8(swapped, even_planes),
        );
        let odd = _mm256_blend_epi32::<0x55>(
            _mm256_shuffle_epi8(swapped, odd_planes),
            _mm256_shuffle_epi8(t, odd_planes),
        );
        let all = _mm256_or_si256(_mm256_and_si256(even, low), _mm256_andnot_si256(low, odd));
        let mut planes = [0u64; 4];
        _mm256_storeu_si256(&mut planes, all);
        for (&bits, &g) in planes.iter().zip(groups) {
            if g > gtli {
                put_group_planes(&mut local, bits, g, gtli, signs);
            }
        }
    }
    let state = local.into_state();
    w.restore_state(state);
    if n < coeff.len() {
        pack_data_standard(w, &coeff[n..], &gcli[n / 4..], gtli, signs, fused_deadzone);
    }
}

fn align_check(w: &mut BitWriter<'_>, start: u32, expected: u32) -> Result<()> {
    w.align();
    if w.offset - start != expected {
        crate::error::located(Error::EncodeFrame)
    } else {
        Ok(())
    }
}
pub(crate) fn quantize(p: &mut Precinct, pi: &Pi, kind: QuantType) -> Result<()> {
    for c in 0..pi.comps_num as usize {
        for b in 0..pi.components[c].bands_num as usize {
            let band = &mut p.bands[c][b];
            for line in &mut band.lines[..pi.p_info[p.info].b_info[c][b].height as usize] {
                crate::quant::quantize(
                    &mut p.coeff[line.coeff.clone()],
                    &p.gcli[line.gcli.clone()],
                    band.gtli,
                    kind,
                )?;
            }
        }
    }
    Ok(())
}
#[inline(never)]
fn pack_gcli_entries<const PADDED: bool>(
    mut run: RunWriter<'_, '_, PADDED>,
    p: &Precinct,
    pi: &Pi,
    entries: &[u8],
    y: usize,
) {
    for &idx in entries {
        let g = pi.global_band_info[idx as usize];
        let c = g.comp_id as usize;
        let b = g.band_id as usize;
        let band = &p.bands[c][b];
        let cache = &band.cache[band.index];
        let line = p.line(c, b, y);
        let gtli = band.gtli;
        match cache.method {
            0 => {
                for &g in line.gcli {
                    run.unary(g.saturating_sub(gtli));
                }
            }
            1 => {
                let vp = &p.vp[cache.lines[y].vp.clone()];
                for &bits in vp {
                    run.unary(bits);
                }
            }
            2 => {
                for (chunk, &sig) in line.gcli.chunks(8).zip(line.sig) {
                    if sig > gtli {
                        for &g in chunk {
                            run.unary(g.saturating_sub(gtli));
                        }
                    }
                }
            }
            3 => {
                let vp = &p.vp[cache.lines[y].vp.clone()];
                let vp_sig = &p.vp_sig[cache.lines[y].vp_sig.clone()];
                for (chunk, &sig) in vp.chunks(8).zip(vp_sig) {
                    if sig == 0 {
                        for &bits in chunk {
                            run.unary(bits);
                        }
                    }
                }
            }
            _ => {
                for (group, &g) in line.gcli.iter().enumerate() {
                    let bits = if cache.method & 1 != 0 {
                        p.vp[cache.lines[y].vp.start + group]
                    } else {
                        g.saturating_sub(gtli)
                    };
                    run.unary(bits);
                }
            }
        }
    }
    run.finish();
}

pub(crate) fn precinct(
    w: &mut BitWriter<'_>,
    p: &mut Precinct,
    pi: &Pi,
    signs: SignHandling,
    fused_deadzone: bool,
) -> Result<()> {
    let start = w.used_bytes();
    let header = (40 + 2 * pi.bands_num_exists).div_ceil(8);
    let bytes = p
        .total
        .checked_sub(header)
        .ok_or_else(|| whereat::at!(Error::EncodeFrame))?;
    if bytes >= (1 << 24) {
        return crate::error::located(Error::EncodeFrame);
    }
    let length_at = w.used_bits();
    w.u24(bytes);
    w.u8(p.quant);
    w.u8(p.refinement);
    for g in &pi.global_band_info[..pi.bands_num_all as usize] {
        if g.band_id == BAND_NOT_EXIST {
            continue;
        }
        let c = g.comp_id as usize;
        let b = g.band_id as usize;
        let band = &p.bands[c][b];
        w.bits2(if pi.p_info[p.info].b_info[c][b].height != 0 {
            band.cache[band.index].method
        } else {
            0
        });
    }
    w.align();
    let mut retrieved = 0;
    for (i, pkt) in pi.packets[..pi.packets_num as usize].iter().enumerate() {
        let y = pkt.line_idx as usize;
        let entries = &pi.p_info[p.info].packet_bands[i];
        if !entries.valid {
            return crate::error::located(Error::EncodeFrame);
        }
        if entries.as_slice().is_empty() {
            continue;
        }
        let (data_bits, gcli_bits, sign_bits) = if pi.use_short_header {
            (15, 13, 11)
        } else {
            (20, 20, 15)
        };
        if p.data_size[i] >= (1 << data_bits)
            || p.gcli_size[i] >= (1 << gcli_bits)
            || p.sign_size[i] >= (1 << sign_bits)
        {
            return crate::error::located(Error::EncodeFrame);
        }
        let sign_at = crate::header::write_packet_header(
            w,
            !pi.use_short_header,
            p.raw[i],
            p.data_size[i],
            p.gcli_size[i],
            p.sign_size[i],
        );
        w.align();
        if p.raw[i] != 0 {
            let start = w.used_bytes();
            let mut nibbles = w.nibble_writer();
            for &idx in entries.as_slice() {
                let g = pi.global_band_info[idx as usize];
                let c = g.comp_id as usize;
                let b = g.band_id as usize;
                nibbles.extend(p.line(c, b, y).gcli);
            }
            nibbles.finish();
            align_check(w, start, p.gcli_size[i])?;
        } else {
            let start = w.used_bytes();
            for &idx in entries.as_slice() {
                let g = pi.global_band_info[idx as usize];
                let c = g.comp_id as usize;
                let b = g.band_id as usize;
                let band = &p.bands[c][b];
                let cache = &band.cache[band.index];
                let line = p.line(c, b, y);
                if cache.method == 2 {
                    for &s in line.sig {
                        w.bit((s <= band.gtli) as u8);
                    }
                } else if cache.method == 3 {
                    for &s in &p.vp_sig[cache.lines[y].vp_sig.clone()] {
                        w.bit(s);
                    }
                }
            }
            align_check(w, start, p.sig_size[i])?;
            let start = w.used_bytes();
            if let Some(run) = w.padded_run_writer(p.gcli_size[i]) {
                pack_gcli_entries(run, p, pi, entries.as_slice(), y);
            } else {
                pack_gcli_entries(w.run_writer(), p, pi, entries.as_slice(), y);
            }
            align_check(w, start, p.gcli_size[i])?;
        }
        let start = w.used_bytes();
        if let Some(mut run) = w.padded_run_writer(p.data_size[i]) {
            for &idx in entries.as_slice() {
                let g = pi.global_band_info[idx as usize];
                let c = g.comp_id as usize;
                let b = g.band_id as usize;
                let band = &p.bands[c][b];
                let line = p.line(c, b, y);
                if fused_deadzone {
                    pack_data_deadzone(&mut run, line.coeff, line.gcli, band.gtli, signs);
                } else {
                    pack_data(&mut run, line.coeff, line.gcli, band.gtli, signs);
                }
            }
            run.finish();
        } else {
            let mut run = w.run_writer();
            for &idx in entries.as_slice() {
                let g = pi.global_band_info[idx as usize];
                let c = g.comp_id as usize;
                let b = g.band_id as usize;
                let band = &p.bands[c][b];
                let line = p.line(c, b, y);
                if fused_deadzone {
                    pack_data_deadzone(&mut run, line.coeff, line.gcli, band.gtli, signs);
                } else {
                    pack_data(&mut run, line.coeff, line.gcli, band.gtli, signs);
                }
            }
            run.finish();
        }
        align_check(w, start, p.data_size[i])?;
        if signs != SignHandling::Off {
            let start = w.used_bytes();
            for &idx in entries.as_slice() {
                let g = pi.global_band_info[idx as usize];
                let c = g.comp_id as usize;
                let b = g.band_id as usize;
                let band = &p.bands[c][b];
                let line = p.line(c, b, y);
                for (j, &v) in line.coeff.iter().enumerate() {
                    if line.gcli[j / 4] > band.gtli && v != 0 {
                        w.bit((v >> 15) as u8);
                    }
                }
            }
            w.align();
            let actual = w.offset - start;
            if signs == SignHandling::Full {
                if actual != p.sign_size[i] {
                    return crate::error::located(Error::EncodeFrame);
                }
            } else {
                if actual > p.sign_size[i] {
                    return crate::error::located(Error::EncodeFrame);
                }
                w.update_bits(sign_at, actual, if pi.use_short_header { 11 } else { 15 });
                retrieved += p.sign_size[i] - actual;
            }
        }
    }
    if w.offset - start != p.total - p.padding - retrieved {
        return crate::error::located(Error::EncodeFrame);
    }
    if signs == SignHandling::Fast {
        p.retrieved = retrieved;
        if p.cut {
            w.update_bits(length_at, bytes - retrieved, 24);
        } else {
            w.padding_bytes(retrieved);
        }
    }
    w.padding_bytes(p.padding);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;

    #[test]
    fn padded_data_matches_guarded_packer() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for n in 0usize..=97 {
                let data: Vec<u16> = (0..n).map(|i| (i * 7919 + n * 131) as u16).collect();
                let groups: Vec<u8> = (0..n.div_ceil(4))
                    .map(|i| ((i * 7 + n) & 15) as u8)
                    .collect();
                for gtli in 0..=15 {
                    for signs in [SignHandling::Off, SignHandling::Full, SignHandling::Fast] {
                        for start in 0..8 {
                            let mut expected = [0xa5; 256];
                            let mut actual = expected;
                            let mut ew = BitWriter::new(&mut expected);
                            let mut aw = BitWriter::new(&mut actual);
                            for _ in 0..start {
                                ew.bit(1);
                                aw.bit(1);
                            }
                            let mut er = ew.run_writer();
                            pack_data(&mut er, &data, &groups, gtli, signs);
                            er.finish();
                            let cursor = (ew.offset, ew.bits_used);
                            let bytes = ew.used_bits().div_ceil(8) as usize;
                            let mut ar = aw.padded_run_writer(bytes as u32).unwrap();
                            pack_data(&mut ar, &data, &groups, gtli, signs);
                            ar.finish();
                            assert_eq!((aw.offset, aw.bits_used), cursor);
                            assert_eq!(
                                actual[..bytes],
                                expected[..bytes],
                                "n={n} gtli={gtli} start={start} {permutation}"
                            );
                            assert!(actual[bytes + 8..].iter().all(|&v| v == 0xa5));
                        }
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }

    #[test]
    fn fused_deadzone_matches_quantized_input_exactly() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for n in 0usize..=97 {
                for gtli in 0..=15 {
                    let data: Vec<u16> = (0..n)
                        .map(|i| {
                            let magnitude = ((i * 7919 + n * 131 + gtli as usize * 17) as u16)
                                & ((1u16 << ((i + n) % 16)) - 1);
                            let sign = u16::from((i + n + gtli as usize).is_multiple_of(3)) << 15;
                            // Include occasional negative zero and magnitudes straddling gtli.
                            sign | if i.is_multiple_of(7) { 0 } else { magnitude }
                        })
                        .collect();
                    let groups: Vec<u8> = (0..n.div_ceil(4))
                        .map(|i| ((i * 7 + n) & 15) as u8)
                        .collect();
                    for start in 0..8 {
                        let mut quantized = data.clone();
                        crate::quant::quantize(&mut quantized, &groups, gtli, QuantType::Deadzone)
                            .unwrap();
                        let run = |fused: bool, input: &[u16]| {
                            let mut bytes = vec![0xa5; 256];
                            let mut w = BitWriter::new(&mut bytes);
                            for _ in 0..start {
                                w.bit(1);
                            }
                            let mut r = w.run_writer();
                            if fused {
                                pack_data_deadzone(&mut r, input, &groups, gtli, SignHandling::Off);
                            } else {
                                pack_data(&mut r, input, &groups, gtli, SignHandling::Off);
                            }
                            r.finish();
                            let cursor = (w.offset, w.bits_used);
                            (bytes, cursor.0, cursor.1)
                        };
                        assert_eq!(
                            run(true, &data),
                            run(false, &quantized),
                            "n={n} gtli={gtli} start={start} {permutation}"
                        );
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }

    #[test]
    fn gfni_all_coefficient_patterns_match_scalar_planes() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for base in (0..=u16::MAX as u32).step_by(16) {
                let data: [u16; 16] = core::array::from_fn(|i| (base + i as u32) as u16);
                for gtli in 0..15 {
                    for signs in [SignHandling::Off, SignHandling::Full] {
                        let mut expected = [0xa5; 64];
                        let mut ew = BitWriter::new(&mut expected);
                        let mut er = ew.run_writer();
                        for group in data.as_chunks::<4>().0 {
                            let mut planes = 0u64;
                            for bit in (0..16).rev() {
                                for &v in group {
                                    planes = (planes << 1) | u64::from((v >> bit) & 1);
                                }
                            }
                            put_group_planes(&mut er, planes, 15, gtli, signs);
                        }
                        er.finish();
                        let cursor = (ew.offset, ew.bits_used);
                        let mut actual = [0xa5; 64];
                        let mut aw = BitWriter::new(&mut actual);
                        let mut ar = aw.run_writer();
                        pack_data(&mut ar, &data, &[15; 4], gtli, signs);
                        ar.finish();
                        assert_eq!((aw.offset, aw.bits_used), cursor);
                        assert_eq!(actual, expected, "base={base} gtli={gtli} {permutation}");
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }

    #[test]
    fn gfni_groups_tails_and_short_windows_match_guarded_packer() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for n in 0usize..=97 {
                let data: Vec<u16> = (0..n).map(|i| (i * 7919 + n * 131) as u16).collect();
                for gtli in 0..=15 {
                    let groups: Vec<u8> = (0..n.div_ceil(4))
                        .map(|i| ((i * 7 + n) & 15) as u8)
                        .collect();
                    for signs in [SignHandling::Off, SignHandling::Full, SignHandling::Fast] {
                        for capacity in [0, 1, 3, 4, 7, 8, 15, 16, 31, 128, 256] {
                            for start in 0..8 {
                                let run = |optimized: bool| {
                                    let mut bytes = vec![0xa5; capacity];
                                    let mut w = BitWriter::new(&mut bytes);
                                    for _ in 0..start {
                                        w.bit(1);
                                    }
                                    let mut r = w.run_writer();
                                    if optimized {
                                        pack_data(&mut r, &data, &groups, gtli, signs);
                                    } else {
                                        pack_data_standard(
                                            &mut r, &data, &groups, gtli, signs, false,
                                        );
                                    }
                                    r.finish();
                                    let cursor = (w.offset, w.bits_used);
                                    (bytes, cursor)
                                };
                                assert_eq!(
                                    run(true),
                                    run(false),
                                    "n={n} gtli={gtli} capacity={capacity} start={start} {permutation}"
                                );
                            }
                        }
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }
}
