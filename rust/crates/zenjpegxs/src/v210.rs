//! V210 packed 10-bit 4:2:2 line conversion.
//!
//! The wire format is little-endian independent of host byte order. A group of
//! six pixels occupies four 32-bit words:
//! `(Cb0,Y0,Cr0)`, `(Y1,Cb1,Y2)`, `(Cr1,Y3,Cb2)`, `(Y4,Cr2,Y5)`.

/// Pixels in one complete V210 group.
pub(crate) const PIXELS_PER_GROUP: usize = 6;
/// Bytes in one complete V210 group.
pub(crate) const BYTES_PER_GROUP: usize = 16;

/// Bytes occupied by the whole groups representing `width` pixels.
pub(crate) fn line_bytes(width: u32) -> usize {
    (width as usize).div_ceil(PIXELS_PER_GROUP) * BYTES_PER_GROUP
}

fn word(input: &[u8], group: usize, index: usize) -> u32 {
    let at = group * BYTES_PER_GROUP + index * 4;
    u32::from_le_bytes(input[at..at + 4].try_into().expect("v210 word"))
}

fn put_word(output: &mut [u8], group: usize, index: usize, value: u32) {
    let at = group * BYTES_PER_GROUP + index * 4;
    output[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn field(value: u32, shift: u32) -> u16 {
    ((value >> shift) & 0x3ff) as u16
}

/// Read one luma sample from a packed row. `x` is a luma pixel position.
pub(crate) fn sample_y(row: &[u8], x: usize) -> u16 {
    let group = x / PIXELS_PER_GROUP;
    match x % PIXELS_PER_GROUP {
        0 => field(word(row, group, 0), 10),
        1 => field(word(row, group, 1), 0),
        2 => field(word(row, group, 1), 20),
        3 => field(word(row, group, 2), 10),
        4 => field(word(row, group, 3), 0),
        _ => field(word(row, group, 3), 20),
    }
}

/// Read one Cb sample from a packed row. `x` is a chroma sample position.
pub(crate) fn sample_cb(row: &[u8], x: usize) -> u16 {
    let group = x / 3;
    match x % 3 {
        0 => field(word(row, group, 0), 0),
        1 => field(word(row, group, 1), 10),
        _ => field(word(row, group, 2), 20),
    }
}

/// Read one Cr sample from a packed row. `x` is a chroma sample position.
pub(crate) fn sample_cr(row: &[u8], x: usize) -> u16 {
    let group = x / 3;
    match x % 3 {
        0 => field(word(row, group, 0), 20),
        1 => field(word(row, group, 2), 0),
        _ => field(word(row, group, 3), 10),
    }
}

/// Unpack one row into planar 10-bit u16 samples. `width` is the even luma
/// width. Input and output tails follow the whole-group V210 contract.
#[cfg(test)]
pub(crate) fn unpack_line(
    input: &[u8],
    width: usize,
    y: &mut [u16],
    cb: &mut [u16],
    cr: &mut [u16],
) {
    debug_assert!(width.is_multiple_of(2));
    for x in 0..width {
        y[x] = sample_y(input, x);
    }
    for x in 0..width / 2 {
        cb[x] = sample_cb(input, x);
        cr[x] = sample_cr(input, x);
    }
}

fn triple(a: u16, b: u16, c: u16) -> u32 {
    (u32::from(a) & 0x3ff) | ((u32::from(b) & 0x3ff) << 10) | ((u32::from(c) & 0x3ff) << 20)
}

/// Pack one whole group. Samples beyond the end of a partial final group must
/// already be zero in the fixed-size input arrays.
pub(crate) fn pack_group(
    y: &[u16; PIXELS_PER_GROUP],
    cb: &[u16; 3],
    cr: &[u16; 3],
    group: usize,
    output: &mut [u8],
) {
    put_word(output, group, 0, triple(cb[0], y[0], cr[0]));
    put_word(output, group, 1, triple(y[1], cb[1], y[2]));
    put_word(output, group, 2, triple(cr[1], y[3], cb[2]));
    put_word(output, group, 3, triple(y[4], cr[2], y[5]));
}

/// Pack one row of planar 10-bit u16 samples. Samples beyond the end of a
/// partial final group and bits 30/31 are written as zero.
#[cfg(test)]
pub(crate) fn pack_line(y: &[u16], cb: &[u16], cr: &[u16], width: usize, output: &mut [u8]) {
    debug_assert!(width.is_multiple_of(2));
    for group in 0..width.div_ceil(PIXELS_PER_GROUP) {
        let first = group * PIXELS_PER_GROUP;
        let mut gy = [0u16; PIXELS_PER_GROUP];
        let mut gcb = [0u16; 3];
        let mut gcr = [0u16; 3];
        let pixels = (width - first).min(PIXELS_PER_GROUP);
        gy[..pixels].copy_from_slice(&y[first..first + pixels]);
        let chroma = pixels / 2;
        let cfirst = group * 3;
        gcb[..chroma].copy_from_slice(&cb[cfirst..cfirst + chroma]);
        gcr[..chroma].copy_from_slice(&cr[cfirst..cfirst + chroma]);
        pack_group(&gy, &gcb, &gcr, group, output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{vec, vec::Vec};

    #[test]
    fn group_mapping_is_exact() {
        let y = [11, 222, 333, 444, 555, 666];
        let cb = [101, 202, 303];
        let cr = [77, 88, 99];
        let mut packed = [0u8; BYTES_PER_GROUP];
        pack_line(&y, &cb, &cr, 6, &mut packed);
        let words: Vec<u32> = packed
            .as_chunks::<4>()
            .0
            .iter()
            .map(|w| u32::from_le_bytes(*w))
            .collect();
        assert_eq!(words[0], 101 | (11 << 10) | (77 << 20));
        assert_eq!(words[1], 222 | (202 << 10) | (333 << 20));
        assert_eq!(words[2], 88 | (444 << 10) | (303 << 20));
        assert_eq!(words[3], 555 | (99 << 10) | (666 << 20));
        let mut uy = [0u16; 6];
        let mut ucb = [0u16; 3];
        let mut ucr = [0u16; 3];
        unpack_line(&packed, 6, &mut uy, &mut ucb, &mut ucr);
        assert_eq!(uy, y);
        assert_eq!(ucb, cb);
        assert_eq!(ucr, cr);
    }

    #[test]
    fn partial_tail_group_zeroes_unused_samples() {
        for width in [2usize, 4, 8, 10] {
            let groups = width.div_ceil(6);
            let mut y = vec![0u16; groups * 6];
            let mut cb = vec![0u16; groups * 3];
            let mut cr = vec![0u16; groups * 3];
            for (i, v) in y.iter_mut().enumerate() {
                *v = ((i * 37 + 5) & 0x3ff) as u16;
            }
            for (i, v) in cb.iter_mut().enumerate() {
                *v = ((i * 41 + 7) & 0x3ff) as u16;
                cr[i] = ((i * 43 + 9) & 0x3ff) as u16;
            }
            let mut packed = vec![0xffu8; line_bytes(width as u32)];
            pack_line(
                &y[..width],
                &cb[..width / 2],
                &cr[..width / 2],
                width,
                &mut packed,
            );
            for bytes in packed.as_chunks::<4>().0 {
                assert_eq!(u32::from_le_bytes(*bytes) >> 30, 0);
            }
            let mut ry = vec![0u16; width];
            let mut rcb = vec![0u16; width / 2];
            let mut rcr = vec![0u16; width / 2];
            unpack_line(&packed, width, &mut ry, &mut rcb, &mut rcr);
            assert_eq!(ry, y[..width]);
            assert_eq!(rcb, cb[..width / 2]);
            assert_eq!(rcr, cr[..width / 2]);
            if width % 6 != 0 {
                let final_group = groups - 1;
                let used = width % 6;
                for pos in used..6 {
                    assert_eq!(sample_y(&packed, final_group * 6 + pos), 0);
                }
            }
        }
    }
}
