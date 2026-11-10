//! Native slice reconstruction for fixed-rate streams. Exact lossless currently
//! uses a complete compressed frame and the native full-frame decoder.
use super::*;
use zencodec::Pulse;
use zencodec::decode::{
    BatchMeta, Decode, DecodeDetails, DecodeJob as _, DecodeRowSink, Event, IncrementalDecode,
    Input, InputRequest, MetadataUpdate, Progress, StepError,
};
type Result<T> = core::result::Result<T, StepError<CodecError>>;
const MAX_PACKET: usize = 64 * 1024 * 1024;
fn native<T>(r: core::result::Result<T, crate::Error>) -> Result<T> {
    r.map_err(|e| StepError::Codec(native_error(e)))
}
fn codec<T>(r: core::result::Result<T, CodecError>) -> Result<T> {
    r.map_err(|e| match e.category() {
        ErrorCategory::Stopped(s) => StepError::Cancelled(s),
        _ => StepError::Codec(e),
    })
}
fn check(c: &Control, p: Option<&dyn Pulse>) -> Result<()> {
    codec(c.check())?;
    if let Some(p) = p {
        p.check()?;
    }
    Ok(())
}

pub(super) struct Incremental {
    job: super::DecodeJob,
    header: Vec<u8>,
    target: usize,
    stage: u8,
    offset: u64,
    requests: [InputRequest; 1],
    need: bool,
    framer: Option<crate::PacketFramer>,
    decoder: Option<crate::PacketDecoder>,
    info: Option<ImageInfo>,
    desc: Option<PixelDescriptor>,
    full: Option<Vec<u8>>,
    complete: bool,
    details: Option<DecodeDetails>,
}
impl Incremental {
    pub(super) fn new(job: super::DecodeJob) -> Self {
        Self {
            job,
            header: Vec::new(),
            target: 2,
            stage: 0,
            offset: 0,
            requests: [InputRequest::at_least(0, 1)],
            need: false,
            framer: None,
            decoder: None,
            info: None,
            desc: None,
            full: None,
            complete: false,
            details: None,
        }
    }
    fn need(&mut self, used: usize, input: Input<'_>) -> Result<Progress> {
        if input.total_len.is_some_and(|n| n <= self.offset) {
            return Err(StepError::Codec(native_error(
                crate::Error::BitstreamTooShort,
            )));
        }
        self.requests = [InputRequest::at_least(self.offset, 1)];
        self.need = true;
        Ok(Progress::need(used))
    }
    fn charge(&self, bytes: usize) -> Result<()> {
        codec(
            self.job
                .control
                .limits
                .check_input_size(
                    self.offset
                        .checked_add(bytes as u64)
                        .ok_or_else(|| StepError::Codec(invalid()))?,
                )
                .map_err(limit),
        )
    }
    fn header(
        &mut self,
        input: Input<'_>,
        sink: &mut dyn DecodeRowSink,
        p: Option<&dyn Pulse>,
    ) -> Result<Progress> {
        let mut used = 0;
        while used < input.bytes.len() {
            check(&self.job.control, p)?;
            if self.target > MAX_PACKET {
                return Err(StepError::Codec(invalid()));
            }
            let n = (self.target - self.header.len()).min(input.bytes.len() - used);
            self.charge(n)?;
            self.header
                .try_reserve(n)
                .map_err(|_| StepError::Codec(native_error(crate::Error::OutOfMemory)))?;
            self.header.extend_from_slice(&input.bytes[used..used + n]);
            used += n;
            self.offset += n as u64;
            if self.header.len() != self.target {
                return self.need(used, input);
            }
            match self.stage {
                0 => {
                    if self.header != [0xff, 0x10] {
                        return Err(StepError::Codec(native_error(
                            crate::Error::InvalidBitstream,
                        )));
                    }
                    self.stage = 1;
                    self.target += 2;
                }
                1 => {
                    if self.header[self.target - 2..] == [0xff, 0x20] {
                        self.stage = 4;
                        self.target += 4;
                        continue;
                    }
                    self.stage = 2;
                    self.target += 2;
                }
                2 => {
                    let len = u16::from_be_bytes([
                        self.header[self.target - 2],
                        self.header[self.target - 1],
                    ]) as usize;
                    if len < 2 {
                        return Err(StepError::Codec(native_error(
                            crate::Error::InvalidBitstream,
                        )));
                    }
                    self.target += len - 2;
                    self.stage = 3;
                }
                4 => {
                    // Geometry/limit admission precedes the framer's native allocation.
                    let (info, desc) = codec(self.job.admission(&self.header))?;
                    let mut h = crate::header::HeaderConst::default();
                    let mut d = crate::header::HeaderDynamic::default();
                    native(crate::header::get_header(
                        &mut crate::reader::BitReader::new(&self.header),
                        &mut h,
                        &mut d,
                    ))?;
                    let mut f = crate::PacketFramer::new(MAX_PACKET);
                    let taken = native(f.feed(&self.header))?;
                    let (_, header) = f.packet().ok_or_else(|| StepError::Codec(invalid()))?;
                    if d.fq == 0 {
                        let mut bytes = Vec::new();
                        bytes.try_reserve(header.len()).map_err(|_| {
                            StepError::Codec(native_error(crate::Error::OutOfMemory))
                        })?;
                        bytes.extend_from_slice(header);
                        self.full = Some(bytes);
                    } else {
                        let mut config = self.job.config.native;
                        if !self.job.control.limits.threading.is_parallel() {
                            config.threads = 1;
                        }
                        self.decoder = Some(native(crate::PacketDecoder::new(header, config))?);
                    }
                    native(f.advance())?;
                    native(f.feed(&self.header[taken..]))?;
                    self.framer = Some(f);
                    self.header = Vec::new();
                    sink.begin(info.width, info.height, desc)
                        .map_err(StepError::Sink)?;
                    check(&self.job.control, p)?;
                    self.info = Some(info);
                    self.desc = Some(desc);
                    return Ok(Progress::new(
                        used,
                        Event::Metadata(MetadataUpdate::HeaderReady),
                    ));
                }
                _ => {
                    self.target += 2;
                    self.stage = 1;
                }
            }
        }
        self.need(used, input)
    }
    fn rows(
        &self,
        sink: &mut dyn DecodeRowSink,
        p: Option<&dyn Pulse>,
        first: u32,
        pixels: PixelSlice<'_>,
    ) -> Result<()> {
        let mut at = 0;
        let max = sink.max_buffer_rows().get();
        while at < pixels.rows() {
            check(&self.job.control, p)?;
            let rows = max.min(pixels.rows() - at);
            let mut dst = sink
                .provide_next_buffer(first + at, rows, pixels.width(), pixels.descriptor())
                .map_err(StepError::Sink)?;
            if dst.width() != pixels.width()
                || dst.rows() != rows
                || dst.descriptor() != pixels.descriptor()
            {
                return Err(StepError::Codec(invalid()));
            }
            check(&self.job.control, p)?;
            for y in 0..rows {
                dst.row_mut(y).copy_from_slice(pixels.row(at + y));
            }
            at += rows;
        }
        check(&self.job.control, p)
    }
}
impl IncrementalDecode for Incremental {
    type Error = CodecError;
    fn step(
        &mut self,
        input: Input<'_>,
        sink: &mut dyn DecodeRowSink,
        p: Option<&dyn Pulse>,
    ) -> Result<Progress> {
        check(&self.job.control, p)?;
        self.need = false;
        if self.complete {
            // Done describes exactly one codestream, matching the one-shot route.
            if input.total_len.is_some_and(|n| n != self.offset) {
                return Err(StepError::Codec(native_error(
                    crate::Error::InvalidBitstream,
                )));
            }
            sink.finish().map_err(StepError::Sink)?;
            check(&self.job.control, p)?;
            let i = self
                .info
                .as_ref()
                .ok_or_else(|| StepError::Codec(invalid()))?;
            self.details = Some(DecodeDetails::new(i.clone()));
            return Ok(Progress::new(
                0,
                Event::Done(OutputInfo::full_decode(
                    i.width,
                    i.height,
                    self.desc.unwrap(),
                )),
            ));
        }
        if input.offset != self.offset {
            self.requests = [InputRequest::at_least(self.offset, 1)];
            self.need = true;
            return Ok(Progress::need(0));
        }
        if self.framer.is_none() {
            return self.header(input, sink, p);
        }
        self.charge(input.bytes.len())?;
        let f = self.framer.as_mut().unwrap();
        let used = native(f.feed(input.bytes))?;
        self.offset += used as u64;
        let Some((crate::PacketKind::Slice { last }, packet)) = f.packet() else {
            return self.need(used, input);
        };
        let (first, pixels) = if let Some(bytes) = &mut self.full {
            bytes
                .try_reserve(packet.len())
                .map_err(|_| StepError::Codec(native_error(crate::Error::OutOfMemory)))?;
            bytes.extend_from_slice(packet);
            native(f.advance())?;
            if !last {
                return self.need(used, input);
            }
            let decoded = codec(self.job.clone().decoder(Cow::Borrowed(bytes), &[]))?;
            let output = codec(decoded.decode())?;
            (0, output.into_buffer())
        } else {
            let decoder = self.decoder.as_mut().unwrap();
            let layout = decoder.layout();
            let rows = decoder.rows();
            let mut v: [Vec<u8>; 4] = core::array::from_fn(|_| Vec::new());
            for c in 0..layout.plane_count as usize {
                v[c] = codec(zeroes(
                    (rows[c].len())
                        .checked_mul(layout.planes[c].width as usize)
                        .ok_or_else(|| StepError::Codec(invalid()))?,
                ))?;
            }
            let [a, b, c, d] = v.each_mut().map(Vec::as_mut_slice);
            let done = native(decoder.decode_packet(
                packet,
                crate::PlanesMut::U8([
                    (a, layout.width as usize),
                    (b, layout.width as usize),
                    (c, layout.width as usize),
                    (d, layout.width as usize),
                ]),
            ))?;
            if done != last {
                return Err(StepError::Codec(invalid()));
            }
            native(f.advance())?;
            let height = rows[0].len() as u32;
            let channels = layout.plane_count as usize;
            let n = (height as usize)
                .checked_mul(layout.width as usize)
                .and_then(|v| v.checked_mul(channels))
                .ok_or_else(|| StepError::Codec(invalid()))?;
            let mut packed = codec(zeroes(n))?;
            for y in 0..height as usize {
                check(&self.job.control, p)?;
                for x in 0..layout.width as usize {
                    let at = y * layout.width as usize + x;
                    for c in 0..channels {
                        packed[at * channels + c] = v[c][at];
                    }
                }
            }
            if height == 0 {
                if last {
                    return Err(StepError::Codec(invalid()));
                }
                return self.need(used, input);
            }
            let pixels = PixelBuffer::from_vec(packed, layout.width, height, self.desc.unwrap())
                .map_err(|_| StepError::Codec(invalid()))?;
            (rows[0].start, pixels)
        };
        self.rows(sink, p, first, pixels.as_slice())?;
        self.complete = last;
        Ok(Progress::new(
            used,
            Event::Rows {
                meta: BatchMeta::final_rows(first),
                rows: pixels.height(),
            },
        ))
    }
    fn requested(&self) -> &[InputRequest] {
        if self.need { &self.requests } else { &[] }
    }
    fn info(&self) -> Option<&ImageInfo> {
        self.info.as_ref()
    }
    fn output_descriptor(&self) -> Option<PixelDescriptor> {
        self.desc
    }
    fn take_details(&mut self) -> Option<DecodeDetails> {
        self.details.take()
    }
}
