//! Private C-test transport: collect compressed input before the real frame
//! decoder runs. This is not the product's incremental reconstruction API.
#![forbid(unsafe_code)]

use crate::{Error, header, reader::BitReader};

pub(super) struct PacketInput {
    pub(super) bytes: Vec<u8>,
    expected: usize,
}

impl PacketInput {
    pub(super) fn new(input: &[u8]) -> Result<Self, Error> {
        let mut constant = header::HeaderConst::default();
        let mut dynamic = header::HeaderDynamic::default();
        header::get_header(&mut BitReader::new(input), &mut constant, &mut dynamic)?;
        // The original C packet API rejects lossless variable-size framing.
        if dynamic.fq == 0 {
            return Err(Error::BadParameter);
        }
        Ok(Self {
            bytes: Vec::new(),
            expected: dynamic.lcod as usize,
        })
    }

    pub(super) fn push(&mut self, input: &[u8]) -> Result<(usize, bool), Error> {
        if self.expected == 0 {
            return Err(Error::InvalidBitstream);
        }
        let count = input
            .len()
            .min(self.expected.saturating_sub(self.bytes.len()));
        self.bytes
            .try_reserve(count)
            .map_err(|_| Error::OutOfMemory)?;
        self.bytes.extend_from_slice(&input[..count]);
        Ok((count, self.bytes.len() == self.expected))
    }
}
