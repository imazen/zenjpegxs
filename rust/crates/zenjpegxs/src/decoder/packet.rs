//! Incremental, ordered slice reconstruction into caller-owned row strips.
use super::*;
use core::ops::Range;

/// Decoder for ordered header/slice packets. Output strips may have strided rows.
/// A later packet error invalidates the frame, including previously delivered rows.
/// Line modes retain only a slice and two preceding precincts of coefficients.
/// Whole-frame colour transforms buffer coefficients and deliver rows only on
/// the last packet, matching their frame-wide reconstruction requirement.
pub struct PacketDecoder {
    pub(super) decoder: Decoder,
    dynamic: HeaderDynamic,
    coeff: Coefficients,
    precincts: Vec<DecPrecinct>,
    state: Reconstruction,
    next: usize,
    consumed: usize,
    pub(super) failed: bool,
    whole: [Vec<i32>; 4],
    whole_buffers: Option<TransformBuffers>,
    header_scratch: Vec<u8>,
    workers: crate::execution::Workers,
    packed: Vec<u8>,
    ranges: Vec<(Range<usize>, usize)>,
    unpack: Vec<Vec<DecPrecinct>>,
    transforms: Vec<Reconstruction>,
}
impl PacketDecoder {
    /// Construct from the header packet, excluding the first slice marker.
    /// Lossless/variable-size packet framing follows the C packet API rejection.
    pub fn new(header: &[u8], config: DecoderConfig) -> Result<Self> {
        let mut header_scratch = Vec::new();
        let (_, dynamic) = parse_into(header, &mut header_scratch).at()?;
        if dynamic.fq == 0 || dynamic.lcod == 0 {
            return crate::error::located(Error::BadParameter);
        }
        let decoder = Decoder::new(&header_scratch, config).at()?;
        let whole = decoder.header.cpih != 0 && !decoder.rct_precinct;
        let pi = &decoder.pi;
        let mut coeff = Coefficients::metadata(pi)?;
        let coeff_lines = if whole {
            pi.precincts_line_num as usize
        } else {
            pi.precincts_per_slice.min(pi.precincts_line_num) as usize + 2
        };
        coeff.data = Aligned::zeroed(
            coeff
                .stride
                .checked_mul(coeff_lines)
                .ok_or_else(|| whereat::at!(Error::OutOfMemory))?,
        )?;
        coeff.nz = unpack::zeros(coeff_lines * 4)?;
        coeff.nz.fill(!0);
        let mut precincts = Vec::new();
        precincts
            .try_reserve_exact(pi.precincts_col_num as usize + 1)
            .map_err(|_| whereat::at!(Error::OutOfMemory))?;
        for _ in 0..=pi.precincts_col_num {
            precincts.push(DecPrecinct::new(pi)?);
        }
        let state = Reconstruction::new(pi, decoder.rct_precinct, decoder.output_v210())?;
        let whole_buffers = if whole {
            Some(TransformBuffers::new(pi, true, false, false)?)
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
            header_scratch,
            workers: Default::default(),
            packed: Vec::new(),
            ranges: Vec::new(),
            unpack: Vec::new(),
            transforms: Vec::new(),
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
    pub fn decode_packet_raw(&mut self, packet: &[u8], output: PlanesMut<'_>) -> Result<bool> {
        self.decode_packets_raw(core::slice::from_ref(&packet), output)
            .at()
    }
    /// Decode a single slice packet to the V210 rows described by `rows()`.
    /// The stride counts bytes.
    pub fn decode_packet_v210(
        &mut self,
        packet: &[u8],
        bytes: &mut [u8],
        stride: usize,
    ) -> Result<bool> {
        self.decode_packets_v210(core::slice::from_ref(&packet), bytes, stride)
            .at()
    }
    /// Decode a batch of packets to the V210 rows described by
    /// `rows_for_packets`. The stride counts bytes.
    pub fn decode_packets_v210(
        &mut self,
        packets: &[&[u8]],
        bytes: &mut [u8],
        stride: usize,
    ) -> Result<bool> {
        self.decode_packets_raw(packets, PlanesMut::V210((bytes, stride)))
            .at()
    }
    /// Global output ranges for a bounded batch of consecutive slice packets.
    /// The batch must fit the configured worker budget and remaining slices.
    pub fn rows_for_packets(&self, count: usize) -> Result<[Range<u32>; 4]> {
        let pi = &self.decoder.pi;
        if count == 0
            || count > self.decoder.config.threads.max(1)
            || self
                .next
                .checked_add(count)
                .is_none_or(|n| n > pi.slice_num as usize)
        {
            return crate::error::located(Error::BadParameter);
        }
        let mut rows = self.rows();
        for (c, row) in rows.iter_mut().enumerate().take(pi.comps_num as usize) {
            if self.whole_buffers.is_some() {
                *row = if self.next + count == pi.slice_num as usize {
                    0..pi.components[c].height
                } else {
                    0..0
                };
            } else {
                row.end = if self.next + count == pi.slice_num as usize {
                    pi.components[c].height
                } else {
                    self.decoder.slice_output_start(c, self.next + count) as u32
                };
            }
        }
        Ok(rows)
    }
    /// Decode a bounded batch of consecutive slice packets into a strided strip.
    /// Entropy and reconstruction jobs share the retained worker pool. Call
    /// `rows_for_packets(packets.len())` before providing the output buffers.
    pub fn decode_packets_raw(&mut self, packets: &[&[u8]], output: PlanesMut<'_>) -> Result<bool> {
        if self.failed || self.next >= self.decoder.pi.slice_num as usize {
            return crate::error::located(Error::BadParameter);
        }
        self.rows_for_packets(packets.len()).at()?;
        let result = if packets.len() == 1 {
            self.decode_inner(packets[0], output).at()
        } else {
            self.decode_batch(packets, output).at()
        };
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn decode_batch(&mut self, packets: &[&[u8]], output: PlanesMut<'_>) -> Result<bool> {
        let rows = self.rows_for_packets(packets.len())?;
        let pi = &self.decoder.pi;
        if self.decoder.output_v210() {
            if !matches!(output, PlanesMut::V210(_)) {
                return crate::error::located(Error::BadParameter);
            }
            output.check_v210(pi.width, rows[0].end - rows[0].start)?;
        } else {
            if matches!(output, PlanesMut::U8(_)) != (self.decoder.layout.bit_depth <= 8)
                || matches!(output, PlanesMut::V210(_))
            {
                return crate::error::located(Error::BadParameter);
            }
            for (c, row) in rows.iter().enumerate().take(pi.comps_num as usize) {
                output.check(c, pi.components[c].width, row.end - row.start)?;
            }
        }
        self.packed.clear();
        self.ranges.clear();
        self.ranges
            .try_reserve(packets.len())
            .map_err(|_| whereat::at!(Error::OutOfMemory))?;
        let mut consumed = self.consumed;
        for (i, packet) in packets.iter().enumerate() {
            let slice = self.next + i;
            let last = slice + 1 == pi.slice_num as usize;
            consumed = consumed
                .checked_add(packet.len())
                .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
            if consumed > self.dynamic.lcod as usize {
                return crate::error::located(Error::InvalidBitstream);
            }
            let payload = if last {
                if packet.len() < 2 {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                if packet[packet.len() - 2..] != header::EOC.to_be_bytes()
                    || consumed != self.dynamic.lcod as usize
                {
                    return crate::error::located(Error::InvalidBitstream);
                }
                &packet[..packet.len() - 2]
            } else {
                packet
            };
            let start = self.packed.len();
            self.packed
                .try_reserve(payload.len())
                .map_err(|_| whereat::at!(Error::OutOfMemory))?;
            self.packed.extend_from_slice(payload);
            let count = (pi.precincts_line_num as usize - slice * pi.precincts_per_slice as usize)
                .min(pi.precincts_per_slice as usize);
            self.ranges.push((start..self.packed.len(), count));
        }
        let first = self.next * pi.precincts_per_slice as usize;
        let count = self.ranges.iter().map(|(_, n)| *n).sum::<usize>();
        let offset = first - self.coeff.first_precinct;
        let end = (offset + count)
            .checked_mul(self.coeff.stride)
            .ok_or_else(|| whereat::at!(Error::OutOfMemory))?;
        if self.coeff.data.len() < end {
            self.coeff.data.resize_zeroed(end)?;
        }
        let nz_end = (offset + count) * 4;
        if self.coeff.nz.len() < nz_end {
            let old_len = self.coeff.nz.len();
            self.coeff
                .nz
                .try_reserve(nz_end - old_len)
                .map_err(|_| whereat::at!(Error::OutOfMemory))?;
            self.coeff.nz.resize(nz_end, 0);
            self.coeff.nz[old_len..].fill(!0);
        }
        while self.unpack.len() < packets.len() {
            self.unpack
                .try_reserve(1)
                .map_err(|_| whereat::at!(Error::OutOfMemory))?;
            let mut context = Vec::new();
            context
                .try_reserve_exact(pi.precincts_col_num as usize + 1)
                .map_err(|_| whereat::at!(Error::OutOfMemory))?;
            for _ in 0..=pi.precincts_col_num {
                context.push(DecPrecinct::new(pi)?);
            }
            self.unpack.push(context);
        }
        let threads = self
            .decoder
            .config
            .threads
            .max(1)
            .min(pi.slice_num as usize);
        self.workers.run(threads, Error::InvalidBitstream, || {
            unpack_jobs(
                pi,
                &self.dynamic,
                &self.packed,
                self.next,
                &self.ranges,
                &mut self.coeff.data[offset * self.coeff.stride..end],
                &mut self.coeff.nz[offset * 4..nz_end],
                self.coeff.stride,
                &self.coeff.offsets,
                &mut self.unpack[..packets.len()],
            )
        })?;
        let last = self.next + packets.len() == pi.slice_num as usize;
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
            while self.transforms.len() < packets.len() {
                self.transforms
                    .try_reserve(1)
                    .map_err(|_| whereat::at!(Error::OutOfMemory))?;
                self.transforms.push(Reconstruction::new(
                    pi,
                    self.decoder.rct_precinct,
                    self.decoder.output_v210(),
                )?);
            }
            // Slice workers initialize their boundary state from the retained
            // coefficients. Clear arenas at frame reset, not once per batch.
            #[cfg(feature = "std")]
            self.workers.run(threads, Error::InvalidBitstream, || {
                match &mut output.planes {
                    PlanesMut::U8(planes) => self.decoder.slice_jobs(
                        &self.coeff,
                        &self.dynamic,
                        self.next,
                        self.next + packets.len(),
                        core::mem::take(planes),
                        output.first_y,
                        &mut self.transforms[..packets.len()],
                        byte_output,
                    ),
                    PlanesMut::U16(planes) => self.decoder.slice_jobs(
                        &self.coeff,
                        &self.dynamic,
                        self.next,
                        self.next + packets.len(),
                        core::mem::take(planes),
                        output.first_y,
                        &mut self.transforms[..packets.len()],
                        word_output,
                    ),
                    PlanesMut::V210(plane) => {
                        let mut planes = core::array::from_fn(|_| (&mut [][..], 0));
                        planes[0] = core::mem::take(plane);
                        self.decoder.slice_jobs(
                            &self.coeff,
                            &self.dynamic,
                            self.next,
                            self.next + packets.len(),
                            planes,
                            output.first_y,
                            &mut self.transforms[..packets.len()],
                            v210_output,
                        )
                    }
                }
            })?;
            #[cfg(not(feature = "std"))]
            self.decoder.slices_range(
                &self.coeff,
                &self.dynamic,
                self.next,
                self.next + packets.len(),
                &mut output,
                &mut self.state,
            )?;
            let next = first + count;
            let retain = next.min(2);
            let start = (next - retain - self.coeff.first_precinct) * self.coeff.stride;
            self.coeff
                .data
                .copy_within(start..start + retain * self.coeff.stride, 0);
            let nz_start = (next - retain - self.coeff.first_precinct) * 4;
            self.coeff
                .nz
                .copy_within(nz_start..nz_start + retain * 4, 0);
            self.coeff.first_precinct = next - retain;
        }
        self.next += packets.len();
        self.consumed = consumed;
        Ok(last)
    }
    fn decode_inner(&mut self, packet: &[u8], output: PlanesMut<'_>) -> Result<bool> {
        let pi = &self.decoder.pi;
        let last = self.next + 1 == pi.slice_num as usize;
        let consumed = self
            .consumed
            .checked_add(packet.len())
            .ok_or_else(|| whereat::at!(Error::InvalidBitstream))?;
        if consumed > self.dynamic.lcod as usize {
            return crate::error::located(Error::InvalidBitstream);
        }
        let payload = if last {
            if packet.len() < 2 {
                return crate::error::located(Error::BitstreamTooShort);
            }
            if packet[packet.len() - 2..] != header::EOC.to_be_bytes()
                || consumed != self.dynamic.lcod as usize
            {
                return crate::error::located(Error::InvalidBitstream);
            }
            &packet[..packet.len() - 2]
        } else {
            packet
        };
        let rows = self.rows();
        if self.decoder.output_v210() {
            if !matches!(output, PlanesMut::V210(_)) {
                return crate::error::located(Error::BadParameter);
            }
            output.check_v210(pi.width, rows[0].end - rows[0].start)?;
        } else {
            if matches!(output, PlanesMut::U8(_)) != (self.decoder.layout.bit_depth <= 8)
                || matches!(output, PlanesMut::V210(_))
            {
                return crate::error::located(Error::BadParameter);
            }
            for (c, range) in rows.iter().enumerate().take(pi.comps_num as usize) {
                output.check(c, pi.components[c].width, range.end - range.start)?;
            }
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
            &mut self.coeff.nz[offset * 4..(offset + count) * 4],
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
            let nz_start = (next - retain - self.coeff.first_precinct) * 4;
            self.coeff
                .nz
                .copy_within(nz_start..nz_start + retain * 4, 0);
            self.coeff.first_precinct = next - retain;
        }
        self.next += 1;
        self.consumed = consumed;
        Ok(last)
    }
    /// Reuse this session for a later header with the same constant configuration.
    pub fn start_frame(&mut self, header: &[u8]) -> Result<()> {
        self.failed = true;
        let (constant, dynamic) = parse_into(header, &mut self.header_scratch).at()?;
        if constant != self.decoder.header {
            return crate::error::located(Error::ConfigChange);
        }
        if dynamic.fq == 0 || dynamic.lcod == 0 {
            return crate::error::located(Error::BadParameter);
        }
        self.dynamic = dynamic;
        self.next = 0;
        self.consumed = header.len();
        self.coeff.first_precinct = 0;
        self.coeff.nz.fill(!0);
        self.state.reset();
        for state in &mut self.transforms {
            state.reset();
        }
        self.failed = false;
        Ok(())
    }
}
fn parse_into(bytes: &[u8], buffer: &mut Vec<u8>) -> Result<(HeaderConst, HeaderDynamic)> {
    buffer.clear();
    buffer
        .try_reserve_exact(
            bytes
                .len()
                .checked_add(2)
                .ok_or_else(|| whereat::at!(Error::OutOfMemory))?,
        )
        .map_err(|_| whereat::at!(Error::OutOfMemory))?;
    buffer.extend_from_slice(bytes);
    buffer.extend_from_slice(&header::SLH.to_be_bytes());
    let mut constant = HeaderConst::default();
    let mut dynamic = HeaderDynamic::default();
    let mut r = BitReader::new(buffer);
    header::get_header(&mut r, &mut constant, &mut dynamic)?;
    if r.offset as usize != bytes.len() {
        return crate::error::located(Error::InvalidBitstream);
    }
    Ok((constant, dynamic))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lossless_frame(depth: u8) -> Vec<u8> {
        let mut encoder = crate::EncoderSession::new(crate::EncoderSessionConfig {
            width: 128,
            height: 32,
            bit_depth: depth,
            format: crate::ColourFormat::Yuv444,
            lossless: true,
            threads: 1,
            ..Default::default()
        })
        .unwrap();
        let input = crate::test_input::TestInput::new(encoder.layout(), 23, false);
        encoder.encode(input.planes()).unwrap().data
    }

    fn with_bw(mut frame: Vec<u8>, bw: u8) -> Vec<u8> {
        let pih = frame
            .windows(2)
            .position(|p| p == header::PIH.to_be_bytes())
            .unwrap();
        frame[pih + 23] = bw;
        frame
    }

    fn parse(frame: &[u8]) -> Result<()> {
        let mut constant = HeaderConst::default();
        let mut dynamic = HeaderDynamic::default();
        header::get_header(&mut BitReader::new(frame), &mut constant, &mut dynamic)
    }

    #[test]
    fn lossless_bw_precision_bounds_are_enforced_before_decoding() {
        for depth in [8, 10, 12, 14] {
            let frame = lossless_frame(depth);
            for bw in [depth, 20] {
                let changed = with_bw(frame.clone(), bw);
                assert_eq!(parse(&changed), Ok(()), "depth={depth} bw={bw}");
                assert!(
                    Decoder::new(
                        &changed,
                        DecoderConfig {
                            threads: 1,
                            ..Default::default()
                        },
                    )
                    .is_ok(),
                    "depth={depth} bw={bw}"
                );
                assert_eq!(
                    crate::probe_frame(&changed, true, crate::ProxyMode::Full)
                        .map(|f| f.frame_size),
                    Ok(frame.len() as u32),
                    "depth={depth} bw={bw}"
                );
            }
            for bw in [depth - 1, 21] {
                let changed = with_bw(frame.clone(), bw);
                assert_eq!(
                    parse(&changed),
                    crate::error::located(Error::InvalidBitstream),
                    "depth={depth} bw={bw}"
                );
                assert_eq!(
                    Decoder::new(
                        &changed,
                        DecoderConfig {
                            threads: 1,
                            ..Default::default()
                        },
                    )
                    .err(),
                    Some(whereat::at!(Error::InvalidBitstream)),
                    "depth={depth} bw={bw}"
                );
                assert_eq!(
                    crate::probe_frame(&changed, true, crate::ProxyMode::Full),
                    crate::error::located(Error::InvalidBitstream),
                    "depth={depth} bw={bw}"
                );

                let mut framer = crate::PacketFramer::new(changed.len());
                assert_eq!(
                    framer.feed(&changed),
                    crate::error::located(Error::InvalidBitstream),
                    "depth={depth} bw={bw}"
                );
            }
        }
    }

    #[test]
    fn lossless_bw_validation_requires_mandatory_tables() {
        let frame = with_bw(lossless_frame(8), 21);
        let cdt = frame
            .windows(2)
            .position(|p| p == header::CDT.to_be_bytes())
            .unwrap();
        let mut missing_cdt = frame[..cdt].to_vec();
        missing_cdt.extend_from_slice(&frame[cdt + 10..]);
        assert_eq!(
            parse(&missing_cdt),
            crate::error::located(Error::InvalidBitstream)
        );
    }

    #[test]
    fn oversized_nominal_slice_height_does_not_allocate_nominal_rows() {
        let mut encoder = crate::EncoderSession::new(crate::EncoderSessionConfig {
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
