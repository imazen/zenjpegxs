//! Resumable demultiplexing of concatenated codestreams into header/slice units.
use super::*;

/// Unit currently held by a [`PacketFramer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PacketKind {
    /// Frame header, before the first SLH marker.
    Header,
    /// One slice, with EOC included for the last slice.
    Slice {
        /// Whether this slice completes the frame.
        last: bool,
    },
}
/// Bounded, pull-driven framing for arbitrarily chunked concatenated codestreams.
/// Feed stops at each ready unit; call `advance` only after consuming its bytes.
/// No later unit is read while the current unit is held.
pub struct PacketFramer {
    bytes: Vec<u8>,
    max: usize,
    ready: Option<PacketKind>,
    decoder: Option<Decoder>,
    slice: usize,
    precinct: usize,
    at: usize,
    end: Option<usize>,
    header: bool,
    frame_bytes: usize,
    expected: usize,
    failed: bool,
    eof: bool,
}
impl PacketFramer {
    /// Set an explicit maximum header or slice packet size in bytes.
    pub fn new(max_packet_bytes: usize) -> Self {
        Self {
            bytes: Vec::new(),
            max: max_packet_bytes,
            ready: None,
            decoder: None,
            slice: 0,
            precinct: 0,
            at: 0,
            end: None,
            header: true,
            frame_bytes: 0,
            expected: 0,
            failed: false,
            eof: false,
        }
    }
    /// The ready unit and its borrowed bytes. Repeated calls apply backpressure.
    pub fn packet(&self) -> Option<(PacketKind, &[u8])> {
        self.ready.map(|k| (k, self.bytes.as_slice()))
    }
    /// Consume input until a packet is ready or input is exhausted.
    /// Returns the exact byte count consumed; retain the remainder for later.
    pub fn feed(&mut self, input: &[u8]) -> Result<usize> {
        if self.failed || self.eof {
            return crate::error::located(Error::BadParameter);
        }
        if self.ready.is_some() {
            return Ok(0);
        }
        let result = self.feed_inner(input).at();
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn take_to(&mut self, target: usize, input: &[u8], used: &mut usize) -> Result<bool> {
        if !self.header
            && self.expected != 0
            && self
                .frame_bytes
                .checked_add(target)
                .is_none_or(|n| n > self.expected)
        {
            return crate::error::located(Error::InvalidBitstream);
        }
        if target > self.max {
            return crate::error::located(Error::BadParameter);
        }
        let take = target
            .saturating_sub(self.bytes.len())
            .min(input.len() - *used);
        self.bytes
            .try_reserve(take)
            .map_err(|_| whereat::at!(Error::OutOfMemory))?;
        self.bytes.extend_from_slice(&input[*used..*used + take]);
        *used += take;
        Ok(self.bytes.len() >= target)
    }
    fn feed_inner(&mut self, input: &[u8]) -> Result<usize> {
        let mut used = 0;
        loop {
            if self.header {
                if self.at == 0 {
                    if !self.take_to(2, input, &mut used)? {
                        return Ok(used);
                    }
                    if self.bytes[..2] != header::SOC.to_be_bytes() {
                        return crate::error::located(Error::InvalidBitstream);
                    }
                    self.at = 2;
                }
                if let Some(end) = self.end {
                    if !self.take_to(end, input, &mut used)? {
                        return Ok(used);
                    }
                    self.at = end;
                    self.end = None;
                }
                if !self.take_to(self.at + 2, input, &mut used)? {
                    return Ok(used);
                }
                if self.bytes[self.at..self.at + 2] == header::SLH.to_be_bytes() {
                    let mut constant = header::HeaderConst::default();
                    let mut dynamic = header::HeaderDynamic::default();
                    let mut reader = BitReader::new(&self.bytes);
                    header::get_header(&mut reader, &mut constant, &mut dynamic)?;
                    if reader.offset as usize != self.at {
                        return crate::error::located(Error::InvalidBitstream);
                    }
                    if self.decoder.as_ref().is_none_or(|d| d.header != constant) {
                        self.decoder = Some(Decoder::from_header(
                            constant,
                            DecoderConfig {
                                threads: 1,
                                ..Default::default()
                            },
                        )?);
                    }
                    self.expected = dynamic.lcod as usize;
                    self.frame_bytes = self.at;
                    self.bytes.truncate(self.at);
                    self.ready = Some(PacketKind::Header);
                    return Ok(used);
                }
                if !self.take_to(self.at + 4, input, &mut used)? {
                    return Ok(used);
                }
                let len =
                    u16::from_be_bytes([self.bytes[self.at + 2], self.bytes[self.at + 3]]) as usize;
                if len < 2 {
                    return crate::error::located(Error::InvalidBitstream);
                }
                self.end = Some(
                    self.at
                        .checked_add(2 + len)
                        .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?,
                );
            } else {
                let pi = &self.decoder.as_ref().unwrap().pi;
                let total = ((pi.precincts_line_num as usize
                    - self.slice * pi.precincts_per_slice as usize)
                    .min(pi.precincts_per_slice as usize))
                    * pi.precincts_col_num as usize;
                let last = self.slice + 1 == pi.slice_num as usize;
                let header_bytes = 5 + (pi.bands_num_exists as usize * 2).div_ceil(8);
                if self.at == 0 {
                    if !self.take_to(6, input, &mut used)? {
                        return Ok(used);
                    }
                    let mut r = BitReader::new(&self.bytes);
                    if header::get_slice_header(&mut r)? as usize != self.slice {
                        return crate::error::located(Error::InvalidBitstream);
                    }
                    self.at = 6;
                }
                if let Some(end) = self.end {
                    if !self.take_to(end, input, &mut used)? {
                        return Ok(used);
                    }
                    self.at = end;
                    self.end = None;
                    self.precinct += 1;
                }
                if self.precinct == total {
                    if last {
                        if !self.take_to(self.at + 2, input, &mut used)? {
                            return Ok(used);
                        }
                        if self.bytes[self.at..] != header::EOC.to_be_bytes() {
                            return crate::error::located(Error::InvalidBitstream);
                        }
                    }
                    if last
                        && self.expected != 0
                        && self.frame_bytes + self.bytes.len() != self.expected
                    {
                        return crate::error::located(Error::InvalidBitstream);
                    }
                    self.ready = Some(PacketKind::Slice { last });
                    return Ok(used);
                }
                if !self.take_to(self.at + header_bytes, input, &mut used)? {
                    return Ok(used);
                }
                let p = &self.bytes[self.at..];
                let len = (p[0] as usize) << 16 | (p[1] as usize) << 8 | p[2] as usize;
                if len > header::PRECINCT_MAX_BYTES as usize {
                    return crate::error::located(Error::InvalidBitstream);
                }
                self.end = Some(
                    self.at
                        .checked_add(header_bytes + len)
                        .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?,
                );
            }
        }
    }
    /// Release the ready unit, allowing input consumption to resume.
    pub fn advance(&mut self) -> Result<()> {
        let kind = self
            .ready
            .take()
            .ok_or_else(|| whereat::at!(Error::BadParameter))?;
        if matches!(kind, PacketKind::Slice { .. }) {
            self.frame_bytes = match self.frame_bytes.checked_add(self.bytes.len()) {
                Some(n) => n,
                None => {
                    self.failed = true;
                    return crate::error::located(Error::InvalidBitstream);
                }
            };
        }
        self.bytes.clear();
        self.at = 0;
        self.end = None;
        self.precinct = 0;
        match kind {
            PacketKind::Header => {
                self.header = false;
                self.bytes.extend_from_slice(&header::SLH.to_be_bytes());
            }
            PacketKind::Slice { last: true } => {
                self.header = true;

                self.slice = 0;
            }
            PacketKind::Slice { last: false } => {
                self.slice += 1;
            }
        }
        Ok(())
    }
    /// Signal end of input, rejecting any unfinished header, slice or frame.
    /// Release a ready packet before calling this method.
    pub fn finish(&mut self) -> Result<()> {
        if self.failed || self.ready.is_some() {
            return crate::error::located(Error::BadParameter);
        }
        if !self.header || !self.bytes.is_empty() {
            self.failed = true;
            return crate::error::located(Error::BitstreamTooShort);
        }
        self.eof = true;
        Ok(())
    }
}
