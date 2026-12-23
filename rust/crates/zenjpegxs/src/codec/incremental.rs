//! Native slice reconstruction for fixed-rate streams. Exact lossless currently
//! uses a complete compressed frame and the native full-frame decoder.
use super::*;
use whereat::At;
use zencodec::Pulse;
use zencodec::decode::{
    BatchMeta, Decode, DecodeDetails, DecodeJob as _, DecodeRowSink, Event, IncrementalDecode,
    Input, InputRequest, MetadataUpdate, Progress, RowMetadata, StepError, StripDimensions,
};
use zencodec::errors::CategorizedError as _;
use zencodec::errors::LimitKind;
type Result<T> = core::result::Result<T, StepError<At<CodecError>>>;
const MAX_PACKET: usize = 64 * 1024 * 1024;
fn native<T>(r: crate::error::Result<T>) -> Result<T> {
    r.map_err(|e| StepError::Codec(native_at_error(e)))
}
fn codec<T>(r: core::result::Result<T, At<CodecError>>) -> Result<T> {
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

// Managed storage covers retained compressed copies. Native reconstruction,
// framing and transient interleave scratch remain outside this allowance.
struct Bytes {
    budget: Option<zencodec::storage::StorageBudget>,
    owned: Option<zencodec::storage::OwnedStorage<u8>>,
    plain: Vec<u8>,
    len: usize,
}
impl Bytes {
    fn new(budget: Option<zencodec::storage::StorageBudget>) -> Self {
        Self {
            budget,
            owned: None,
            plain: Vec::new(),
            len: 0,
        }
    }
    fn append(&mut self, bytes: &[u8]) -> core::result::Result<(), At<CodecError>> {
        let wanted = self.len.checked_add(bytes.len()).ok_or_else(invalid)?;
        if let Some(budget) = &self.budget {
            if self.owned.as_ref().is_none_or(|b| b.len() < wanted) {
                let mut next = budget.bytes(wanted).map_err(|e| {
                    CodecError::from_parts(
                        Some("jpegxs"),
                        ErrorCategory::Resource(ResourceError::Limits(LimitKind::Memory)),
                        Box::new(e),
                    )
                    .start_at()
                })?;
                next.as_mut_slice()[..self.len].copy_from_slice(self);
                self.owned = Some(next);
            }
            self.owned.as_mut().unwrap().as_mut_slice()[self.len..wanted].copy_from_slice(bytes);
        } else {
            self.plain
                .try_reserve_exact(bytes.len())
                .map_err(|_| native_error(crate::Error::OutOfMemory))?;
            self.plain.extend_from_slice(bytes);
        }
        self.len = wanted;
        Ok(())
    }
}
impl core::ops::Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        if let Some(b) = &self.owned {
            &b.as_slice()[..self.len]
        } else {
            &self.plain
        }
    }
}

pub(super) struct Incremental {
    job: super::DecodeJob,
    header: Bytes,
    target: usize,
    stage: u8,
    offset: u64,
    requests: [InputRequest; 1],
    need: bool,
    framer: Option<crate::PacketFramer>,
    decoder: Option<crate::PacketDecoder>,
    info: Option<ImageInfo>,
    desc: Option<PixelFormat>,
    full: Option<Bytes>,
    strip: [Vec<u8>; 4],
    storage: Option<zencodec::storage::StorageBudget>,
    controlled: bool,
    adopted: bool,
    boundary: Option<zencodec::decode::DecodeBoundary>,
    complete: bool,
    details: Option<DecodeDetails>,
}
impl Incremental {
    pub(super) fn new(job: super::DecodeJob) -> Self {
        Self {
            job,
            header: Bytes::new(None),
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
            strip: Default::default(),
            storage: None,
            controlled: false,
            adopted: false,
            boundary: None,
            complete: false,
            details: None,
        }
    }
    pub(super) fn controlled(
        job: super::DecodeJob,
        storage: zencodec::storage::StorageBudget,
    ) -> Self {
        let mut decoder = Self::new(job);
        decoder.header = Bytes::new(Some(storage.clone()));
        decoder.storage = Some(storage);
        decoder.controlled = true;
        decoder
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
        while used < input.bytes.len() || self.header.len() == self.target {
            check(&self.job.control, p)?;
            if self.target > MAX_PACKET {
                return Err(StepError::Codec(invalid()));
            }
            let n = (self.target - self.header.len()).min(input.bytes.len() - used);
            self.charge(n)?;
            codec(self.header.append(&input.bytes[used..used + n]))?;
            used += n;
            self.offset += n as u64;
            if self.header.len() != self.target {
                return self.need(used, input);
            }
            match self.stage {
                0 => {
                    if *self.header != [0xff, 0x10] {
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
                    if self.controlled && !self.adopted {
                        use zencodec::decode::{
                            DecodeBoundary, InterpretationFacts, InterpretationState,
                        };
                        self.boundary = Some(
                            DecodeBoundary::new(InterpretationFacts::new(
                                info.width,
                                info.height,
                                Some(desc.clone()),
                                InterpretationState::Final,
                            ))
                            .map_err(StepError::Control)?,
                        );
                        self.info = Some(info);
                        self.desc = Some(desc);
                        return Ok(Progress::new(
                            used,
                            Event::Metadata(MetadataUpdate::HeaderReady),
                        ));
                    }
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
                    // A packed sink needs the same rows for every component. Sd can
                    // delay different component ranges at slice boundaries.
                    if d.fq == 0
                        || h.sd != 0
                        || desc.layout().sample() == zenpixels::SampleType::U16
                    {
                        let mut bytes = Bytes::new(self.storage.clone());
                        codec(bytes.append(header))?;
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
                    self.header = Bytes::new(self.storage.clone());
                    sink.begin(info.width, info.height, desc.clone())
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
        width: u32,
        height: u32,
        fmt: &PixelFormat,
        meta: &RowMetadata,
        mut fill: impl FnMut(u32, &mut [u8]),
    ) -> Result<()> {
        let mut at = 0;
        let max = sink.max_buffer_rows().get();
        while at < height {
            check(&self.job.control, p)?;
            let rows = max.min(height - at);
            let mut dst = sink
                .provide_buffer_with_metadata(
                    BatchMeta::final_rows(first + at),
                    StripDimensions::new(width, rows),
                    fmt,
                    meta,
                )
                .map_err(StepError::Sink)?;
            if dst.width() != width || dst.height() != rows || dst.format() != fmt {
                return Err(StepError::Codec(invalid()));
            }
            check(&self.job.control, p)?;
            for y in 0..rows {
                fill(at + y, dst.row_mut(y));
            }
            at += rows;
        }
        check(&self.job.control, p)
    }
}
impl Incremental {
    fn step_inner(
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
                    self.desc.clone().unwrap(),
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
        let (first, height) = if let Some(bytes) = &mut self.full {
            codec(bytes.append(packet))?;
            native(f.advance())?;
            if !last {
                return self.need(used, input);
            }
            let decoded = codec(self.job.clone().decoder(Cow::Borrowed(bytes), &[]))?;
            let output = codec(decoded.decode())?;
            let pixels = output.pixels();
            let meta = RowMetadata::from_view(&pixels);
            self.rows(
                sink,
                p,
                0,
                pixels.width(),
                pixels.height(),
                pixels.format(),
                &meta,
                |y, row| {
                    row.copy_from_slice(pixels.row(y));
                },
            )?;
            (0, pixels.height())
        } else {
            let decoder = self.decoder.as_mut().unwrap();
            let layout = decoder.layout();
            let rows = decoder.rows();
            let channels = layout.plane_count as usize;
            let width = layout.width as usize;
            for (plane, rows) in self.strip.iter_mut().zip(&rows[..channels]) {
                let needed = rows
                    .len()
                    .checked_mul(width)
                    .ok_or_else(|| StepError::Codec(invalid()))?;
                plane
                    .try_reserve(needed.saturating_sub(plane.len()))
                    .map_err(|_| StepError::Codec(native_error(crate::Error::OutOfMemory)))?;
                plane.resize(needed, 0);
            }
            let [a, b, c, d] = self.strip.each_mut().map(Vec::as_mut_slice);
            let done = native(decoder.decode_packet_raw(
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
            if height == 0 {
                if last {
                    return Err(StepError::Codec(invalid()));
                }
                return self.need(used, input);
            }
            if rows[..channels].iter().any(|row| *row != rows[0]) {
                return Err(StepError::Codec(invalid()));
            }
            let meta = self.job.config.row_metadata();
            self.rows(
                sink,
                p,
                rows[0].start,
                layout.width,
                height,
                self.desc.as_ref().unwrap(),
                &meta,
                |y, dst| {
                    let start = y as usize * width;
                    for (c, plane) in self.strip[..channels].iter().enumerate() {
                        for (src, pixel) in plane[start..start + width]
                            .iter()
                            .zip(dst.chunks_exact_mut(channels))
                        {
                            pixel[c] = *src;
                        }
                    }
                },
            )?;
            (rows[0].start, height)
        };
        self.complete = last;
        Ok(Progress::new(
            used,
            Event::Rows {
                meta: BatchMeta::final_rows(first),
                rows: height,
            },
        ))
    }
}
impl IncrementalDecode for Incremental {
    type Error = At<CodecError>;
    fn step(
        &mut self,
        input: Input<'_>,
        sink: &mut dyn DecodeRowSink,
        p: Option<&dyn Pulse>,
    ) -> Result<Progress> {
        if self.controlled {
            check(&self.job.control, p)?;
            return Err(StepError::Control(
                zencodec::decode::ControlError::UnhandledBoundary,
            ));
        }
        self.step_inner(input, sink, p)
    }
    fn requested(&self) -> &[InputRequest] {
        if self.need { &self.requests } else { &[] }
    }
    fn info(&self) -> Option<&ImageInfo> {
        self.info.as_ref()
    }
    fn take_details(&mut self) -> Option<DecodeDetails> {
        self.details.take()
    }
}

impl zencodec::decode::ControlledIncrementalDecode for Incremental {
    fn step_controlled(
        &mut self,
        input: Input<'_>,
        sink: &mut dyn DecodeRowSink,
        p: Option<&dyn Pulse>,
    ) -> Result<zencodec::decode::ControlledProgress> {
        check(&self.job.control, p)?;
        if !self.controlled {
            return Err(StepError::Control(
                zencodec::decode::ControlError::NotControlled,
            ));
        }
        if let Some(boundary) = self.boundary.clone() {
            return Ok(zencodec::decode::ControlledProgress::Suspended {
                consumed: 0,
                boundary,
            });
        }
        let progress = self.step_inner(input, sink, p)?;
        Ok(if let Some(boundary) = self.boundary.clone() {
            zencodec::decode::ControlledProgress::Suspended {
                consumed: progress.consumed,
                boundary,
            }
        } else {
            progress.into()
        })
    }
    fn resume(
        &mut self,
        id: zencodec::decode::BoundaryId,
        action: zencodec::decode::BoundaryAction,
        p: Option<&dyn Pulse>,
    ) -> Result<()> {
        check(&self.job.control, p)?;
        let boundary = self.boundary.as_ref().ok_or(StepError::Control(
            zencodec::decode::ControlError::InvalidReply,
        ))?;
        if boundary.id() != id || !action.permits(boundary.facts()) {
            return Err(StepError::Control(
                zencodec::decode::ControlError::InvalidReply,
            ));
        }
        self.adopted = true;
        self.boundary = None;
        Ok(())
    }
}
