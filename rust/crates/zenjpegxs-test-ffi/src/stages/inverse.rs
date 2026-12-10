use crate::{
    header::{HeaderConst, HeaderDynamic},
    types::PlanesMut,
};
use core::ffi::c_void;

/// Private transport record. Fixed-width fields avoid inheriting an upstream C
/// struct's padding/layout; the C shim maps named upstream fields explicitly.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct InverseFrameConfig {
    pub width: u32,
    pub height: u32,
    pub horizontal: u32,
    pub vertical: u32,
    pub components: u32,
    pub depth: u32,
    pub sd: u32,
    pub cpih: u32,
    pub bw: u32,
    pub fq: u32,
    pub tnlt: u32,
    pub sigma: u32,
    pub alpha: u32,
    pub t1: u32,
    pub t2: u32,
    pub exponent: u32,
    pub cf: u32,
    pub e1: u32,
    pub e2: u32,
    pub sx: [u32; 4],
    pub sy: [u32; 4],
    pub xcrg: [u32; 4],
    pub ycrg: [u32; 4],
}
impl InverseFrameConfig {
    pub(super) fn headers(self) -> (HeaderConst, HeaderDynamic) {
        let h = HeaderConst {
            width: self.width as i32,
            height: self.height as i32,
            decom_h: self.horizontal as i32,
            decom_v: self.vertical as i32,
            comps_num: self.components as u8,
            bit_depth: [self.depth as u8; 4],
            sd: self.sd as i32,
            cpih: self.cpih as u8,
            sx: self.sx,
            sy: self.sy,
            coeff_group_size: 4,
            significance_group_size: 8,
            hsl: 16 >> self.vertical,
            ..Default::default()
        };
        let d = HeaderDynamic {
            bw: self.bw as u8,
            fq: self.fq as u8,
            tnlt: self.tnlt as u8,
            tnlt_sigma: self.sigma as u8,
            tnlt_alpha: self.alpha as u16,
            tnlt_t1: self.t1,
            tnlt_t2: self.t2,
            tnlt_e: self.exponent as u8,
            cf: self.cf as u8,
            cf_e1: self.e1 as u8,
            cf_e2: self.e2 as u8,
            xcrg: self.xcrg.map(|v| v as u16),
            ycrg: self.ycrg.map(|v| v as u16),
            ..Default::default()
        };
        (h, d)
    }
}

/// # Safety
/// config points to one initialized InverseFrameConfig.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_inverse_validate(config: *const InverseFrameConfig) -> i32 {
    crate::called();
    // SAFETY: caller supplies the initialized transport record.
    let (h, _) = unsafe { *config }.headers();
    match crate::decoder::test_access::validate(h) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// # Safety
/// All scalars/arrays have the C header's stated lengths. Each source has width*
/// height initialized u16s; used output allocations are mutually disjoint, with
/// allocation sizes in bytes and strides in samples. Inputs do not alias outputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_inverse_frame(
    config: *const InverseFrameConfig,
    sources: *const *const u16,
    offsets: *const u32,
    outputs: *const *mut c_void,
    strides: *const u32,
    allocations: *const u32,
) -> i32 {
    crate::called();
    // SAFETY: the fixture supplies each initialized descriptor and its buffers.
    let result = unsafe {
        (|| {
            let cfg = *config;
            let (h, d) = cfg.headers();
            if cfg.components > 4 {
                return crate::error::located(crate::Error::BadParameter);
            }
            let sources = crate::input(sources, 4);
            let raw_offsets = crate::input(offsets, 40);
            let outputs = crate::input(outputs, 4);
            let strides = crate::input(strides, 4);
            let allocations = crate::input(allocations, 4);
            let bands = core::array::from_fn(|c| {
                if c < cfg.components as usize {
                    crate::input(sources[c], cfg.width as usize * cfg.height as usize)
                } else {
                    &[][..]
                }
            });
            let offsets =
                core::array::from_fn(|c| core::array::from_fn(|b| raw_offsets[c * 10 + b]));
            if cfg.depth <= 8 {
                let planes = core::array::from_fn(|c| {
                    if c < cfg.components as usize {
                        (
                            crate::output(outputs[c].cast::<u8>(), allocations[c] as usize),
                            strides[c] as usize,
                        )
                    } else {
                        (&mut [][..], 0)
                    }
                });
                crate::decoder::test_access::reconstruct(
                    h,
                    d,
                    bands,
                    offsets,
                    PlanesMut::U8(planes),
                )
            } else {
                let planes = core::array::from_fn(|c| {
                    if c < cfg.components as usize {
                        (
                            crate::output(outputs[c].cast::<u16>(), allocations[c] as usize / 2),
                            strides[c] as usize,
                        )
                    } else {
                        (&mut [][..], 0)
                    }
                });
                crate::decoder::test_access::reconstruct(
                    h,
                    d,
                    bands,
                    offsets,
                    PlanesMut::U16(planes),
                )
            }
        })()
    };
    match result {
        Ok(()) => 0,
        Err(_) => 1,
    }
}
