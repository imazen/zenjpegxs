//! Incremental, ordered slice reconstruction into caller-owned row strips.
use super::*;
use core::ops::Range;

/// Decoder for ordered header/slice packets. Output strips may have strided rows.
/// A later packet error invalidates the frame, including previously delivered rows.
/// Line modes retain only a slice and two preceding precincts of coefficients.
/// Whole-frame colour transforms buffer coefficients and deliver rows only on
/// the last packet, matching their frame-wide reconstruction requirement.
pub struct PacketDecoder {
    decoder: Decoder,
    dynamic: HeaderDynamic,
    coeff: Coefficients,
    precincts: Vec<DecPrecinct>,
    state: Reconstruction,
    next: usize,
    consumed: usize,
    failed: bool,
    whole: [Vec<i32>; 4],
    whole_buffers: Option<TransformBuffers>,
}
impl PacketDecoder {
    /// Construct from the header packet, excluding the first slice marker.
    /// Lossless/variable-size packet framing follows the C packet API rejection.
    pub fn new(header: &[u8], config: DecoderConfig) -> Result<Self> {
        let (constant, dynamic) = parse(header)?;
        if dynamic.fq == 0 || dynamic.lcod == 0 {
            return Err(Error::BadParameter);
        }
        let decoder = Decoder::from_header(constant, config)?;
        let whole = decoder.header.cpih != 0 && !decoder.rct_precinct;
        let pi = &decoder.pi;
        let mut coeff = Coefficients::metadata(pi)?;
        coeff.data = zeros(
            coeff
                .stride
                .checked_mul(if whole {
                    pi.precincts_line_num as usize
                } else {
                    pi.precincts_per_slice.min(pi.precincts_line_num) as usize + 2
                })
                .ok_or(Error::OutOfMemory)?,
        )?;
        let mut precincts = Vec::new();
        precincts
            .try_reserve_exact(pi.precincts_col_num as usize + 1)
            .map_err(|_| Error::OutOfMemory)?;
        for _ in 0..=pi.precincts_col_num {
            precincts.push(DecPrecinct::new(pi)?);
        }
        let state = Reconstruction::new(pi, decoder.rct_precinct)?;
        let whole_buffers = if whole {
            Some(TransformBuffers::new(pi, true, false)?)
        } else {
            None
        };
        Ok(Self {
            decoder,
            dynamic,
            coeff,
            precincts,
            state,
            next: 0,
            consumed: header.len(),
            failed: false,
            whole: Default::default(),
            whole_buffers,
        })
    }
    /// Full decoded image geometry.
    pub fn layout(&self) -> ImageLayout {
        self.decoder.layout()
    }
    /// Global row ranges required by the next output strip, one per component.
    /// Empty ranges are returned after the last packet.
    pub fn rows(&self) -> [Range<u32>; 4] {
        let pi = &self.decoder.pi;
        core::array::from_fn(|c| {
            if c >= pi.comps_num as usize || self.next >= pi.slice_num as usize {
                return 0..0;
            }
            if self.whole_buffers.is_some() {
                return if self.next + 1 == pi.slice_num as usize {
                    0..pi.components[c].height
                } else {
                    0..0
                };
            }
            let start = if self.next == 0 {
                0
            } else {
                self.decoder.slice_output_start(c, self.next)
            };
            let end = if self.next + 1 == pi.slice_num as usize {
                pi.components[c].height as usize
            } else {
                self.decoder.slice_output_start(c, self.next + 1)
            };
            start as u32..end as u32
        })
    }
    /// Decode exactly one slice packet into the strip described by `rows()`.
    /// The final packet includes EOC. Returns true only for a complete frame.
    /// Any error poisons this frame; begin another frame with `start_frame`.
    pub fn decode_packet(&mut self, packet: &[u8], output: PlanesMut<'_>) -> Result<bool> {
        if self.failed || self.next >= self.decoder.pi.slice_num as usize {
            return Err(Error::BadParameter);
        }
        let result = self.decode_inner(packet, output);
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn decode_inner(&mut self, packet: &[u8], output: PlanesMut<'_>) -> Result<bool> {
        let pi = &self.decoder.pi;
        let last = self.next + 1 == pi.slice_num as usize;
        let consumed = self
            .consumed
            .checked_add(packet.len())
            .ok_or(Error::InvalidBitstream)?;
        if consumed > self.dynamic.lcod as usize {
            return Err(Error::InvalidBitstream);
        }
        let payload = if last {
            if packet.len() < 2 {
                return Err(Error::BitstreamTooShort);
            }
            if packet[packet.len() - 2..] != header::EOC.to_be_bytes()
                || consumed != self.dynamic.lcod as usize
            {
                return Err(Error::InvalidBitstream);
            }
            &packet[..packet.len() - 2]
        } else {
            packet
        };
        let rows = self.rows();
        if matches!(output, PlanesMut::U8(_)) != (self.decoder.layout.bit_depth <= 8) {
            return Err(Error::BadParameter);
        }
        for (c, range) in rows.iter().enumerate().take(pi.comps_num as usize) {
            output.check(c, pi.components[c].width, range.end - range.start)?;
        }
        let first = self.next * pi.precincts_per_slice as usize;
        let count = (pi.precincts_line_num as usize - first).min(pi.precincts_per_slice as usize);
        let offset = first - self.coeff.first_precinct;
        unpack_slice(
            pi,
            &self.dynamic,
            self.next,
            payload,
            &mut self.coeff.data[offset * self.coeff.stride..(offset + count) * self.coeff.stride],
            self.coeff.stride,
            &self.coeff.offsets,
            &mut self.precincts,
        )?;
        let mut output = Output {
            planes: output,
            first_y: rows.each_ref().map(|r| r.start as usize),
        };
        if let Some(buffers) = &mut self.whole_buffers {
            if last {
                self.decoder.whole_frame(
                    &self.coeff,
                    &self.dynamic,
                    &mut output,
                    buffers,
                    &mut self.whole,
                )?;
            }
        } else {
            self.decoder.slices_range(
                &self.coeff,
                &self.dynamic,
                self.next,
                self.next + 1,
                &mut output,
                &mut self.state,
            )?;
            let next = first + count;
            let retain = next.min(2);
            let start = (next - retain - self.coeff.first_precinct) * self.coeff.stride;
            self.coeff
                .data
                .copy_within(start..start + retain * self.coeff.stride, 0);
            self.coeff.first_precinct = next - retain;
        }
        self.next += 1;
        self.consumed = consumed;
        Ok(last)
    }
    /// Reuse this session for a later header with the same constant configuration.
    pub fn start_frame(&mut self, header: &[u8]) -> Result<()> {
        self.failed = true;
        let (constant, dynamic) = parse(header)?;
        if constant != self.decoder.header {
            return Err(Error::ConfigChange);
        }
        if dynamic.fq == 0 || dynamic.lcod == 0 {
            return Err(Error::BadParameter);
        }
        self.dynamic = dynamic;
        self.next = 0;
        self.consumed = header.len();
        self.coeff.first_precinct = 0;
        self.state.reset();
        self.failed = false;
        Ok(())
    }
}
pub(super) fn parse(bytes: &[u8]) -> Result<(HeaderConst, HeaderDynamic)> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(bytes.len().checked_add(2).ok_or(Error::OutOfMemory)?)
        .map_err(|_| Error::OutOfMemory)?;
    buffer.extend_from_slice(bytes);
    buffer.extend_from_slice(&header::SLH.to_be_bytes());
    let mut constant = HeaderConst::default();
    let mut dynamic = HeaderDynamic::default();
    let mut r = BitReader::new(&buffer);
    header::get_header(&mut r, &mut constant, &mut dynamic)?;
    if r.offset as usize != bytes.len() {
        return Err(Error::InvalidBitstream);
    }
    Ok((constant, dynamic))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_nominal_slice_height_does_not_allocate_nominal_rows() {
        let mut encoder = crate::Encoder::new(crate::EncoderConfig {
            width: 128,
            height: 4,
            bit_depth: 8,
            format: crate::ColourFormat::Rgb,
            bpp_numerator: 8,
            slice_packetization: true,
            threads: 1,
            ..Default::default()
        })
        .unwrap();
        let input = crate::test_input::TestInput::new(encoder.layout(), 19, false);
        let frame = encoder.encode(input.planes()).unwrap();
        let mut header = frame.data[frame.packets[0].clone()].to_vec();
        let pih = header
            .windows(2)
            .position(|p| p == header::PIH.to_be_bytes())
            .unwrap();
        header[pih + 18..pih + 20].copy_from_slice(&u16::MAX.to_be_bytes());
        let decoder = PacketDecoder::new(
            &header,
            DecoderConfig {
                threads: 1,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            decoder.coeff.data.len()
                <= decoder.coeff.stride * (decoder.decoder.pi.precincts_line_num as usize + 2)
        );
    }
}
