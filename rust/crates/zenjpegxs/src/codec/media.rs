//! One-frame queues, no temporal lookahead, exact packet timestamps. Sessions
//! operate on complete frames/packets; slice-local progressive I/O remains the
//! native packet API. Errors are terminal; decoder reset starts a fresh operation.
use crate::{ColourFormat, ImageLayout};
use alloc::{sync::Arc, vec::Vec};
use whereat::At;
use zencodec::time::TimeBase;
use zencodec::{CodecError, Pulse, ResourceLimits};
use zencodec_media::{
    frame::{Frame, FrameInterpretation, FrameTiming, OwnedPlanes, Presentation},
    limits::MediaLimits,
    packet::{Packet, RandomAccess},
    session::{
        CodecConfig, ProtocolViolation, Receive, SendStatus, SessionError, UnsupportedMedia,
        VideoStreamInfo,
    },
    track::{CodecId, CodecTag, VideoTrackInfo},
};
use zenpixels::{
    AlphaMode, ChromaSubsampling, Cicp, ColorSpace, PlaneBuf, PlaneRole, Primaries, SampleType,
    SignalRange, Transfer,
    sample::{CodePlane, SampleEncoding},
};
type Result<T> = core::result::Result<T, SessionError<At<CodecError>>>;
fn bad() -> SessionError<At<CodecError>> {
    SessionError::Codec(super::invalid())
}
fn unsupported() -> SessionError<At<CodecError>> {
    SessionError::Unsupported(UnsupportedMedia::PixelFormat)
}
fn check(p: Option<&dyn Pulse>) -> Result<()> {
    if let Some(p) = p {
        p.check()?;
    }
    Ok(())
}
fn native<T>(r: crate::error::Result<T>) -> Result<T> {
    r.map_err(|e| SessionError::Codec(super::native_at_error(e)))
}
fn format(i: &FrameInterpretation) -> Result<ColourFormat> {
    let roles: Vec<_> = i.layout.planes().iter().map(|p| p.role()).collect();
    use ChromaSubsampling as S;
    use PlaneRole::*;
    Ok(match (roles.as_slice(), i.layout.subsampling()) {
        ([R, G, B], S::Yuv444) => ColourFormat::Rgb,
        ([R, G, B, Alpha], S::Yuv444) => ColourFormat::Rgba,
        ([Y, Cb, Cr], S::Yuv444) => ColourFormat::Yuv444,
        ([Y, Cb, Cr, Alpha], S::Yuv444) => ColourFormat::FourComponents,
        ([Y, Cb, Cr], S::Yuv422) => ColourFormat::Yuv422,
        ([Y, Cb, Cr, Alpha], S::Yuv422) => ColourFormat::Yuv422Alpha,
        ([Y, Cb, Cr], S::Yuv420) => ColourFormat::Yuv420,
        _ => return Err(unsupported()),
    })
}
fn admit(i: &FrameInterpretation, l: ResourceLimits) -> Result<SampleEncoding> {
    let g = i.geometry;
    if g != zencodec_media::frame::FrameGeometry::full(g.coded_width, g.coded_height) {
        return Err(unsupported());
    }
    super::Control {
        pulse: None,
        limits: l,
    }
    .dimensions(g.coded_width, g.coded_height)
    .map_err(SessionError::Codec)?;
    let e = i.uniform_code_encoding().ok_or_else(unsupported)?;
    if !matches!(e.storage(), SampleType::U8 | SampleType::U16)
        || !(8..=14).contains(&e.code_bits())
        || (e.storage() == SampleType::U8) != (e.code_bits() == 8)
    {
        return Err(unsupported());
    }
    format(i)?;
    video_color(i, e.code_bits())?;
    Ok(e)
}

fn video_color(i: &FrameInterpretation, depth: u8) -> Result<Option<Cicp>> {
    let color = i.color.resolved.or(i.color.container);
    let yuv = i
        .layout
        .planes()
        .iter()
        .any(|plane| plane.role().is_chroma());
    let active = i.color_space.as_ref().and_then(ColorSpace::to_cicp_lossy);
    if i.color
        .resolved
        .zip(i.color.container)
        .is_some_and(|(a, b)| a != b)
        || i.color_space
            .as_ref()
            .is_some_and(|space| space.is_hdr() && (depth < 10 || (yuv && color.is_none())))
        || color.is_some_and(|c| {
            let matrix = c.matrix_coefficients;
            (yuv && matrix == 0)
                || (!yuv && !matches!(matrix, 0 | 2))
                || (matches!(c.transfer_characteristics, 16 | 18) && depth < 10)
                || active.is_some_and(|p| {
                    (c.color_primaries != 2 && c.color_primaries != p.color_primaries)
                        || (c.transfer_characteristics != 2
                            && c.transfer_characteristics != p.transfer_characteristics)
                        || c.full_range != p.full_range
                })
        })
    {
        return Err(unsupported());
    }
    Ok(color.or_else(|| {
        i.color_space
            .as_ref()
            .filter(|_| !yuv)
            .and_then(|space| space.project_cicp().ok())
    }))
}

fn color_space(cicp: Cicp, alpha: AlphaMode) -> ColorSpace {
    ColorSpace::rgb(
        Primaries::from_cicp(cicp.color_primaries).unwrap_or(Primaries::Unknown),
        Transfer::from_cicp(cicp.transfer_characteristics).unwrap_or(Transfer::Unknown),
        if cicp.full_range {
            SignalRange::Full
        } else {
            SignalRange::Narrow
        },
        alpha,
        None,
    )
}
fn agree(l: ImageLayout, i: &FrameInterpretation) -> Result<()> {
    let expected = format(i)?;
    // With Cpih=0, component interpretation is supplied by the application.
    let compatible = l.format == expected
        || matches!(
            (l.format, expected),
            (ColourFormat::Yuv444, ColourFormat::Rgb)
                | (ColourFormat::FourComponents, ColourFormat::Rgba)
        );
    let e = i.uniform_code_encoding().ok_or_else(unsupported)?;
    if !compatible
        || l.width != i.geometry.coded_width
        || l.height != i.geometry.coded_height
        || l.bit_depth != e.code_bits()
    {
        return Err(SessionError::Unsupported(UnsupportedMedia::ConfigChange));
    }
    Ok(())
}
fn clock(pts: Option<zencodec::time::Timestamp>, base: TimeBase) -> Result<()> {
    if let Some(pts) = pts
        && pts.base() != base
    {
        return Err(SessionError::Protocol(ProtocolViolation::ClockMismatch));
    }
    Ok(())
}

/// Complete-frame JPEG XS video encoder. Owns at most one pending packet.
/// `interpretation` fixes roles, color, geometry and precision for this epoch.
pub struct VideoEncoder {
    encoder: crate::Encoder,
    interpretation: Arc<FrameInterpretation>,
    config: CodecConfig,
    limits: MediaLimits,
    resources: ResourceLimits,
    pending: Option<Packet>,
    ended: bool,
    ordinal: u64,
    lossless: bool,
    failed: bool,
}
impl VideoEncoder {
    /// Prepare an epoch; the supplied interpretation is checked on every frame.
    pub fn new(
        settings: crate::EncoderConfig,
        interpretation: Arc<FrameInterpretation>,
        time_base: TimeBase,
        resources: ResourceLimits,
        limits: MediaLimits,
    ) -> Result<Self> {
        let code = admit(&interpretation, resources)?;
        if limits.max_queued_packets == 0 {
            return Err(bad());
        }
        let g = interpretation.geometry;
        let mut video = VideoTrackInfo::new(g.coded_width, g.coded_height);
        if let Some(color) = video_color(&interpretation, code.code_bits())? {
            video = video.with_color(color);
        }
        let mut config = CodecConfig::new(CodecId::Other(CodecTag::new("jxsm")), time_base);
        config.video = Some(video);
        config.epoch = interpretation.config_epoch;
        let lossless = settings.is_lossless();
        let settings = if resources.threading.is_parallel() {
            settings
        } else {
            settings.with_threads(1)
        };
        Ok(Self {
            encoder: native(settings.job().encoder())?,
            interpretation,
            config,
            limits,
            resources,
            pending: None,
            ended: false,
            ordinal: 0,
            lossless,
            failed: false,
        })
    }
}
impl VideoEncoder {
    fn send_inner(&mut self, frame: &Frame, pulse: Option<&dyn Pulse>) -> Result<SendStatus> {
        check(pulse)?;
        if self.ended {
            return Err(SessionError::Protocol(ProtocolViolation::SendAfterEnd));
        }
        if frame.interpretation() != &self.interpretation {
            return Err(SessionError::Unsupported(UnsupportedMedia::ConfigChange));
        }
        clock(frame.timing().pts, self.config.time_base)?;
        if self.pending.is_some() {
            return Ok(SendStatus::ReceivePending);
        }
        let encoding = admit(frame.interpretation(), self.resources)?;
        let mapped = frame.map().map_err(|_| unsupported())?;
        let g = self.interpretation.geometry;
        let fmt = format(&self.interpretation)?;
        let count = self.interpretation.layout.planes().len();
        let mut frame_out = crate::EncodedFrame::default();
        if encoding.storage() == SampleType::U8 {
            let planes: Vec<_> = (0..count)
                .map(|c| mapped.plane(c).ok_or_else(unsupported))
                .collect::<Result<_>>()?;
            self.interpretation
                .layout
                .validate_views(&planes, g.coded_width, g.coded_height)
                .map_err(|_| unsupported())?;
            let mut refs = [(&[][..], 0); 4];
            for c in 0..count {
                let (samples, stride) = planes[c]
                    .as_strided_samples::<u8>()
                    .map_err(|_| unsupported())?
                    .ok_or_else(unsupported)?;
                refs[c] = (samples, stride);
            }
            let image = native(crate::ImageRef::from_u8(
                g.coded_width,
                g.coded_height,
                fmt,
                refs,
            ))?;
            native(self.encoder.encode_into(image, &mut frame_out))?;
        } else {
            // Normalize explicit code placement; padding bits are not samples.
            let mut storage: [Vec<u16>; 4] = core::array::from_fn(|_| Vec::new());
            for c in 0..count {
                let p = mapped.plane(c).ok_or_else(unsupported)?;
                let code = CodePlane::from_plane_view(p, 0, encoding).map_err(|_| unsupported())?;
                let (w, h) = self
                    .interpretation
                    .layout
                    .plane_dimensions(c, g.coded_width, g.coded_height)
                    .ok_or_else(unsupported)?;
                storage[c]
                    .try_reserve_exact(w as usize * h as usize)
                    .map_err(|_| {
                        SessionError::Codec(super::native_error(crate::Error::OutOfMemory))
                    })?;
                for y in 0..h as usize {
                    check(pulse)?;
                    for x in 0..w as usize {
                        storage[c].push(code.code(x, y).ok_or_else(unsupported)?);
                    }
                }
            }
            let refs = core::array::from_fn(|c| {
                (
                    storage[c].as_slice(),
                    self.interpretation
                        .layout
                        .plane_dimensions(c, g.coded_width, g.coded_height)
                        .map_or(0, |v| v.0 as usize),
                )
            });
            let image = native(crate::ImageRef::from_u16(
                g.coded_width,
                g.coded_height,
                encoding.code_bits(),
                fmt,
                refs,
            ))?;
            native(self.encoder.encode_into(image, &mut frame_out))?;
        }
        check(pulse)?;
        self.resources
            .check_output_size(frame_out.data.len() as u64)
            .map_err(|e| SessionError::Codec(super::limit(e)))?;
        self.limits
            .check_packet_bytes(frame_out.data.len() as u64)
            .map_err(SessionError::Limit)?;
        let mut packet = Packet::from_vec(frame_out.data)
            .map_err(|_| bad())?
            .with_config_epoch(self.config.epoch)
            .with_ordinal(self.ordinal)
            .with_random_access(RandomAccess::Yes);
        if let Some(pts) = frame.timing().pts {
            packet = packet.with_pts(pts).with_dts(pts);
        }
        if let Some(d) = frame.timing().duration_ticks {
            packet = packet.with_duration_ticks(d);
        }
        self.ordinal = self.ordinal.checked_add(1).ok_or_else(bad)?;
        self.pending = Some(packet);
        Ok(SendStatus::Accepted)
    }
    fn receive_inner(&mut self, pulse: Option<&dyn Pulse>) -> Result<Receive<Packet>> {
        check(pulse)?;
        Ok(match self.pending.take() {
            Some(p) => Receive::Ready(p),
            None if self.ended => Receive::EndOfStream,
            None => Receive::NeedInput,
        })
    }
    fn end_input_inner(&mut self, pulse: Option<&dyn Pulse>) -> Result<()> {
        check(pulse)?;
        self.ended = true;
        Ok(())
    }
    fn output_config_inner(&self) -> Option<&CodecConfig> {
        Some(&self.config)
    }
    fn output_fidelity_inner(&self) -> Option<zencodec::encode::Fidelity> {
        if self.lossless {
            Some(zencodec::encode::Fidelity::Lossless)
        } else {
            None
        }
    }
}

/// Complete-frame decoder with one pending output. Interpretation comes from
/// the application/container and must agree with every codestream's geometry.
pub struct VideoDecoder {
    native: crate::DecoderConfig,
    decoder: Option<crate::Decoder>,
    interpretation: Arc<FrameInterpretation>,
    source_interpretation: Arc<FrameInterpretation>,
    config: Option<CodecConfig>,
    stream: Option<VideoStreamInfo>,
    resources: ResourceLimits,
    limits: MediaLimits,
    pending: Option<Frame>,
    ended: bool,
    failed: bool,
}
impl VideoDecoder {
    /// Set externally established interpretation and allocation/queue controls.
    pub fn new(
        mut native: crate::DecoderConfig,
        interpretation: Arc<FrameInterpretation>,
        resources: ResourceLimits,
        limits: MediaLimits,
    ) -> Result<Self> {
        admit(&interpretation, resources)?;
        if native.proxy != crate::ProxyMode::Full
            || interpretation.color.bitstream.is_some()
            || limits.max_queued_frames == 0
        {
            return Err(unsupported());
        }
        native.msb_aligned = false;
        if !resources.threading.is_parallel() {
            native.threads = 1;
        }
        Ok(Self {
            native,
            decoder: None,
            source_interpretation: Arc::clone(&interpretation),
            interpretation,
            config: None,
            stream: None,
            resources,
            limits,
            pending: None,
            ended: false,
            failed: false,
        })
    }
}
impl VideoDecoder {
    fn configure_inner(&mut self, config: &CodecConfig, pulse: Option<&dyn Pulse>) -> Result<()> {
        check(pulse)?;
        if !matches!(&config.codec,CodecId::Other(tag) if tag.as_str()=="jxsm" || tag.as_str()=="jpegxs")
        {
            return Err(SessionError::Unsupported(UnsupportedMedia::Codec));
        }
        if config.private.as_ref().is_some_and(|p| !p.is_empty()) {
            return Err(SessionError::Unsupported(UnsupportedMedia::ConfigChange));
        }
        let mut i = (*self.source_interpretation).clone();
        i.config_epoch = config.epoch;
        if let Some(ref video) = config.video {
            if video.coded_width != i.geometry.coded_width
                || video.coded_height != i.geometry.coded_height
                || video
                    .display
                    .is_some_and(|d| d != (video.coded_width, video.coded_height))
            {
                return Err(SessionError::Unsupported(UnsupportedMedia::ConfigChange));
            }
            if let Some(container) = video.color {
                if i.color.container.is_some_and(|c| c != container)
                    || i.color.resolved.is_some_and(|c| c != container)
                {
                    return Err(SessionError::Unsupported(UnsupportedMedia::ConfigChange));
                }
                i.color.container = Some(container);
                i.color.resolved = Some(container);
            }
        }
        let encoding = admit(&i, self.resources)?;
        if let Some(cicp) = video_color(&i, encoding.code_bits())? {
            i.color.resolved = Some(cicp);
            if i.color_space.is_none() {
                i.color_space = Some(color_space(cicp, i.alpha_mode.unwrap_or(AlphaMode::None)));
            }
        }
        self.decoder = None;
        self.pending = None;
        self.ended = false;
        self.interpretation = Arc::new(i);
        let mut stream = VideoStreamInfo::new(self.interpretation.clone());
        stream.reorder_depth = Some(0);
        self.stream = Some(stream);
        self.config = Some(config.clone());
        Ok(())
    }
    fn send_inner(&mut self, packet: &mut Packet, pulse: Option<&dyn Pulse>) -> Result<SendStatus> {
        check(pulse)?;
        if self.ended {
            return Err(SessionError::Protocol(ProtocolViolation::SendAfterEnd));
        }
        let config = self
            .config
            .as_ref()
            .ok_or(SessionError::Protocol(ProtocolViolation::NotConfigured))?;
        if packet.is_taken() {
            return Err(SessionError::Protocol(ProtocolViolation::EmptyPacket));
        }
        if packet.config_epoch() != config.epoch {
            return Err(SessionError::Protocol(ProtocolViolation::EpochMismatch));
        }
        clock(packet.pts(), config.time_base)?;
        clock(packet.dts(), config.time_base)?;
        if self.pending.is_some() {
            return Ok(SendStatus::ReceivePending);
        }
        self.limits
            .check_packet_bytes(packet.len() as u64)
            .map_err(SessionError::Limit)?;
        self.resources
            .check_input_size(packet.len() as u64)
            .map_err(|e| SessionError::Codec(super::limit(e)))?;
        let probed = native(crate::probe_frame(packet.bytes(), true, self.native.proxy))?;
        agree(probed.layout.ok_or_else(unsupported)?, &self.interpretation)?;
        if self.decoder.is_none() {
            self.decoder = Some(native(crate::Decoder::new(packet.bytes(), self.native))?);
        }
        let decoder = self.decoder.as_mut().ok_or_else(bad)?;
        let layout = decoder.layout();
        agree(layout, &self.interpretation)?;
        let encoding = admit(&self.interpretation, self.resources)?;
        if (0..layout.plane_count as usize)
            .any(|c| decoder.component_bit_depth(c) != Some(encoding.code_bits()))
        {
            return Err(unsupported());
        }
        let mut planes = Vec::new();
        planes
            .try_reserve_exact(layout.plane_count as usize)
            .map_err(|_| bad())?;
        if encoding.storage() == SampleType::U8 {
            let mut v: [Vec<u8>; 4] = core::array::from_fn(|_| Vec::new());
            for c in 0..layout.plane_count as usize {
                let p = layout.planes[c];
                v[c] = super::zeroes(p.width as usize * p.height as usize)
                    .map_err(SessionError::Codec)?;
            }
            let mut it = v.iter_mut();
            let a = it.next().unwrap();
            let b = it.next().unwrap();
            let c = it.next().unwrap();
            let d = it.next().unwrap();
            let out = native(decoder.decode(
                packet.bytes(),
                crate::PlanesMut::U8([
                    (a, layout.planes[0].width as usize),
                    (b, layout.planes[1].width as usize),
                    (c, layout.planes[2].width as usize),
                    (d, layout.planes[3].width as usize),
                ]),
            ))?;
            if out.bytes_consumed != packet.len() {
                return Err(bad());
            }
            for (c, v) in v.into_iter().enumerate().take(layout.plane_count as usize) {
                let p = layout.planes[c];
                let plane_fmt = self.interpretation.layout.planes()[c];
                planes.push(
                    PlaneBuf::from_samples(v, p.width, p.height, plane_fmt).map_err(|_| bad())?,
                );
            }
        } else {
            let mut v: [Vec<u16>; 4] = core::array::from_fn(|_| Vec::new());
            for c in 0..layout.plane_count as usize {
                let p = layout.planes[c];
                let n = p.width as usize * p.height as usize;
                v[c].try_reserve_exact(n).map_err(|_| {
                    SessionError::Codec(super::native_error(crate::Error::OutOfMemory))
                })?;
                v[c].resize(n, 0);
            }
            let mut it = v.iter_mut();
            let a = it.next().unwrap();
            let b = it.next().unwrap();
            let c = it.next().unwrap();
            let d = it.next().unwrap();
            let out = native(decoder.decode(
                packet.bytes(),
                crate::PlanesMut::U16([
                    (a, layout.planes[0].width as usize),
                    (b, layout.planes[1].width as usize),
                    (c, layout.planes[2].width as usize),
                    (d, layout.planes[3].width as usize),
                ]),
            ))?;
            if out.bytes_consumed != packet.len() {
                return Err(bad());
            }
            for (c, mut v) in v.into_iter().enumerate().take(layout.plane_count as usize) {
                check(pulse)?;
                for value in &mut v {
                    *value <<= encoding.bit_shift();
                }
                let p = layout.planes[c];
                let plane_fmt = self.interpretation.layout.planes()[c];
                planes.push(
                    PlaneBuf::from_samples(v, p.width, p.height, plane_fmt).map_err(|_| bad())?,
                );
            }
        }
        check(pulse)?;
        let planes = OwnedPlanes::new(planes);
        let mut timing =
            FrameTiming::default().with_packet(packet.ordinal(), packet.input_offset());
        timing.pts = packet.pts();
        timing.duration_ticks = packet.duration_ticks();
        let mut presentation = Presentation::default();
        presentation.keyframe = true;
        self.pending = Some(Frame::new(
            Arc::new(planes),
            self.interpretation.clone(),
            timing,
            presentation,
        ));
        packet.take();
        Ok(SendStatus::Accepted)
    }
    fn receive_inner(&mut self, pulse: Option<&dyn Pulse>) -> Result<Receive<Frame>> {
        check(pulse)?;
        Ok(match self.pending.take() {
            Some(p) => Receive::Ready(p),
            None if self.ended => Receive::EndOfStream,
            None => Receive::NeedInput,
        })
    }
    fn end_input_inner(&mut self, pulse: Option<&dyn Pulse>) -> Result<()> {
        check(pulse)?;
        self.ended = true;
        Ok(())
    }
    fn reset_inner(&mut self, pulse: Option<&dyn Pulse>) -> Result<()> {
        check(pulse)?;
        self.pending = None;
        self.decoder = None;
        self.ended = false;
        Ok(())
    }
    fn stream_info_inner(&self) -> Option<&VideoStreamInfo> {
        self.stream.as_ref()
    }
}

impl VideoEncoder {
    fn guarded<T>(&mut self, run: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.failed {
            return Err(SessionError::Finished);
        }
        let result = run(self);
        self.failed = result.is_err();
        result
    }
}
impl zencodec_media::session::VideoEncoder for VideoEncoder {
    type Error = At<CodecError>;
    fn send(&mut self, frame: &Frame, pulse: Option<&dyn Pulse>) -> Result<SendStatus> {
        self.guarded(|s| s.send_inner(frame, pulse))
    }
    fn receive(&mut self, pulse: Option<&dyn Pulse>) -> Result<Receive<Packet>> {
        self.guarded(|s| s.receive_inner(pulse))
    }
    fn end_input(&mut self, pulse: Option<&dyn Pulse>) -> Result<()> {
        self.guarded(|s| s.end_input_inner(pulse))
    }
    fn output_config(&self) -> Option<&CodecConfig> {
        self.output_config_inner()
    }
    fn output_fidelity(&self) -> Option<zencodec::encode::Fidelity> {
        self.output_fidelity_inner()
    }
}
impl VideoDecoder {
    fn guarded<T>(&mut self, run: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.failed {
            return Err(SessionError::Finished);
        }
        let result = run(self);
        self.failed = result.is_err();
        result
    }
}
impl zencodec_media::session::VideoDecoder for VideoDecoder {
    type Error = At<CodecError>;
    fn configure(&mut self, config: &CodecConfig, pulse: Option<&dyn Pulse>) -> Result<()> {
        self.guarded(|s| s.configure_inner(config, pulse))
    }
    fn send(&mut self, packet: &mut Packet, pulse: Option<&dyn Pulse>) -> Result<SendStatus> {
        self.guarded(|s| s.send_inner(packet, pulse))
    }
    fn receive(&mut self, pulse: Option<&dyn Pulse>) -> Result<Receive<Frame>> {
        self.guarded(|s| s.receive_inner(pulse))
    }
    fn end_input(&mut self, pulse: Option<&dyn Pulse>) -> Result<()> {
        self.guarded(|s| s.end_input_inner(pulse))
    }
    fn reset(&mut self, pulse: Option<&dyn Pulse>) -> Result<()> {
        let result = self.reset_inner(pulse);
        self.failed = result.is_err();
        result
    }
    fn stream_info(&self) -> Option<&VideoStreamInfo> {
        self.stream_info_inner()
    }
}
