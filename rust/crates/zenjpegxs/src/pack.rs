//! PackPrecinct.c and QuantStageProcess.c.
use crate::{
    error::{Error, Result},
    pi::*,
    rc::Precinct,
    types::*,
    writer::BitWriter,
};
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
                for &g in p.line(c, b, y).gcli {
                    nibbles.put(g as u32);
                }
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
        for &idx in entries.as_slice() {
            let g = pi.global_band_info[idx as usize];
            let c = g.comp_id as usize;
            let b = g.band_id as usize;
            let band = &p.bands[c][b];
            let line = p.line(c, b, y);
            for (group, data) in line.coeff.chunks(4).enumerate() {
                let g = line.gcli[group];
                if g <= band.gtli {
                    continue;
                }
                if signs == SignHandling::Off {
                    for j in 0..4 {
                        w.bit(data.get(j).copied().unwrap_or(0).wrapping_shr(15) as u8);
                    }
                }
                for bit in (band.gtli..g).rev() {
                    for j in 0..4 {
                        w.bit((data.get(j).copied().unwrap_or(0) >> bit) as u8);
                    }
                }
            }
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
