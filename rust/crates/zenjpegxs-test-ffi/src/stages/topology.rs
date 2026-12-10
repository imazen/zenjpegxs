use crate::{ProxyMode, pi::Pi};
use core::ffi::c_void;

/// # Safety
/// params has eleven initialized u32s in the header's order, sx/sy have four,
/// and status is one writable initialized i32. No buffers overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_pi_new(
    params: *const u32,
    sx: *const u32,
    sy: *const u32,
    status: *mut i32,
) -> *mut c_void {
    crate::called();
    // SAFETY: each input descriptor has its documented initialized length.
    unsafe {
        let p = crate::input(params, 11);
        let sx = crate::input(sx, 4)
            .try_into()
            .expect("four sampling values");
        let sy = crate::input(sy, 4)
            .try_into()
            .expect("four sampling values");
        match Pi::compute(
            p[0] != 0,
            p[1],
            p[2],
            p[3],
            p[4],
            p[5],
            p[6],
            p[7],
            p[8],
            sx,
            sy,
            p[9],
            p[10],
        ) {
            Ok(pi) => {
                *status = 0;
                Box::into_raw(Box::new(pi)).cast()
            }
            Err(e) => {
                *status = {
                    let (error, _) = e.decompose();
                    crate::decoder_error(error)
                };
                core::ptr::null_mut()
            }
        }
    }
}

/// # Safety
/// handle is live and immutable; status is writable. The returned independent
/// clone is owned by the caller and must be released with xs_rust_pi_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_pi_proxy(
    handle: *const c_void,
    mode: u32,
    status: *mut i32,
) -> *mut c_void {
    crate::called();
    // SAFETY: caller owns a live Pi handle and the output scalar.
    unsafe {
        let mut pi = (*handle.cast::<Pi>()).clone();
        let mode = match mode {
            0 => ProxyMode::Full,
            1 => ProxyMode::Half,
            2 => ProxyMode::Quarter,
            _ => {
                *status = crate::decoder_error(crate::Error::BadParameter);
                return core::ptr::null_mut();
            }
        };
        match pi.update_proxy_mode(mode) {
            Ok(()) => {
                *status = 0;
                Box::into_raw(Box::new(pi)).cast()
            }
            Err(e) => {
                *status = {
                    let (error, _) = e.decompose();
                    crate::decoder_error(error)
                };
                core::ptr::null_mut()
            }
        }
    }
}

/// # Safety
/// handle is NULL or one exclusively owned handle from new/proxy, freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_pi_free(handle: *mut c_void) {
    if !handle.is_null() {
        // SAFETY: ownership was transferred by Box::into_raw.
        unsafe {
            drop(Box::from_raw(handle.cast::<Pi>()));
        }
    }
}

type Visitor = unsafe extern "C" fn(*mut c_void, u32, u32, u32, *const u32);
/// # Safety
/// handle is live; visitor/context stay valid, do not unwind, and retain no
/// pointers. Records are immediate immutable views: kind 0 has 16 words,
/// kind 1 has 8, kind 2 has 6, kind 3 has 2, kind 4 has 3 (see C++ mapper).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xs_rust_pi_visit(
    handle: *const c_void,
    visitor: Visitor,
    context: *mut c_void,
) {
    crate::called();
    // SAFETY: caller supplies a live handle and an immediate nonretaining visitor.
    unsafe {
        let p = &*handle.cast::<Pi>();
        let top = [
            p.comps_num,
            p.width,
            p.height,
            p.decom_h,
            p.decom_v,
            p.bands_num_all,
            p.bands_num_exists,
            p.coeff_group_size,
            p.significance_group_size,
            p.sd,
            p.precincts_per_slice,
            p.precincts_col_num,
            p.precincts_line_num,
            p.slice_num,
            p.use_short_header as u32,
            p.packets_num,
        ];
        visitor(context, 0, 0, 0, top.as_ptr());
        for (c, comp) in p.components.iter().enumerate() {
            let words = [
                comp.sx,
                comp.sy,
                comp.width,
                comp.height,
                comp.decom_h,
                comp.decom_v,
                comp.precinct_height,
                comp.bands_num,
            ];
            visitor(context, 1, c as u32, 0, words.as_ptr());
            for (b, band) in comp.bands.iter().enumerate() {
                let words = [
                    band.band_id,
                    band.width,
                    band.height,
                    band.height_lines_num,
                    band.gain as u32,
                    band.priority as u32,
                ];
                visitor(context, 2, c as u32, b as u32, words.as_ptr());
            }
        }
        for (i, g) in p.global_band_info.iter().enumerate() {
            visitor(
                context,
                3,
                i as u32,
                0,
                [g.comp_id as u32, g.band_id as u32].as_ptr(),
            );
        }
        for (i, pkt) in p.packets.iter().enumerate() {
            visitor(
                context,
                4,
                i as u32,
                0,
                [pkt.band_start, pkt.band_stop, pkt.line_idx].as_ptr(),
            );
        }
    }
}
