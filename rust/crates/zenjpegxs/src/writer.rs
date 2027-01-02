//! MSB-first codestream writer. Ports `BitstreamWriter.c` and `BitstreamWriter.h`.
//!
//! As in C, a write past the end of the window is dropped while the position
//! still advances; callers compare the position with the window afterwards.

pub(crate) struct BitWriter<'a> {
    pub mem: &'a mut [u8],
    pub offset: u32,
    pub bits_used: u32,
}

impl<'a> BitWriter<'a> {
    pub(crate) fn new(mem: &'a mut [u8]) -> Self {
        Self {
            mem,
            offset: 0,
            bits_used: 0,
        }
    }

    #[inline]
    fn put(&mut self, at: u64, v: u8) {
        if let Some(b) = self.mem.get_mut(at as usize) {
            *b = v;
        }
    }

    #[inline]
    fn or(&mut self, at: u64, v: u8) {
        if let Some(b) = self.mem.get_mut(at as usize) {
            *b |= v;
        }
    }

    pub(crate) fn used_bytes(&self) -> u32 {
        self.offset
    }

    pub(crate) fn used_bits(&self) -> u32 {
        self.offset.wrapping_mul(8).wrapping_add(self.bits_used)
    }

    pub(crate) fn u8(&mut self, v: u8) {
        self.put(self.offset as u64, v);
        self.offset += 1;
    }

    pub(crate) fn u16(&mut self, v: u16) {
        if self.offset as usize + 2 <= self.mem.len() {
            self.put(self.offset as u64, (v >> 8) as u8);
            self.put(self.offset as u64 + 1, v as u8);
        }
        self.offset += 2;
    }

    pub(crate) fn u24(&mut self, v: u32) {
        if self.offset as usize + 3 <= self.mem.len() {
            self.put(self.offset as u64, (v >> 16) as u8);
            self.put(self.offset as u64 + 1, (v >> 8) as u8);
            self.put(self.offset as u64 + 2, v as u8);
        }
        self.offset += 3;
    }

    pub(crate) fn u32(&mut self, v: u32) {
        if self.offset as usize + 4 <= self.mem.len() {
            let at = self.offset as u64;
            self.put(at, (v >> 24) as u8);
            self.put(at + 1, (v >> 16) as u8);
            self.put(at + 2, (v >> 8) as u8);
            self.put(at + 3, v as u8);
        }
        self.offset += 4;
    }

    pub(crate) fn fields_134(&mut self, a: u8, b: u8, c: u8) {
        self.u8((a << 7) | ((b & 0xF) << 4) | (c & 0xF));
    }

    pub(crate) fn fields_2x4(&mut self, a: u8, b: u8) {
        self.u8((a << 4) | (b & 0xF));
    }

    pub(crate) fn bit(&mut self, input: u8) {
        let bit = (input & 1) << (7 - self.bits_used);
        if self.bits_used == 0 {
            self.put(self.offset as u64, bit);
        } else {
            self.or(self.offset as u64, bit);
        }
        self.bits_used += 1;
        if self.bits_used == 8 {
            self.bits_used = 0;
            self.offset += 1;
        }
    }

    pub(crate) fn bits2(&mut self, input: u8) {
        let at = self.offset as u64;
        if self.bits_used < 7 {
            if self.bits_used == 0 {
                self.put(at, (input & 3) << 6);
            } else {
                self.or(at, (input & 3) << (6 - self.bits_used));
            }
            self.bits_used += 2;
            if self.bits_used == 8 {
                self.bits_used = 0;
                self.offset += 1;
            }
        } else {
            self.or(at, (input & 2) >> 1);
            self.put(at + 1, (input & 1) << 7);
            self.bits_used = 1;
            self.offset += 1;
        }
    }

    pub(crate) fn bits4(&mut self, input: u8) {
        let at = self.offset as u64;
        if self.bits_used < 4 {
            if self.bits_used == 0 {
                self.put(at, (input & 0xF) << 4);
            } else {
                self.or(at, (input & 0xF) << (4 - self.bits_used));
            }
            self.bits_used += 4;
        } else {
            match self.bits_used {
                4 => {
                    self.or(at, input & 0xF);
                    self.bits_used = 0;
                }
                5 => {
                    self.or(at, (input >> 1) & 7);
                    self.put(at + 1, (input & 1) << 7);
                    self.bits_used = 1;
                }
                6 => {
                    self.or(at, (input >> 2) & 3);
                    self.put(at + 1, (input & 3) << 6);
                    self.bits_used = 2;
                }
                _ => {
                    self.or(at, (input >> 3) & 1);
                    self.put(at + 1, (input & 7) << 5);
                    self.bits_used = 3;
                }
            }
            self.offset += 1;
        }
    }

    /// Replaces `bits` bits at bit offset `offset_bits`. `update_N_bits()`.
    pub(crate) fn update_bits(&mut self, offset_bits: u32, input: u32, mut bits: u32) {
        let mut at = (offset_bits >> 3) as usize;
        let bits_used = offset_bits & 7;
        if bits_used != 0 {
            let left = 8 - bits_used;
            let n = bits.min(left);
            if let Some(b) = self.mem.get_mut(at) {
                *b &= !((((1u32 << n) - 1) << (left - n)) as u8);
                *b |= ((input >> (bits - n)) << (left - n)) as u8;
            }
            if left > n {
                return;
            }
            bits -= n;
            at += 1;
        }
        while bits > 7 {
            if let Some(b) = self.mem.get_mut(at) {
                *b = ((input >> (bits - 8)) & 0xFF) as u8;
            }
            bits -= 8;
            at += 1;
        }
        if bits != 0
            && let Some(b) = self.mem.get_mut(at)
        {
            *b &= !((((1u32 << bits) - 1) << (8 - bits)) as u8);
            *b |= ((input & ((1 << bits) - 1)) << (8 - bits)) as u8;
        }
    }

    pub(crate) fn align(&mut self) {
        if self.bits_used != 0 {
            self.offset += 1;
            self.bits_used = 0;
        }
    }

    pub(crate) fn padding_bytes(&mut self, nbytes: u32) {
        let start = (self.offset as usize).min(self.mem.len());
        let end = (self.offset as usize + nbytes as usize).min(self.mem.len());
        self.mem[start..end].fill(0);
        self.offset += nbytes;
    }

    /// Appends unary and flag runs through a 64-bit accumulator. `bit_writer_t`.
    #[inline]
    pub(crate) fn run_writer(&mut self) -> RunWriter<'_, 'a> {
        let (acc, nbits) = if self.bits_used != 0 {
            let byte = self.mem.get(self.offset as usize).copied().unwrap_or(0);
            ((byte >> (8 - self.bits_used)) as u64, self.bits_used)
        } else {
            (0, 0)
        };
        let pos = self.offset as usize;
        RunWriter {
            w: self,
            pos,
            acc,
            nbits,
        }
    }

    // Whole data-packet size is known before serialization. Eight spare bytes
    // belong to this output window; subsequent sections overwrite that padding.
    #[inline]
    pub(crate) fn padded_run_writer(&mut self, bytes: u32) -> Option<RunWriter<'_, 'a, true>> {
        let end = (self.offset as usize)
            .checked_add(bytes as usize)?
            .checked_add(8)?;
        if end > self.mem.len() {
            return None;
        }
        let acc = if self.bits_used == 0 {
            0
        } else {
            self.mem.get(self.offset as usize).copied().unwrap_or(0) >> (8 - self.bits_used)
        };
        let pos = self.offset as usize;
        let nbits = self.bits_used;
        Some(RunWriter {
            w: self,
            pos,
            acc: u64::from(acc),
            nbits,
        })
    }

    /// Appends group nibbles through a 64-bit accumulator. `nib_writer_t`.
    #[inline]
    pub(crate) fn nibble_writer(&mut self) -> NibbleWriter<'_, 'a> {
        let (acc, nnib) = if self.bits_used != 0 {
            let byte = self.mem.get(self.offset as usize).copied().unwrap_or(0);
            ((byte >> 4) as u64, 1)
        } else {
            (0, 0)
        };
        let pos = self.offset as usize;
        NibbleWriter {
            w: self,
            pos,
            acc,
            nnib,
        }
    }
}

#[inline]
fn store_be32(mem: &mut [u8], pos: usize, be: u32) {
    if let Some(d) = mem.get_mut(pos..pos + 4) {
        d.copy_from_slice(&be.to_be_bytes());
    }
}

pub(crate) struct RunWriter<'w, 'a, const PADDED: bool = false> {
    w: &'w mut BitWriter<'a>,
    pos: usize,
    acc: u64,
    nbits: u32,
}

impl<'w, 'a, const PADDED: bool> RunWriter<'w, 'a, PADDED> {
    // Copy inside the hot ISA leaf so output byte stores cannot make the
    // compiler reload the accumulator/cursor from the caller-owned object.
    #[inline]
    pub(crate) fn local(&mut self) -> RunWriter<'_, 'a, PADDED> {
        RunWriter {
            w: &mut *self.w,
            pos: self.pos,
            acc: self.acc,
            nbits: self.nbits,
        }
    }

    #[inline]
    pub(crate) fn into_state(self) -> (usize, u64, u32) {
        (self.pos, self.acc, self.nbits)
    }

    #[inline]
    pub(crate) fn restore_state(&mut self, (pos, acc, nbits): (usize, u64, u32)) {
        self.pos = pos;
        self.acc = acc;
        self.nbits = nbits;
    }

    /// `len` is at most 32 and `value` holds `len` significant low bits.
    #[inline]
    pub(crate) fn put(&mut self, value: u64, len: u32) {
        if PADDED {
            self.acc = (self.acc << len) | value;
            self.nbits += len;
            let bytes = self.acc.wrapping_shl(64 - self.nbits).to_be_bytes();
            if let Some(out) = self.w.mem.get_mut(self.pos..self.pos + 8) {
                out.copy_from_slice(&bytes);
            }
            self.pos += (self.nbits / 8) as usize;
            self.nbits %= 8;
            self.acc &= (1u64 << self.nbits) - 1;
            return;
        }
        self.acc = (self.acc << len) | value;
        self.nbits += len;
        if self.nbits >= 32 {
            self.nbits -= 32;
            let be = (self.acc >> self.nbits) as u32;
            store_be32(self.w.mem, self.pos, be);
            self.pos += 4;
            self.acc &= (1u64 << self.nbits) - 1;
        }
    }

    /// A unary code: `nbits` ones and a terminating zero.
    /// Buffers up to 32 bits in `acc` before flushing 4 bytes so consecutive short
    /// unary codes do not trigger overlapping 8-byte stores on every bit.
    #[inline]
    pub(crate) fn unary(&mut self, nbits: u8) {
        let len = nbits as u32 + 1;
        let value = ((1u64 << nbits) - 1) << 1;
        self.acc = (self.acc << len) | value;
        self.nbits += len;
        if self.nbits >= 32 {
            self.nbits -= 32;
            let be = (self.acc >> self.nbits) as u32;
            store_be32(self.w.mem, self.pos, be);
            self.pos += 4;
            self.acc &= (1u64 << self.nbits) - 1;
        }
    }

    pub(crate) fn finish(mut self) {
        let mut n = self.nbits;
        let a = self.acc;
        while n >= 8 {
            n -= 8;
            if let Some(b) = self.w.mem.get_mut(self.pos) {
                *b = (a >> n) as u8;
            }
            self.pos += 1;
        }
        if n != 0
            && let Some(b) = self.w.mem.get_mut(self.pos)
        {
            *b = ((a & ((1u64 << n) - 1)) << (8 - n)) as u8;
        }
        self.w.offset = self.pos as u32;
        self.w.bits_used = n;
    }
}

pub(crate) struct NibbleWriter<'w, 'a> {
    w: &'w mut BitWriter<'a>,
    pos: usize,
    acc: u64,
    nnib: u32,
}

impl NibbleWriter<'_, '_> {
    #[inline]
    pub(crate) fn put(&mut self, nibble: u32) {
        self.acc = (self.acc << 4) | nibble as u64;
        self.nnib += 1;
        if self.nnib == 8 {
            store_be32(self.w.mem, self.pos, self.acc as u32);
            self.pos += 4;
            self.acc = 0;
            self.nnib = 0;
        }
    }

    /// Bulk raw-GCLI path; guarded puts retain short-buffer and corrupt-value
    /// behavior when a complete packed block cannot be written.
    pub(crate) fn extend(&mut self, mut values: &[u8]) {
        while self.nnib != 0 && !values.is_empty() {
            self.put(values[0] as u32);
            values = &values[1..];
        }
        let n = values.len() / 32 * 32;
        if n != 0
            && let Some(out) = self.w.mem.get_mut(self.pos..self.pos + n / 2)
            && crate::kernels::pack_raw_gcli(&values[..n], out)
        {
            self.pos += n / 2;
            values = &values[n..];
        }
        for &g in values {
            self.put(g as u32);
        }
    }

    pub(crate) fn finish(mut self) {
        let mut n = self.nnib;
        let a = self.acc;
        while n >= 2 {
            if let Some(b) = self.w.mem.get_mut(self.pos) {
                *b = ((a >> ((n - 2) * 4)) & 0xFF) as u8;
            }
            self.pos += 1;
            n -= 2;
        }
        if n == 1
            && let Some(b) = self.w.mem.get_mut(self.pos)
        {
            *b = ((a & 0xF) << 4) as u8;
        }
        self.w.offset = self.pos as u32;
        self.w.bits_used = n * 4;
    }
}

#[cfg(test)]
mod raw_tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn raw_gcli_bulk_preserves_guarded_nibble_writes() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for n in 0..=160 {
                for capacity in 0..=100 {
                    for initial in [0, 4] {
                        for invalid in 0..3 {
                            let values: Vec<u8> = (0..n)
                                .map(|i| {
                                    if invalid == 2 && i + 1 == n {
                                        128
                                    } else {
                                        ((i * 13 + n) & if invalid == 1 { 255 } else { 15 }) as u8
                                    }
                                })
                                .collect();
                            let mut expected = [0xa5; 104];
                            let mut actual = expected;
                            let (expected_pos, expected_bits) = {
                                let mut writer = BitWriter::new(&mut expected[2..2 + capacity]);
                                writer.bits_used = initial;
                                let mut w = writer.nibble_writer();
                                for &g in &values {
                                    w.put(g as u32);
                                }
                                w.finish();
                                (writer.offset, writer.bits_used)
                            };
                            let (pos, bits) = {
                                let mut writer = BitWriter::new(&mut actual[2..2 + capacity]);
                                writer.bits_used = initial;
                                let mut w = writer.nibble_writer();
                                let at = n / 3;
                                w.extend(&values[..at]);
                                w.extend(&values[at..]);
                                w.finish();
                                (writer.offset, writer.bits_used)
                            };
                            assert_eq!((pos, bits), (expected_pos, expected_bits));
                            assert_eq!(
                                actual, expected,
                                "n={n} cap={capacity} initial={initial} invalid={invalid} {permutation}"
                            );
                        }
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }
}

#[cfg(test)]
mod padded_tests {
    use super::*;

    #[test]
    fn padded_runs_match_guarded_bits_and_respect_the_spare_window() {
        for start in 0..8 {
            for seed in 0..64u64 {
                let mut guarded = [0xa5; 1024];
                let mut padded = guarded;
                let mut expected = BitWriter::new(&mut guarded);
                let mut actual = BitWriter::new(&mut padded);
                for _ in 0..start {
                    expected.bit(1);
                    actual.bit(1);
                }
                let mut bits = start;
                let mut values = [(0, 0); 64];
                let mut rng = seed + 1;
                for item in &mut values {
                    rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let len = (rng % 33) as u32;
                    *item = (rng & ((1u64 << len) - 1), len);
                    bits += len;
                }
                let bytes = bits.div_ceil(8) as usize;
                let mut er = expected.run_writer();
                let mut ar = actual.padded_run_writer(bytes as u32).unwrap();
                for (value, len) in values {
                    er.put(value, len);
                    ar.put(value, len);
                }
                er.finish();
                ar.finish();
                assert_eq!(
                    (actual.offset, actual.bits_used),
                    (expected.offset, expected.bits_used)
                );
                assert_eq!(padded[..bytes], guarded[..bytes]);
                assert!(padded[bytes + 8..].iter().all(|&v| v == 0xa5));
            }
        }
        for capacity in 0..32usize {
            for bytes in 0..32u32 {
                let mut data = [0xa5; 32];
                let mut w = BitWriter::new(&mut data[..capacity]);
                assert_eq!(
                    w.padded_run_writer(bytes).is_some(),
                    bytes as usize + 8 <= capacity
                );
                assert_eq!(data, [0xa5; 32]);
            }
        }
    }
}
