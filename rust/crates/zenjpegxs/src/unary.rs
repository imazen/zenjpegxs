//! Bounded byte-table unary runs, following SVT's AVX2 run-decoder approach.
//! The caller retries its original scalar reader on any incomplete/invalid run.
use crate::reader::BitReader;
use archmage::prelude::*;

// Separate 8-byte rows keep each position-table load within one cache line.
const fn byte_ends() -> [[u8; 8]; 256] {
    let mut result = [[0; 8]; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut bit = 0;
        let mut n = 0;
        while bit < 8 {
            if byte & (128 >> bit) != 0 {
                result[byte][n] = bit;
                n += 1;
            }
            bit += 1;
        }
        byte += 1;
    }
    result
}
const fn byte_counts() -> [u8; 256] {
    let mut result = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        result[byte] = (byte as u8).count_ones() as u8;
        byte += 1;
    }
    result
}
#[repr(align(64))]
struct PositionsTable([[u8; 8]; 256]);
static BYTE_ENDS: PositionsTable = PositionsTable(byte_ends());
const BYTE_COUNTS: [u8; 256] = byte_counts();

#[attune(_*_t, +v4(cfg(avx512)), +v4x(cfg(avx512)), define(u16x8, u16x16))]
fn k_run(
    token: Token,
    reader: &BitReader<'_>,
    budget: i32,
    output: &mut [u8],
    offset: u8,
) -> Option<u32> {
    if budget < 0 || offset > 224 || reader.bits_used > 7 {
        return None;
    }
    let start = (reader.offset as usize)
        .checked_mul(8)?
        .checked_add(reader.bits_used as usize)?;
    let limit = start
        .checked_add(budget as usize)?
        .min(reader.mem.len().checked_mul(8)?);
    let mut pos = start;
    let mut done = 0;
    while done < output.len() {
        let want = (output.len() - done).min(64);
        let base = pos / 8;
        // A valid code occupies at most 32 bits. Bound a failed scan too.
        let end_byte = limit.div_ceil(8).min(base.checked_add(want * 4 + 1)?);
        if base >= end_byte {
            return None;
        }
        let mut ends = [0u16; 73];
        ends[0] = ((pos & 7) as u16).wrapping_sub(1);
        let mut n = 0;
        let mut byte = base;
        while n < want && byte < end_byte {
            let mut value = !reader.mem[byte];
            if byte == base {
                value &= u8::MAX >> (pos & 7);
            }
            if (byte + 1) * 8 > limit {
                value &= u8::MAX << (8 - (limit & 7));
            }
            let positions = BYTE_ENDS.0[value as usize];
            let bias = u16x8::splat_t(token, ((byte - base) * 8) as u16);
            let positions = u16x8::from_array_t(token, positions.map(u16::from)) + bias;
            ends[n + 1..n + 9].copy_from_slice(&positions.to_array());
            n += BYTE_COUNTS[value as usize] as usize;
            byte += 1;
        }
        if n < want {
            return None;
        }
        let mut i = 0;
        while i + 16 <= want {
            let next = u16x16::from_slice_t(token, &ends[i + 1..i + 17]);
            let previous = u16x16::from_slice_t(token, &ends[i..i + 16]);
            let lengths = next - previous;
            if lengths.simd_gt(u16x16::splat_t(token, 32)).any_true() {
                return None;
            }
            let values = (lengths + u16x16::splat_t(token, offset as u16)
                - u16x16::splat_t(token, 1))
            .bitcast_i16x16();
            output[done + i..done + i + 16]
                .copy_from_slice(&values.narrow_saturating_u8(values).to_array()[..16]);
            i += 16;
        }
        while i < want {
            let length = ends[i + 1].wrapping_sub(ends[i]);
            if !(1..=32).contains(&length) {
                return None;
            }
            output[done + i] = (offset as u16 + length - 1) as u8;
            i += 1;
        }
        pos = base * 8 + ends[want] as usize + 1;
        done += want;
    }
    (pos - start).try_into().ok()
}

pub(crate) fn run(
    reader: &BitReader<'_>,
    budget: i32,
    output: &mut [u8],
    offset: u8,
) -> Option<u32> {
    attuned!(
        k_run(reader, budget, output, offset),
        [
            _v4x(cfg(avx512)),
            _v4(cfg(avx512)),
            _v3,
            _neon,
            _wasm128,
            _scalar
        ]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::writer::BitWriter;
    use alloc::vec::Vec;

    #[test]
    fn a_terminated_code_longer_than_31_is_retried_by_the_scalar_reader() {
        for start in 0..8 {
            let mut bytes = [0u8; 16];
            for bit in start..start + 32 {
                bytes[bit / 8] |= 128 >> (bit % 8);
            }
            let mut reader = BitReader::new(&bytes);
            reader.bits_used = start as u32;
            assert_eq!(run(&reader, 128 - start as i32, &mut [0; 16], 0), None);
        }
    }

    #[test]
    fn unary_runs_match_known_codes_at_every_bit_offset_and_exact_budget() {
        use archmage::testing::{CompileTimePolicy, for_each_token_permutation};
        let report = for_each_token_permutation(CompileTimePolicy::Fail, |permutation| {
            for n in 0..=129 {
                let codes: Vec<u8> = (0..n).map(|i| ((i * 13 + n) & 31) as u8).collect();
                let budget: u32 = codes.iter().map(|&v| v as u32 + 1).sum();
                for start in 0..8 {
                    let mut bytes = [0xa5; 1024];
                    let mut writer = BitWriter::new(&mut bytes);
                    writer.bits_used = start;
                    let mut run_writer = writer.run_writer();
                    for &code in &codes {
                        run_writer.unary(code);
                    }
                    run_writer.finish();
                    let len = (start + budget).div_ceil(8) as usize;
                    let mut reader = BitReader::new(&bytes[..len]);
                    reader.bits_used = start;
                    for offset in [0, 2, 15] {
                        let mut output = alloc::vec![0xa5;n];
                        assert_eq!(
                            run(&reader, budget as i32, &mut output, offset),
                            Some(budget),
                            "n={n} start={start} {permutation}"
                        );
                        let expected: Vec<u8> = codes.iter().map(|&v| v + offset).collect();
                        assert_eq!(output, expected, "n={n} start={start} {permutation}");
                        if budget != 0 {
                            assert_eq!(run(&reader, budget as i32 - 1, &mut output, offset), None);
                        }
                    }
                }
            }
        });
        std::eprintln!("{report}");
    }
}
