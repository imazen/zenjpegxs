//! Container interoperability driver. Codec work stays in the safe Rust crate.
#![forbid(unsafe_code)]
use jpeg_xs::{Decoder, DecoderConfig, ImageLayout, PacketFramer, PacketKind};
use std::error::Error;
use std::io::{Read, Write};
use std::sync::Arc;
use zencodec::time::{TimeBase, Timestamp};
use zencodec::{Cicp, source::ReadAt};
use zencodec_io::{DriveOptions, FileReadAt, ReadAtCursor};
use zencodec_media::container::{DemuxEvent, DemuxStage, Demuxer, MuxHint, Muxer};
use zencodec_media::limits::MediaLimits;
use zencodec_media::packet::{Packet, RandomAccess};
use zencodec_media::track::{CodecId, CodecTag, TrackInfo, VideoTrackInfo};
mod fixture;
mod ts;
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const FRAME_LIMIT: usize = 256 * 1024 * 1024;

/// Caller-selected complete-frame publication, separate from muxer defaults.
trait LiveMuxer: Muxer {
    fn begin_live(&mut self, tracks: &[TrackInfo]) -> Result<()>;
    fn publish_frame(&mut self) -> Result<()>;
}
impl LiveMuxer for zenmp4::Mp4Muxer {
    fn begin_live(&mut self, tracks: &[TrackInfo]) -> Result<()> {
        let timing = self.begin_exact_timing(tracks, MuxHint::forward_only())?;
        if timing.patches_at_finish() {
            return Err("forward output requires no patches".into());
        }
        Ok(())
    }
    fn publish_frame(&mut self) -> Result<()> {
        self.flush_ready_fragment(None)?;
        Ok(())
    }
}
impl LiveMuxer for zenwebm::WebmMuxer {
    fn begin_live(&mut self, tracks: &[TrackInfo]) -> Result<()> {
        self.begin(tracks, MuxHint::forward_only())?;
        Ok(())
    }
    fn publish_frame(&mut self) -> Result<()> {
        self.flush_cluster(None)?;
        Ok(())
    }
}
impl LiveMuxer for ts::TsMuxer {
    fn begin_live(&mut self, tracks: &[TrackInfo]) -> Result<()> {
        self.begin(tracks, MuxHint::forward_only())?;
        Ok(())
    }
    fn publish_frame(&mut self) -> Result<()> {
        Ok(()) // PES packets are pending immediately after write_packet.
    }
}

fn track(
    layout: ImageLayout,
    clock: TimeBase,
    matroska: bool,
    color: Option<Cicp>,
) -> Result<TrackInfo> {
    let mut video = VideoTrackInfo::new(layout.width, layout.height);
    if let Some(c) = color {
        use jpeg_xs::ColourFormat::*;
        let yuv = matches!(layout.format, Yuv420 | Yuv422 | Yuv422Alpha);
        let rgb = matches!(layout.format, Rgb | Rgba);
        if yuv && c.matrix_coefficients == 0
            || rgb && !matches!(c.matrix_coefficients, 0 | 2)
            || matches!(c.transfer_characteristics, 16 | 18) && layout.bit_depth < 10
        {
            return Err("track CICP conflicts with JPEG XS components or precision".into());
        }
        video = video.with_color(c);
    }
    let mut track = TrackInfo::video(
        0,
        CodecId::Other(CodecTag::new(if matroska {
            "V_MS/VFW/FOURCC"
        } else {
            "jxsm"
        })),
        clock,
        video,
    );
    if matroska {
        // BITMAPINFOHEADER, matching FFmpeg's Matroska VFW codec mapping.
        let mut bitmap = [0u8; 40];
        bitmap[0..4].copy_from_slice(&40u32.to_le_bytes());
        bitmap[4..8].copy_from_slice(&layout.width.to_le_bytes());
        bitmap[8..12].copy_from_slice(&layout.height.to_le_bytes());
        bitmap[12..14].copy_from_slice(&1u16.to_le_bytes());
        bitmap[14..16].copy_from_slice(&24u16.to_le_bytes());
        bitmap[16..20].copy_from_slice(b"jxsm");
        track = track.with_codec_private(Arc::from(bitmap));
    }
    Ok(track.build()?)
}

fn mux<M: LiveMuxer>(
    muxer: M,
    matroska: bool,
    clock: TimeBase,
    input: impl Read,
    output: impl Write,
) -> Result<()> {
    mux_with_color(muxer, matroska, clock, input, output, None)
}

fn mux_with_color<M: LiveMuxer>(
    mut muxer: M,
    matroska: bool,
    clock: TimeBase,
    input: impl Read,
    mut output: impl Write,
    color: Option<Cicp>,
) -> Result<()> {
    let mut framer = PacketFramer::new(FRAME_LIMIT);
    let mut frame = Vec::new();
    let mut layout = None;
    let mut ordinal: i64 = 0;
    let mut input = input;
    let mut buffer = [0; 8192];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        let mut at = 0;
        while at < n {
            at += framer.feed(&buffer[at..n])?;
            if let Some((kind, bytes)) = framer.packet() {
                let length = frame
                    .len()
                    .checked_add(bytes.len())
                    .ok_or("frame length overflow")?;
                if length > FRAME_LIMIT {
                    return Err("frame exceeds configured limit".into());
                }
                frame.try_reserve(bytes.len())?;
                frame.extend_from_slice(bytes);
                if let PacketKind::Slice { last: true } = kind {
                    let current = Decoder::new(&frame, DecoderConfig::default())?.layout();
                    if let Some(previous) = layout {
                        if current != previous {
                            return Err("track configuration changed".into());
                        }
                    } else {
                        muxer.begin_live(&[track(current, clock, matroska, color)?])?;
                        layout = Some(current);
                    }
                    let packet = Packet::from_vec(std::mem::take(&mut frame))?
                        .with_track(0)
                        .with_pts(Timestamp::new(ordinal, clock))
                        .with_dts(Timestamp::new(ordinal, clock))
                        .with_duration_ticks(1)
                        .with_random_access(RandomAccess::Yes);
                    muxer.write_packet(packet, None)?;
                    muxer.publish_frame()?;
                    output.write_all(muxer.pending_output())?;
                    let pending = muxer.pending_output().len();
                    muxer.consume_output(pending);
                    // Deliver each available container unit to pipes immediately.
                    output.flush()?;
                    ordinal = ordinal.checked_add(1).ok_or("timestamp overflow")?;
                }
                framer.advance()?;
            }
        }
    }
    framer.finish()?;
    if layout.is_none() {
        return Err("input has no frames".into());
    }
    let finish = muxer.finish(None)?;
    if !finish.patches.is_empty() {
        return Err("unexpected output patch".into());
    }
    output.write_all(&finish.tail)?;
    output.flush()?;
    eprintln!("frames={ordinal}");
    Ok(())
}

fn drain_demux(
    mut next: impl FnMut() -> Result<zencodec_io::Yield<DemuxEvent>>,
    mut output: impl Write,
) -> Result<()> {
    let mut frames = 0;
    loop {
        let event = next()?;
        let finished = event.is_finished();
        if let DemuxEvent::Packet(packet) = event.into_inner() {
            if packet.track() != 0 {
                return Err("expected one video track".into());
            }
            Decoder::new(packet.bytes(), DecoderConfig::default())?;
            output.write_all(packet.bytes())?;
            output.flush()?;
            frames += 1;
        }
        if finished {
            break;
        }
    }
    eprintln!("frames={frames}");
    Ok(())
}

fn demux<D: Demuxer, S: ReadAt>(mut demuxer: D, mut source: S, output: impl Write) -> Result<()> {
    demux_with_read_size(&mut demuxer, &mut source, output, 4096)
}

fn demux_with_read_size<D: Demuxer, S: ReadAt>(
    demuxer: &mut D,
    source: &mut S,
    output: impl Write,
    read_size: usize,
) -> Result<()> {
    let mut cursor = ReadAtCursor::new(DriveOptions::new(0, read_size));
    drain_demux(
        || {
            let event = cursor
                .next(source, &mut DemuxStage(demuxer), None)
                .map_err(|e| format!("{e:?}"))?;
            let value = match &event {
                zencodec_io::Yield::Output(value) | zencodec_io::Yield::Finished(value) => value,
            };
            if matches!(
                value,
                DemuxEvent::Headers | DemuxEvent::ConfigChanged { .. }
            ) && let Some(c) = demuxer
                .tracks()
                .first()
                .and_then(|track| track.video_info())
                .and_then(|video| video.color)
            {
                eprintln!(
                    "external CICP: {} {} {} {}",
                    c.color_primaries,
                    c.transfer_characteristics,
                    c.matrix_coefficients,
                    if c.full_range { "full" } else { "narrow" }
                );
            }
            Ok(event)
        },
        output,
    )
}

fn demux_stream<D: Demuxer>(mut demuxer: D, input: impl Read, output: impl Write) -> Result<()> {
    // Fragment parsing can revisit the preceding mdat header. Retain a bounded
    // compressed-data window, never the complete video. A farther seek fails.
    let mut source = zencodec_io::BufferedReadAt::new(
        input,
        zencodec_io::BufferPolicy::Window {
            window_bytes: FRAME_LIMIT,
        },
    );
    // A blocking live pipe must fulfill only the parser's minimum. Speculative
    // 4 KiB reads can wait for the next frame even when this frame is complete.
    demux_with_read_size(&mut demuxer, &mut source, output, 1)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).is_some_and(|s| s == "fixture") {
        return fixture::generate(&args);
    }
    if args.len() < 5 {
        return Err("mux|demux mp4|fmp4|mkv input output [fps_num fps_den]".into());
    }
    let input: Box<dyn Read> = if args[3] == "-" {
        Box::new(std::io::stdin())
    } else {
        Box::new(std::fs::File::open(&args[3])?)
    };
    let output: Box<dyn Write> = if args[4] == "-" {
        Box::new(std::io::stdout())
    } else {
        Box::new(
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&args[4])?,
        )
    };
    match args[1].as_str() {
        "mux" => {
            let color = match &args[5..] {
                [_, _] => None,
                [_, _, flag, primaries, transfer, matrix, range] if flag == "--cicp" => {
                    let full = match range.as_str() {
                        "full" => true,
                        "narrow" => false,
                        _ => return Err("CICP range must be full or narrow".into()),
                    };
                    Some(Cicp::new(
                        primaries.parse()?,
                        transfer.parse()?,
                        matrix.parse()?,
                        full,
                    ))
                }
                _ => return Err(
                    "mux requires fps_num fps_den [--cicp primaries transfer matrix full|narrow]"
                        .into(),
                ),
            };
            let numerator: u32 = args[5].parse()?;
            let denominator: u32 = args[6].parse()?;
            let clock = TimeBase::new(denominator, numerator)?;
            match args[2].as_str() {
                "mp4" | "fmp4" => {
                    mux_with_color(zenmp4::Mp4Muxer::new(), false, clock, input, output, color)
                }
                "ts" if color.is_some() => {
                    Err("this MPEG-TS fixture muxer does not carry explicit CICP".into())
                }
                "ts" => mux(
                    ts::TsMuxer::new(numerator, denominator),
                    false,
                    clock,
                    input,
                    output,
                ),
                "mkv" => {
                    mux_with_color(zenwebm::WebmMuxer::new(), true, clock, input, output, color)
                }
                _ => Err("unknown container".into()),
            }
        }
        "demux" if args[3] == "-" => match args[2].as_str() {
            "mp4" | "fmp4" => demux_stream(
                zenmp4::Mp4Demuxer::new(MediaLimits::default()),
                input,
                output,
            ),
            "mkv" => demux_stream(
                zenwebm::WebmDemuxer::new(MediaLimits::default()),
                input,
                output,
            ),
            _ => Err("unknown container".into()),
        },
        "demux" => {
            let source = FileReadAt::open(&args[3])?;
            match args[2].as_str() {
                "mp4" | "fmp4" => demux(
                    zenmp4::Mp4Demuxer::new(MediaLimits::default()),
                    source,
                    output,
                ),
                "mkv" => demux(
                    zenwebm::WebmDemuxer::new(MediaLimits::default()),
                    source,
                    output,
                ),
                _ => Err("unknown container".into()),
            }
        }
        _ => Err("unknown operation".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jpeg_xs::{ColourFormat};
use jpeg_xs::raw::{EncoderSession, EncoderSessionConfig, PlanesRef};

    fn frames() -> Vec<u8> {
        let mut encoder = EncoderSession::new(EncoderSessionConfig {
            width: 64,
            height: 48,
            bit_depth: 8,
            format: ColourFormat::Rgb,
            bpp_numerator: 4,
            threads: 1,
            decom_h: 3,
            decom_v: 1,
            slice_height: 16,
            color_transform: true,
            ..Default::default()
        })
        .unwrap();
        let mut stream = Vec::new();
        for seed in [1usize, 7, 19, 1] {
            let planes: [Vec<u8>; 4] = core::array::from_fn(|c| {
                if c == 3 {
                    return Vec::new();
                }
                (0..64 * 48)
                    .map(|i| ((i * 13 + i / 64 * seed + c * 37 + seed * 3) % 256) as u8)
                    .collect()
            });
            let output = encoder
                .encode(PlanesRef::U8(core::array::from_fn(|c| {
                    (planes[c].as_slice(), if c < 3 { 64 } else { 0 })
                })))
                .unwrap();
            stream.extend_from_slice(&output.data);
        }
        stream
    }

    #[test]
    fn fragmented_mp4_preserves_changed_and_repeated_codestreams() {
        let source = frames();
        let mut container = Vec::new();
        mux(
            zenmp4::Mp4Muxer::new(),
            false,
            TimeBase::new(1, 25).unwrap(),
            source.as_slice(),
            &mut container,
        )
        .unwrap();
        let mut recovered = Vec::new();
        demux(
            zenmp4::Mp4Demuxer::new(MediaLimits::default()),
            zencodec::source::SliceReadAt::new(&container),
            &mut recovered,
        )
        .unwrap();
        assert_eq!(recovered, source);
        // Unknown-length forward output uses moof fragments, not tail patches.
        assert!(container.windows(4).any(|x| x == b"moof"));
        assert!(container.windows(4).any(|x| x == b"jxsm"));
    }

    #[test]
    fn mp4_and_matroska_carry_hdr_cicp_outside_real_jpeg_xs_samples() {
        for (depth, tc, full) in [(10, 16, false), (12, 18, true)] {
            let mut encoder = EncoderSession::new(EncoderSessionConfig {
                width: 64,
                height: 32,
                bit_depth: depth,
                format: ColourFormat::Yuv422,
                decom_h: 3,
                decom_v: 1,
                lossless: true,
                threads: 1,
                ..Default::default()
            })
            .unwrap();
            let plane = (0..64 * 32u16)
                .map(|i| i & ((1 << depth) - 1))
                .collect::<Vec<_>>();
            let source = encoder
                .encode(PlanesRef::U16([
                    (&plane, 64),
                    (&plane, 32),
                    (&plane, 32),
                    (&[], 0),
                ]))
                .unwrap()
                .data;
            assert_eq!(source[..2], [0xff, 0x10]);
            assert!(!source.windows(4).any(|v| v == b"nclx"));
            let color = Cicp::new(9, tc, 9, full);
            let clock = TimeBase::new(1, 25).unwrap();
            for matroska in [false, true] {
                let mut container = Vec::new();
                let mut recovered = Vec::new();
                if matroska {
                    mux_with_color(
                        zenwebm::WebmMuxer::new(),
                        true,
                        clock,
                        source.as_slice(),
                        &mut container,
                        Some(color),
                    )
                    .unwrap();
                    // Matroska Colour children for matrix, range, transfer and primaries.
                    for bytes in [
                        [0x55, 0xb1, 0x81, 9],
                        [0x55, 0xb9, 0x81, if full { 2 } else { 1 }],
                        [0x55, 0xba, 0x81, tc],
                        [0x55, 0xbb, 0x81, 9],
                    ] {
                        assert!(container.windows(bytes.len()).any(|actual| actual == bytes));
                    }
                    let mut demuxer = zenwebm::WebmDemuxer::new(MediaLimits::default());
                    demux_with_read_size(
                        &mut demuxer,
                        &mut zencodec::source::SliceReadAt::new(&container),
                        &mut recovered,
                        4096,
                    )
                    .unwrap();
                    assert_eq!(demuxer.tracks()[0].video_info().unwrap().color, Some(color));
                } else {
                    mux_with_color(
                        zenmp4::Mp4Muxer::new(),
                        false,
                        clock,
                        source.as_slice(),
                        &mut container,
                        Some(color),
                    )
                    .unwrap();
                    let expected = [
                        b'c',
                        b'o',
                        b'l',
                        b'r',
                        b'n',
                        b'c',
                        b'l',
                        b'x',
                        0,
                        9,
                        0,
                        tc,
                        0,
                        9,
                        if full { 0x80 } else { 0 },
                    ];
                    assert!(
                        container
                            .windows(expected.len())
                            .any(|bytes| bytes == expected)
                    );
                    let mut demuxer = zenmp4::Mp4Demuxer::new(MediaLimits::default());
                    demux_with_read_size(
                        &mut demuxer,
                        &mut zencodec::source::SliceReadAt::new(&container),
                        &mut recovered,
                        4096,
                    )
                    .unwrap();
                    // The pinned reader treats jxsm as a generic sample entry.
                    // The byte-level nclx assertion above checks the visual entry.
                    assert_eq!(
                        demuxer.tracks()[0].codec(),
                        &CodecId::Other(CodecTag::new("jxsm"))
                    );
                }
                assert_eq!(recovered, source);
                assert_eq!(
                    Decoder::new(&recovered, DecoderConfig::default())
                        .unwrap()
                        .component_bit_depth(0),
                    Some(depth)
                );
            }
        }
    }

    #[test]
    fn matroska_preserves_changed_and_repeated_codestreams() {
        let source = frames();
        let mut container = Vec::new();
        mux(
            zenwebm::WebmMuxer::new(),
            true,
            TimeBase::new(1, 25).unwrap(),
            source.as_slice(),
            &mut container,
        )
        .unwrap();
        let mut recovered = Vec::new();
        demux(
            zenwebm::WebmDemuxer::new(MediaLimits::default()),
            zencodec::source::SliceReadAt::new(&container),
            &mut recovered,
        )
        .unwrap();
        assert_eq!(recovered, source);
        assert!(container.windows(8).any(|x| x == b"matroska"));
        assert!(container.windows(15).any(|x| x == b"V_MS/VFW/FOURCC"));
    }

    #[test]
    fn each_frame_is_readable_before_requesting_the_next_input_frame() {
        use std::{cell::Cell, rc::Rc};
        struct Input<'a> {
            source: &'a [u8],
            read: Rc<Cell<usize>>,
            published: Rc<Cell<usize>>,
            frame_bytes: usize,
        }
        impl Read for Input<'_> {
            fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                let at = self.read.get();
                if at.is_multiple_of(self.frame_bytes) {
                    assert_eq!(self.published.get(), at, "mux held the previous frame");
                }
                let n = out
                    .len()
                    .min(self.frame_bytes - at % self.frame_bytes)
                    .min(self.source.len() - at);
                out[..n].copy_from_slice(&self.source[at..at + n]);
                self.read.set(at + n);
                Ok(n)
            }
        }
        struct Output<'a> {
            bytes: Vec<u8>,
            expected: &'a [u8],
            read: Rc<Cell<usize>>,
            published: Rc<Cell<usize>>,
            matroska: bool,
        }
        impl Write for Output<'_> {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.bytes.extend_from_slice(data);
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                let mut decoded = Vec::new();
                let source = zencodec::source::SliceReadAt::new(&self.bytes);
                if self.matroska {
                    demux(
                        zenwebm::WebmDemuxer::new(MediaLimits::default()),
                        source,
                        &mut decoded,
                    )
                } else {
                    demux(
                        zenmp4::Mp4Demuxer::new(MediaLimits::default()),
                        source,
                        &mut decoded,
                    )
                }
                .unwrap();
                assert_eq!(decoded, self.expected[..self.read.get()]);
                self.published.set(self.read.get());
                Ok(())
            }
        }
        let source = frames();
        assert_eq!(source.len() % 4, 0); // The fixture uses fixed-size codestreams.
        for matroska in [false, true] {
            let read = Rc::new(Cell::new(0));
            let published = Rc::new(Cell::new(0));
            let input = Input {
                source: &source,
                read: read.clone(),
                published: published.clone(),
                frame_bytes: source.len() / 4,
            };
            let output = Output {
                bytes: Vec::new(),
                expected: &source,
                read,
                published: published.clone(),
                matroska,
            };
            let clock = TimeBase::new(1, 25).unwrap();
            if matroska {
                mux(zenwebm::WebmMuxer::new(), true, clock, input, output)
            } else {
                mux(zenmp4::Mp4Muxer::new(), false, clock, input, output)
            }
            .unwrap();
            assert_eq!(published.get(), source.len());
        }
    }

    #[test]
    fn pipes_deliver_frames_before_input_eof_under_small_reads() {
        use std::{cell::Cell, rc::Rc};
        struct Input<'a> {
            bytes: &'a [u8],
            count: Rc<Cell<usize>>,
            chunk: usize,
        }
        impl Read for Input<'_> {
            fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
                let n = into
                    .len()
                    .min(self.chunk)
                    .min(self.bytes.len() - self.count.get());
                into[..n].copy_from_slice(&self.bytes[self.count.get()..self.count.get() + n]);
                self.count.set(self.count.get() + n);
                Ok(n)
            }
        }
        struct Output<'a> {
            bytes: &'a mut Vec<u8>,
            count: Rc<Cell<usize>>,
            first: &'a Cell<usize>,
        }
        impl Write for Output<'_> {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                if self.bytes.is_empty() {
                    self.first.set(self.count.get());
                }
                self.bytes.extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let source = frames();
        for matroska in [false, true] {
            let mut container = Vec::new();
            if matroska {
                mux(
                    zenwebm::WebmMuxer::new(),
                    true,
                    TimeBase::new(1, 25).unwrap(),
                    source.as_slice(),
                    &mut container,
                )
                .unwrap();
            } else {
                mux(
                    zenmp4::Mp4Muxer::new(),
                    false,
                    TimeBase::new(1, 25).unwrap(),
                    source.as_slice(),
                    &mut container,
                )
                .unwrap();
            }
            for chunk in [1, 7, 4096] {
                let count = Rc::new(Cell::new(0));
                let first = Cell::new(usize::MAX);
                let input = Input {
                    bytes: &container,
                    count: count.clone(),
                    chunk,
                };
                let mut recovered = Vec::new();
                let output = Output {
                    bytes: &mut recovered,
                    count: count.clone(),
                    first: &first,
                };
                if matroska {
                    demux_stream(
                        zenwebm::WebmDemuxer::new(MediaLimits::default()),
                        input,
                        output,
                    )
                    .unwrap();
                } else {
                    demux_stream(
                        zenmp4::Mp4Demuxer::new(MediaLimits::default()),
                        input,
                        output,
                    )
                    .unwrap();
                }
                assert_eq!(recovered, source);
                assert!(first.get() < container.len(), "demux waited for EOF");
            }
        }
    }

    #[test]
    fn partial_final_frame_is_an_error_after_earlier_output() {
        let mut source = frames();
        source.pop();
        let mut container = Vec::new();
        assert!(
            mux(
                zenmp4::Mp4Muxer::new(),
                false,
                TimeBase::new(1, 25).unwrap(),
                source.as_slice(),
                &mut container
            )
            .is_err()
        );
        assert!(!container.is_empty());
    }
}
