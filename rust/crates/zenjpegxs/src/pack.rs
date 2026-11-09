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

// This helper has no ISA requirements, so it can always inline inside the
// selected leaf. An outlined closure here adds a call to every code group and
// prevents the writer's local accumulator/cursor from staying in registers.
#[inline(always)]
fn put_group_planes(w: &mut RunWriter<'_, '_>, planes: u64, g: u8, gtli: u8, signs: SignHandling) {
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
fn pack_data(w: &mut RunWriter<'_, '_>, coeff: &[u16], gcli: &[u8], gtli: u8, signs: SignHandling) {
    let mut local = w.local();
    let (groups, tail) = coeff.as_chunks::<4>();
    for (data, &g) in groups.iter().zip(gcli) {
        if g > gtli {
            let planes = (attuned!(spread(data[0]), [_v3, _scalar]) << 3)
                | (attuned!(spread(data[1]), [_v3, _scalar]) << 2)
                | (attuned!(spread(data[2]), [_v3, _scalar]) << 1)
                | attuned!(spread(data[3]), [_v3, _scalar]);
            put_group_planes(&mut local, planes, g, gtli, signs);
        }
    }
    if !tail.is_empty() {
        let mut data = [0; 4];
        data[..tail.len()].copy_from_slice(tail);
        let g = gcli[groups.len()];
        if g > gtli {
            let planes = (attuned!(spread(data[0]), [_v3, _scalar]) << 3)
                | (attuned!(spread(data[1]), [_v3, _scalar]) << 2)
                | (attuned!(spread(data[2]), [_v3, _scalar]) << 1)
                | attuned!(spread(data[3]), [_v3, _scalar]);
            put_group_planes(&mut local, planes, g, gtli, signs);
        }
    }
    let state = local.into_state();
    w.restore_state(state);
}

fn align_check(w: &mut BitWriter<'_>, start: u32, expected: u32) -> Result<()> {
    w.align();
    if w.offset - start != expected {
        Err(Error::EncodeFrame)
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
pub(crate) fn precinct(
    w: &mut BitWriter<'_>,
    p: &mut Precinct,
    pi: &Pi,
    signs: SignHandling,
) -> Result<()> {
    let start = w.used_bytes();
    let header = (40 + 2 * pi.bands_num_exists).div_ceil(8);
    let bytes = p.total.checked_sub(header).ok_or(Error::EncodeFrame)?;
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
            return Err(Error::EncodeFrame);
        }
        if entries.as_slice().is_empty() {
            continue;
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
            {
                let mut run = w.run_writer();
                for &idx in entries.as_slice() {
                    let g = pi.global_band_info[idx as usize];
                    let c = g.comp_id as usize;
                    let b = g.band_id as usize;
                    let band = &p.bands[c][b];
                    let cache = &band.cache[band.index];
                    let line = p.line(c, b, y);
                    for (group, &g) in line.gcli.iter().enumerate() {
                        if cache.method == 2 && line.sig[group / 8] <= band.gtli {
                            continue;
                        }
                        if cache.method == 3
                            && p.vp_sig[cache.lines[y].vp_sig.start + group / 8] != 0
                        {
                            continue;
                        }
                        let bits = if cache.method & 1 != 0 {
                            p.vp[cache.lines[y].vp.start + group]
                        } else {
                            g.saturating_sub(band.gtli)
                        };
                        run.unary(bits);
                    }
                }
                run.finish();
            }
            align_check(w, start, p.gcli_size[i])?;
        }
        let start = w.used_bytes();
        {
            let mut run = w.run_writer();
            for &idx in entries.as_slice() {
                let g = pi.global_band_info[idx as usize];
                let c = g.comp_id as usize;
                let b = g.band_id as usize;
                let band = &p.bands[c][b];
                let line = p.line(c, b, y);
                pack_data(&mut run, line.coeff, line.gcli, band.gtli, signs);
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
                    return Err(Error::EncodeFrame);
                }
            } else {
                if actual > p.sign_size[i] {
                    return Err(Error::EncodeFrame);
                }
                w.update_bits(sign_at, actual, if pi.use_short_header { 11 } else { 15 });
                retrieved += p.sign_size[i] - actual;
            }
        }
    }
    if w.offset - start != p.total - p.padding - retrieved {
        return Err(Error::EncodeFrame);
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
