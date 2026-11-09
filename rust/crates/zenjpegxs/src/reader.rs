//! MSB-first codestream reader. Ports `BitstreamReader.c`.
//!
//! Out-of-range reads return zero instead of panicking. Callers check budgets
//! first, as the C code does, so this never changes the result on a stream the
//! C library reads inside its buffer.

#[derive(Clone, Copy)]
pub(crate) struct BitReader<'a> {
    pub mem: &'a [u8],
    pub offset: u32,
    pub bits_used: u32,
}

impl<'a> BitReader<'a> {
    pub(crate) fn new(mem: &'a [u8]) -> Self {
        Self {
            mem,
            offset: 0,
            bits_used: 0,
        }
    }

    #[inline]
    pub(crate) fn at(&self, i: usize) -> u8 {
        self.mem.get(i).copied().unwrap_or(0)
    }

    #[inline]
    fn cur(&self) -> u8 {
        self.at(self.offset as usize)
    }

    pub(crate) fn u8(&mut self) -> u8 {
        let v = self.cur();
        self.offset += 1;
        v
    }

    pub(crate) fn u16(&mut self) -> u16 {
        let o = self.offset as usize;
        let v = (self.at(o) as u16) << 8 | self.at(o + 1) as u16;
        self.offset += 2;
        v
    }

    pub(crate) fn u24(&mut self) -> u32 {
        let o = self.offset as usize;
        let v = (self.at(o) as u32) << 16 | (self.at(o + 1) as u32) << 8 | self.at(o + 2) as u32;
        self.offset += 3;
        v
    }

    pub(crate) fn u32(&mut self) -> u32 {
        let o = self.offset as usize;
        let v = (self.at(o) as u32) << 24
            | (self.at(o + 1) as u32) << 16
            | (self.at(o + 2) as u32) << 8
            | self.at(o + 3) as u32;
        self.offset += 4;
        v
    }

    pub(crate) fn fields_2222(&mut self) -> [u8; 4] {
        let m = self.u8();
        [m >> 6, (m >> 4) & 3, (m >> 2) & 3, m & 3]
    }

    pub(crate) fn fields_134(&mut self) -> [u8; 3] {
        let m = self.u8();
        [m >> 7, (m >> 4) & 7, m & 0xF]
    }

    pub(crate) fn fields_2x4(&mut self) -> [u8; 2] {
        let m = self.u8();
        [m >> 4, m & 0xF]
    }

    pub(crate) fn bit(&mut self) -> u8 {
        let v = (self.cur() >> (7 - self.bits_used)) & 1;
        self.bits_used += 1;
        if self.bits_used == 8 {
            self.bits_used = 0;
            self.offset += 1;
        }
        v
    }

    /// Decode aligned raw GCLI bytes in blocks, retaining padded single-nibble
    /// reads at both ends and when the input window is short.
    pub(crate) fn raw_gclis(&mut self, mut output: &mut [u8]) {
        if self.bits_used == 4 && !output.is_empty() {
            output[0] = self.nibble();
            output = &mut output[1..];
        }
        if self.bits_used == 0 {
            let (blocks, tail) = output.as_chunks_mut::<32>();
            for block in blocks {
                if let Some(input) = self
                    .mem
                    .get(self.offset as usize..self.offset as usize + 16)
                {
                    crate::kernels::unpack_raw_gcli(input.try_into().unwrap(), block);
                    self.offset += 16;
                } else {
                    for g in block {
                        *g = self.nibble();
                    }
                }
            }
            output = tail;
        }
        for g in output {
            *g = self.nibble();
        }
    }

    /// `read_2_bit()`, including its result when the two bits straddle a byte
    /// boundary: the C expression is kept as written because the port is
    /// bit-exact. Headers keep this reader on even bit positions.
    pub(crate) fn bits2(&mut self) -> u8 {
        let m = self.cur();
        if self.bits_used < 7 {
            let v = (m >> (6 - self.bits_used)) & 3;
            self.bits_used += 2;
            if self.bits_used == 8 {
                self.bits_used = 0;
                self.offset += 1;
            }
            v
        } else {
            let v = (((m as i32 & 1) << 1) & ((m as i32 + 1) >> 7)) as u8;
            self.bits_used = 1;
            self.offset += 1;
            v
        }
    }

    #[inline]
    pub(crate) fn nibble(&mut self) -> u8 {
        let m = self.cur();
        if self.bits_used == 4 {
            self.bits_used = 0;
            self.offset += 1;
            m & 0xF
        } else if self.bits_used == 0 {
            self.bits_used = 4;
            m >> 4
        } else {
            // read_4_bits also accepts unaligned positions, including a
            // nibble spanning two bytes. Keep the usual 0/4 paths above.
            let word = ((m as u16) << 8) | self.at((self.offset as usize).saturating_add(1)) as u16;
            let value = ((word >> (12 - self.bits_used)) & 0xf) as u8;
            self.skip_bits(4);
            value
        }
    }

    #[inline]
    pub(crate) fn plane_word(&self) -> Option<&[u8; 8]> {
        self.mem.get(self.offset as usize..)?.first_chunk::<8>()
    }

    /// Read 1–15 nibble-aligned bitplanes with a single word load. The short
    /// window path preserves the reader's existing zero padding at EOF.
    #[inline]
    pub(crate) fn planes(&mut self, bits: u32) -> u64 {
        debug_assert!((4..=60).contains(&bits) && bits.is_multiple_of(4));
        debug_assert!(self.bits_used == 0 || self.bits_used == 4);
        let at = self.offset as usize;
        let word = if let Some(bytes) = self.plane_word() {
            u64::from_be_bytes(*bytes)
        } else {
            u64::from_be_bytes(core::array::from_fn(|i| self.at(at.saturating_add(i))))
        };
        let value = (word << self.bits_used) >> (64 - bits);
        self.skip_bits(bits);
        value
    }

    pub(crate) fn align(&mut self) {
        if self.bits_used != 0 {
            self.bits_used = 0;
            self.offset += 1;
        }
    }

    pub(crate) fn enough_bytes(&self, nbytes: u32) -> bool {
        let left = (self.mem.len() as u32)
            .wrapping_sub(self.offset)
            .wrapping_sub(u32::from(self.bits_used != 0));
        nbytes <= left
    }

    pub(crate) fn add_padding(&mut self, nbytes: u32) {
        self.offset = self.offset.wrapping_add(nbytes);
    }

    pub(crate) fn skip_bits(&mut self, nbits: u32) {
        let t = self.bits_used + nbits;
        self.offset += t / 8;
        self.bits_used = t % 8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_gcli_bulk_preserves_all_offsets_short_windows_and_tails() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for length in 0..=40 {
                let bytes: alloc::vec::Vec<u8> =
                    (0..length).map(|i| (i * 37 + length * 13) as u8).collect();
                for initial in 0..8 {
                    for n in 0..=97 {
                        let mut reference = BitReader::new(&bytes);
                        reference.bits_used = initial;
                        let mut actual = reference;
                        let mut expected = [0xa5; 100];
                        let mut output = expected;
                        for g in &mut expected[1..1 + n] {
                            *g = reference.nibble();
                        }
                        actual.raw_gclis(&mut output[1..1 + n]);
                        assert_eq!(
                            output, expected,
                            "length={length} initial={initial} n={n} {permutation}"
                        );
                        assert_eq!(
                            (actual.offset, actual.bits_used),
                            (reference.offset, reference.bits_used)
                        );
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }

    #[test]
    fn nibbles_preserve_every_start_position_and_reader_state() {
        let bytes = [0x00, 0xaa, 0x55, 0xcc, 0x33, 0xee, 0x77, 0x3b, 0x1d, 0xff];
        for offset in 0..bytes.len() {
            for bits_used in 0..8 {
                let mut reference = BitReader::new(&bytes);
                reference.offset = offset as u32;
                reference.bits_used = bits_used;
                let mut candidate = reference;
                for _ in 0..4 {
                    let expected = (0..4).fold(0, |v, _| (v << 1) | reference.bit());
                    assert_eq!(candidate.nibble(), expected);
                    assert_eq!(candidate.offset, reference.offset);
                    assert_eq!(candidate.bits_used, reference.bits_used);
                }
            }
        }
    }

    #[test]
    fn plane_words_preserve_nibble_reads_at_short_windows() {
        let bytes: [u8; 10] = core::array::from_fn(|i| (i * 79 + 37) as u8);
        for len in 0..=bytes.len() {
            for offset in 0..=len + 2 {
                for start in [0, 4] {
                    for planes in 1..=15 {
                        let mut old = BitReader::new(&bytes[..len]);
                        old.offset = offset as u32;
                        old.bits_used = start;
                        let mut new = old;
                        let mut expected = 0u64;
                        for _ in 0..planes {
                            expected = (expected << 4) | u64::from(old.nibble());
                        }
                        assert_eq!(new.planes(planes * 4), expected);
                        assert_eq!((new.offset, new.bits_used), (old.offset, old.bits_used));
                    }
                }
            }
        }
    }
}
