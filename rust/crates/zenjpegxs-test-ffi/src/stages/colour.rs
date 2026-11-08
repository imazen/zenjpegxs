use super::inverse::InverseFrameConfig;
use crate::{PlanesMut, decoder::test_access};
use core::ffi::c_void;

/// # Safety
/// config is initialized. src contains src_stride*(height-1)+width i32s;
/// dst contains allocation initialized bytes, is aligned for its sample type,
/// and does not overlap src. Strides count samples, including zero as used by
/// the original whole-plane NLT fixtures.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_nlt_rows(
    config: *const InverseFrameConfig,
    src: *const i32,
    src_stride: u32,
    dst: *mut c_void,
    dst_stride: u32,
    allocation: usize,
    msb: u8,
) -> i32 {
    crate::called();
    // SAFETY: descriptors and initialized disjoint buffers obey the contract.
    let result = unsafe {
        let cfg = *config;
        let (h, d) = cfg.headers();
        let n = if cfg.height == 0 {
            0
        } else {
            (cfg.height as usize - 1) * src_stride as usize + cfg.width as usize
        };
        let src = crate::input(src, n);
        let planes = if cfg.depth <= 8 {
            PlanesMut::U8([
                (crate::output(dst.cast(), allocation), dst_stride as usize),
                (&mut [], 0),
                (&mut [], 0),
                (&mut [], 0),
            ])
        } else {
            PlanesMut::U16([
                (
                    crate::output(dst.cast(), allocation / 2),
                    dst_stride as usize,
                ),
                (&mut [], 0),
                (&mut [], 0),
                (&mut [], 0),
            ])
        };
        test_access::scale_lines(h, d, src, src_stride as usize, planes, msb != 0)
    };
    match result {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

macro_rules! rct {
    ($export:ident, $kernel:ident) => {
        /// # Safety
        /// a,b,c are disjoint initialized writable arrays of n i32s.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $export(a: *mut i32, b: *mut i32, c: *mut i32, n: u32) {
            crate::called();
            // SAFETY: the original fixture supplies disjoint live planes.
            unsafe {
                crate::kernels::$kernel(
                    crate::output(a, n as usize),
                    crate::output(b, n as usize),
                    crate::output(c, n as usize),
                );
            }
        }
    };
}
rct!(xs_rust_forward_rct, forward_rct);
rct!(xs_rust_inverse_rct, inverse_rct);
