//! PiEnc.c: buffer offsets and effective search bounds.
use crate::pi::*;
#[derive(Clone, Copy, Default)]
pub(crate) struct EncBand {
    pub coeff: usize,
}
#[derive(Clone, Copy, Default)]
pub(crate) struct PriorityBand {
    pub comp_id: u8,
    pub band_id: u8,
    pub gain: u8,
    pub priority: u8,
    pub pkt_idx: [u8; MAX_BAND_LINES],
}

pub(crate) struct PiEnc {
    pub bands: [[EncBand; 10]; 4],
    pub coeff_size: [usize; 4],
    pub max_quant: u32,
    pub max_refinement: u32,
    pub bands_by_priority: [PriorityBand; MAX_BANDS],
    pub bands_by_priority_num: usize,
}
impl PiEnc {
    pub(crate) fn new(pi: &Pi) -> Self {
        let mut s = Self {
            bands: [[EncBand::default(); 10]; 4],
            coeff_size: [0; 4],
            max_quant: 31,
            max_refinement: 0,
            bands_by_priority: [PriorityBand::default(); MAX_BANDS],
            bands_by_priority_num: 0,
        };
        let mut packet_map = [[[u8::MAX; MAX_BAND_LINES]; MAX_BANDS_PER_COMPONENT]; MAX_COMPONENTS];
        for (packet_idx, packet) in pi.packets[..pi.packets_num as usize].iter().enumerate() {
            let line = packet.line_idx as usize;
            if line >= MAX_BAND_LINES {
                continue;
            }
            for band_idx in packet.band_start as usize..packet.band_stop as usize {
                let g = pi.global_band_info[band_idx];
                if g.band_id != BAND_NOT_EXIST {
                    packet_map[g.comp_id as usize][g.band_id as usize][line] = packet_idx as u8;
                }
            }
        }
        for c in 0..pi.comps_num as usize {
            for b in 0..pi.components[c].bands_num as usize {
                let band = pi.components[c].bands[b];
                let rows = band.height_lines_num as usize;
                s.max_refinement = s.max_refinement.max(band.priority as u32);
                let entry = PriorityBand {
                    comp_id: c as u8,
                    band_id: b as u8,
                    gain: band.gain,
                    priority: band.priority,
                    pkt_idx: packet_map[c][b],
                };
                let mut pos = s.bands_by_priority_num;
                s.bands_by_priority_num += 1;
                while pos > 0 && s.bands_by_priority[pos - 1].priority > entry.priority {
                    s.bands_by_priority[pos] = s.bands_by_priority[pos - 1];
                    pos -= 1;
                }
                s.bands_by_priority[pos] = entry;
                s.bands[c][b] = EncBand {
                    coeff: s.coeff_size[c],
                };
                s.coeff_size[c] += band.width as usize * rows;
            }
        }
        if s.max_refinement < 255 {
            s.max_refinement += 1;
        }
        s.max_refinement = s.max_refinement.min(pi.bands_num_all - 1);
        while s.max_quant > 0 {
            let nonzero = (0..pi.comps_num as usize).any(|c| {
                (0..pi.components[c].bands_num as usize).any(|b| {
                    let band = pi.components[c].bands[b];
                    compute_truncation(
                        band.gain,
                        band.priority,
                        s.max_quant as u8,
                        s.max_refinement as u8,
                    ) != 15
                })
            });
            if nonzero {
                break;
            }
            s.max_quant -= 1;
        }
        s
    }
}
