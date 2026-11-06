//! PiEnc.c: buffer offsets and effective search bounds.
use crate::pi::*;
#[derive(Clone, Copy, Default)]
pub(crate) struct EncBand {
    pub coeff: usize,
    pub gc: usize,
    pub sig: usize,
    pub vpred: usize,
    pub vpred_sig: usize,
}
pub(crate) struct PiEnc {
    pub bands: [[EncBand; 10]; 4],
    pub coeff_size: [usize; 4],
    pub gc_size: [usize; 4],
    pub sig_size: [usize; 4],
    pub vpred_size: [usize; 4],
    pub vpred_sig_size: [usize; 4],
    pub max_quant: u32,
    pub max_refinement: u32,
}
impl PiEnc {
    pub(crate) fn new(pi: &Pi, significance: bool, vpred: bool) -> Self {
        let mut s = Self {
            bands: [[EncBand::default(); 10]; 4],
            coeff_size: [0; 4],
            gc_size: [0; 4],
            sig_size: [0; 4],
            vpred_size: [0; 4],
            vpred_sig_size: [0; 4],
            max_quant: 31,
            max_refinement: 0,
        };
        for c in 0..pi.comps_num as usize {
            for b in 0..pi.components[c].bands_num as usize {
                let band = pi.components[c].bands[b];
                let bi = pi.p_info[0].b_info[c][b];
                let rows = band.height_lines_num as usize;
                s.max_refinement = s.max_refinement.max(band.priority as u32);
                s.bands[c][b] = EncBand {
                    coeff: s.coeff_size[c],
                    gc: s.gc_size[c],
                    sig: s.sig_size[c],
                    vpred: s.vpred_size[c],
                    vpred_sig: s.vpred_sig_size[c],
                };
                s.coeff_size[c] += band.width as usize * rows;
                s.gc_size[c] += bi.gcli_width as usize * rows;
                if significance {
                    s.sig_size[c] += bi.significance_width as usize * rows;
                }
                if vpred {
                    s.vpred_size[c] += bi.gcli_width as usize * rows * 2;
                    if significance {
                        s.vpred_sig_size[c] += bi.significance_width as usize * rows * 2;
                    }
                }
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
