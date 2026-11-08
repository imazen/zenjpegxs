use core::ffi::c_void;

macro_rules! packed {
    ($name:ident,$ty:ty,$variant:ident,$depth:expr,$bw:expr,$offset:expr,$max:expr,$kernel:ident $(,$last:expr)?)=>{
        /// # Safety
        /// src contains width*3 initialized samples of the selected type. The
        /// three disjoint outputs contain width initialized writable samples;
        /// no output overlaps src. All pointers meet the sample's alignment.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(src: *const c_void,a: *mut c_void,b: *mut c_void,c: *mut c_void,width: u32) {
            crate::called();
            // SAFETY: the fixture supplies all four disjoint initialized rows.
            unsafe {
                let n=width as usize;
                let input=crate::PlanesRef::$variant([(crate::input(src.cast::<$ty>(),n*3),n*3),
                    (&[],0),(&[],0),(&[],0)]);
                let rows=crate::dwt::test_access::packed_row(input,width,$depth,$bw).expect("packed row fixture");
                for (row,dst) in rows.iter().zip([a,b,c]) {
                    // Undo the codec's centering with its actual output kernel;
                    // no separate deinterleaving implementation is introduced.
                    crate::kernels::$kernel(row,crate::output(dst.cast::<$ty>(),n),$offset,0,0,$max $(,$last)?);
                }
            }
        }
    }
}
packed!(xs_rust_rgb8, u8, U8, 8, 8, 128, 255, scale_out_8);
packed!(
    xs_rust_rgb16,
    u16,
    U16,
    14,
    16,
    32768,
    65535,
    scale_out_16,
    0
);
