use super::{
    Error, Result,
    args::{Args, Common},
    io::{self, Packets, Pixels},
};
use archmage::{NeonToken, SimdToken, X64V3GfniCryptoToken, X64V3Token, X64V4Token};
use jpeg_xs::raw::EncoderSession;
use jpeg_xs::{Decoder, DecoderConfig, EncodedFrame, PacketDecoder, PacketKind};
use std::{
    fs::File,
    io::{IsTerminal, Read, Seek, SeekFrom, Write},
    time::{Duration, Instant},
};

pub(super) fn run(args: Args, encode: bool) -> Result<()> {
    let mut common = args.common(encode)?;
    let worker_count = if encode {
        args.encoder()?.threads
    } else {
        args.decoder()?.threads
    };
    let asm = ceiling(&common.asm)?;
    let requested = args.number("--lp", 0)?;
    if requested as usize > worker_count && common.verbose > 0 {
        eprintln!("--lp {requested} is capped to {worker_count} available CPU worker(s).");
    }
    if common.verbose >= 2 {
        eprintln!("Rust JPEG XS: worker budget {worker_count} (--lp 0 means one worker); {asm}");
        if !cfg!(feature = "avx512") && ["avx512", "10"].contains(&common.asm.as_str()) {
            eprintln!(
                "AVX-512 kernels are not compiled in this build; lower available tiers remain enabled. Build with --features avx512 to include them."
            );
        }
    }
    if encode {
        encode_file(&args, &common)
    } else {
        decode_file(&args, &mut common)
    }
}
fn ceiling(value: &str) -> Result<String> {
    let tier = match value {
        "c" | "0" => 0,
        "mmx" | "1" => 1,
        "sse" | "2" => 2,
        "sse2" | "3" => 3,
        "sse3" | "4" => 4,
        "ssse3" | "5" => 5,
        "sse4_1" | "6" => 6,
        "sse4_2" | "7" => 7,
        "avx" | "8" => 8,
        "avx2" | "9" => 9,
        "avx512" | "10" => 10,
        "max" | "11" => 11,
        "neon" if NeonToken::summon().is_some() => 12,
        "neon" => {
            return Err(Error::usage(
                "--asm neon requires an ARM64 CPU/build; use max for automatic dispatch",
            ));
        }
        _ => {
            return Err(Error::usage(format!(
                "unknown --asm {value:?}; use c, avx2, avx512, neon, max or the listed legacy aliases"
            )));
        }
    };
    let failure = |_| {
        Error::usage(format!(
            "cannot enforce --asm {value} because CPU features are fixed at compile time; rebuild without target-cpu=native/forced target features"
        ))
    };
    // Disabling V3 cascades to its crypto/GFNI and AVX-512 descendants.
    if (tier < 9 || tier == 12) && X64V3Token::summon().is_some() {
        X64V3Token::dangerously_disable_token_process_wide(true).map_err(failure)?;
    } else if tier == 9 && X64V4Token::summon().is_some() {
        X64V4Token::dangerously_disable_token_process_wide(true).map_err(failure)?;
    }
    if tier == 9 && X64V3GfniCryptoToken::summon().is_some() {
        X64V3GfniCryptoToken::dangerously_disable_token_process_wide(true).map_err(failure)?;
    }
    if tier < 10 && NeonToken::summon().is_some() {
        NeonToken::dangerously_disable_token_process_wide(true).map_err(failure)?;
    }
    Ok(if tier <= 8 {
        format!("--asm {value}: scalar kernel family (no separate legacy x86 Rust kernels)")
    } else {
        format!("--asm {value}: runtime instruction-set ceiling")
    })
}
struct Stats {
    start: Instant,
    frames: u64,
    pixels: u64,
    bytes: u64,
}
impl Stats {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            frames: 0,
            pixels: 0,
            bytes: 0,
        }
    }
    fn pace(&self, fps: u32) {
        if fps != 0 {
            let target = Duration::from_secs_f64(self.frames as f64 / fps as f64);
            if let Some(delay) = target.checked_sub(self.start.elapsed()) {
                std::thread::sleep(delay);
            }
        }
    }
    fn progress(&self, common: &Common) {
        if common.progress && (std::io::stderr().is_terminal() || self.frames.is_multiple_of(100)) {
            eprint!("\rEncoded {} frame(s)", self.frames);
        }
    }
    fn finish(&self, common: &Common, label: &str) {
        if common.progress {
            eprintln!("\rEncoded {} frame(s)", self.frames);
        }
        if common.verbose > 0 {
            let seconds = self.start.elapsed().as_secs_f64();
            eprintln!(
                "{label} {} frame(s), {} codestream bytes, {:.3}s, {:.2} frames/s, {:.2} MP/s (includes file I/O and pacing)",
                self.frames,
                self.bytes,
                seconds,
                self.frames as f64 / seconds,
                self.pixels as f64 / seconds / 1_000_000.0
            );
        }
    }
}
fn encode_file(args: &Args, common: &Common) -> Result<()> {
    let mut cfg = args.encoder()?;
    let available_cpus = std::thread::available_parallelism().map_or(1, usize::from);
    cfg.threads = cfg.threads.min(available_cpus);
    let mut encoder = EncoderSession::new_with_stream_declarations(cfg.clone(), cfg.profile_override, cfg.level_override).map_err(|e| Error::usage(format!("cannot create encoder: {e}; check dimensions and coding constraints, and increase --bpp if the frame/header budget is too small")))?;
    let source = io::input(&common.input)?;
    let mut pixels = Pixels::new(encoder.layout(), io::packed(encoder.layout()))?;
    let frame_size = pixels.frame_bytes()?;
    let length = source.metadata().map_err(Error::from_io)?.len();
    let available = length / frame_size;
    if available == 0 {
        return Err(Error::usage(format!(
            "{} has {length} bytes; one raw frame needs {frame_size}. Check dimensions, format and depth. Input must be headerless raw pixels, not PNG/JPEG or a media container.",
            common.input.display()
        )));
    }
    let trailing = length % frame_size;
    if trailing != 0 && common.verbose > 0 {
        eprintln!(
            "Input has {available} complete frame(s) and {trailing} trailing byte(s); only complete frames are replayed."
        );
    }
    let mut output = io::output(common.output.as_deref(), &source)?;
    let mut source = std::io::BufReader::new(source);
    let count = if common.frames == 0 {
        available
    } else {
        common.frames as u64
    };
    let mut encoded: Option<EncodedFrame> = None;
    let mut stats = Stats::new();
    while stats.frames < count {
        stats.pace(common.fps);
        source
            .seek(SeekFrom::Start((stats.frames % available) * frame_size))
            .map_err(Error::from_io)?;
        pixels.read(&mut source).map_err(|e| {
            e.context(format!(
                "reading raw frame {} from {}",
                stats.frames + 1,
                common.input.display()
            ))
        })?;
        let result = (|| -> Result<()> {
            if common.packet {
                let mut packets = encoder.packets(pixels.input()).map_err(Error::from_codec)?;
                let mut header = true;
                while let Some(bytes) = packets.next_packet().map_err(Error::from_codec)? {
                    if header && stats.frames == 0 && args.flag("--show-bands", false)? {
                        bands(bytes, &cfg)?;
                    }
                    header = false;
                    if let Some(file) = &mut output {
                        file.write_all(bytes).map_err(Error::from_io)?;
                    }
                    stats.bytes += bytes.len() as u64;
                }
            } else {
                if let Some(frame) = &mut encoded {
                    encoder
                        .encode_into(pixels.input(), frame)
                        .map_err(Error::from_codec)?;
                } else {
                    encoded = Some(encoder.encode(pixels.input()).map_err(Error::from_codec)?);
                }
                let frame = encoded.as_ref().unwrap();
                if stats.frames == 0 && args.flag("--show-bands", false)? {
                    bands(&frame.data, &cfg)?;
                }
                if let Some(file) = &mut output {
                    file.write_all(&frame.data).map_err(Error::from_io)?;
                }
                stats.bytes += frame.data.len() as u64;
            }
            Ok(())
        })();
        result.map_err(|e| e.context(format!("encoding/writing frame {}", stats.frames + 1)))?;
        stats.frames += 1;
        stats.pixels += cfg.width as u64 * cfg.height as u64;
        stats.progress(common);
    }
    if let Some(file) = &mut output {
        file.flush().map_err(Error::from_io)?;
    }
    stats.finish(common, "Encoded");
    Ok(())
}
fn bands(bytes: &[u8], cfg: &jpeg_xs::raw::EncoderSessionConfig) -> Result<()> {
    eprintln!(
        "Bands: {}x{} {:?}, H{}/V{}; WGT entries follow codestream band order:",
        cfg.width, cfg.height, cfg.format, cfg.decom_h, cfg.decom_v
    );
    let mut at = 2usize;
    while at + 4 <= bytes.len() {
        let marker = u16::from_be_bytes([bytes[at], bytes[at + 1]]);
        if marker == 0xff20 {
            break;
        }
        let len = u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]) as usize;
        let end = at
            .checked_add(2 + len)
            .filter(|&n| len >= 2 && n <= bytes.len())
            .ok_or_else(|| Error::codec("encoded diagnostic header is incomplete"))?;
        if marker == 0xff14 {
            for (i, pair) in bytes[at + 4..end].as_chunks::<2>().0.iter().enumerate() {
                eprintln!("  band {i}: gain={} priority={}", pair[0], pair[1]);
            }
            return Ok(());
        }
        at = end;
    }
    Err(Error::codec("encoded header has no band-weight marker"))
}

enum PacketResult {
    Eof,
    Complete { bytes: u64 },
    FrameFallback,
}
fn packet_frame(
    reader: &mut Packets,
    decoder: &mut Option<PacketDecoder>,
    pixels: &mut Option<Pixels>,
    cfg: DecoderConfig,
    output: &mut Option<File>,
    output_at: u64,
) -> Result<PacketResult> {
    let Some((kind, header)) = reader.next()? else {
        return Ok(PacketResult::Eof);
    };
    if kind != PacketKind::Header {
        return Err(Error::codec(
            "expected a frame header before the next slice",
        ));
    }
    let mut consumed = header.len() as u64;
    if let Some(d) = decoder {
        d.start_frame(header).map_err(Error::from_codec)?;
    } else {
        match PacketDecoder::new(header, cfg) {
            Ok(d) => {
                *pixels = Some(Pixels::new(d.layout(), false)?);
                *decoder = Some(d);
            }
            Err(e) if matches!(e.error(), jpeg_xs::Error::BadParameter) => {
                return Ok(PacketResult::FrameFallback);
            }
            Err(e) => return Err(Error::from_codec(e)),
        }
    }
    let decoder = decoder.as_mut().unwrap();
    let pixels = pixels.as_mut().unwrap();
    loop {
        let Some((kind, bytes)) = reader.next()? else {
            return Err(Error::codec("input ended before the final slice"));
        };
        let PacketKind::Slice { last } = kind else {
            return Err(Error::codec(
                "new frame header arrived before the previous frame finished",
            ));
        };
        let rows = decoder.rows();
        let complete = decoder
            .decode_packet_raw(bytes, pixels.output(&rows))
            .map_err(Error::from_codec)?;
        if complete != last {
            return Err(Error::codec(
                "decoder completion disagrees with frame boundary",
            ));
        }
        pixels.write_rows(output, output_at, &rows)?;
        consumed += bytes.len() as u64;
        if last {
            return Ok(PacketResult::Complete { bytes: consumed });
        }
    }
}
fn full_frame(
    data: &[u8],
    decoder: &mut Option<Decoder>,
    pixels: &mut Option<Pixels>,
    cfg: DecoderConfig,
    output: &mut Option<File>,
    output_at: u64,
) -> Result<usize> {
    if decoder.is_none() {
        let d = Decoder::new(data, cfg).map_err(Error::from_codec)?;
        *pixels = Some(Pixels::new(d.layout(), false)?);
        *decoder = Some(d);
    }
    let pixels = pixels.as_mut().unwrap();
    let rows = pixels.all_rows();
    let info = decoder
        .as_mut()
        .unwrap()
        .decode_raw(data, pixels.output(&rows))
        .map_err(Error::from_codec)?;
    pixels.write_rows(output, output_at, &rows)?;
    Ok(info.bytes_consumed)
}
fn decode_file(args: &Args, common: &mut Common) -> Result<()> {
    let mut cfg = args.decoder()?;
    cfg.threads = cfg
        .threads
        .min(std::thread::available_parallelism().map_or(1, usize::from));
    let force = args.flag("--force-decode", false)?;
    let source = io::input(&common.input)?;
    let mut output = io::output(common.output.as_deref(), &source)?;
    let mut reader = Packets::new(source);
    let origin = if args.has("--find-bitstream-header") {
        let offset = reader.find_header()?;
        if common.verbose > 0 {
            eprintln!("Found JPEG XS header at byte {offset}");
        }
        offset
    } else {
        0
    };
    let (mut decoder, mut packet_decoder, mut pixels) = (None, None, None);
    let mut frame = Vec::new();
    let mut output_at = 0u64;
    let mut stats = Stats::new();
    while common.frames == 0 || stats.frames < common.frames as u64 {
        stats.pace(common.fps);
        let start = reader.position()?;
        let mut result = if common.packet {
            packet_frame(
                &mut reader,
                &mut packet_decoder,
                &mut pixels,
                cfg,
                &mut output,
                output_at,
            )
        } else {
            reader.frame(&mut frame).and_then(|exists| {
                if exists {
                    full_frame(
                        &frame,
                        &mut decoder,
                        &mut pixels,
                        cfg,
                        &mut output,
                        output_at,
                    )
                    .map(|n| PacketResult::Complete { bytes: n as u64 })
                } else {
                    Ok(PacketResult::Eof)
                }
            })
        };
        if result.is_err() && stats.frames == 0 && force {
            if common.verbose > 0 {
                eprintln!(
                    "Initial frame scan failed; --force-decode is attempting the checked frame decoder. Codec validation remains enabled."
                );
            }
            reader.reset(start)?;
            frame.clear();
            let mut chunk = [0u8; 16384];
            loop {
                let n = reader.reader.read(&mut chunk).map_err(Error::from_io)?;
                if n == 0 {
                    break;
                }
                io::append(&mut frame, &chunk[..n])?;
            }
            result = full_frame(
                &frame,
                &mut decoder,
                &mut pixels,
                cfg,
                &mut output,
                output_at,
            )
            .and_then(|n| {
                if n == 0 || n > frame.len() {
                    return Err(Error::codec(
                        "forced decoder returned an invalid consumed byte count",
                    ));
                }
                reader.reset(start + n as u64)?;
                common.packet = false;
                Ok(PacketResult::Complete { bytes: n as u64 })
            });
        }
        match result.map_err(|e| {
            e.context(format!(
                "decoding frame {} at byte {start}",
                stats.frames + 1
            ))
        })? {
            PacketResult::FrameFallback => {
                if common.verbose > 0 {
                    eprintln!(
                        "Packet decoder does not support this frame mode (for example lossless); falling back to checked whole-frame decoding."
                    );
                }
                common.packet = false;
                reader.reset(start)?;
                continue;
            }
            PacketResult::Eof => {
                if stats.frames == 0 || start == origin {
                    return Err(Error::codec(
                        "input contains no complete JPEG XS frames at the requested restart; the file may have changed while replaying",
                    ));
                }
                if common.frames != 0 {
                    reader.reset(origin)?;
                    continue;
                }
                break;
            }
            PacketResult::Complete { bytes } => {
                let p = pixels.as_ref().unwrap();
                output_at = output_at
                    .checked_add(p.frame_bytes()?)
                    .ok_or_else(|| Error::codec("decoded output offset overflow"))?;
                stats.pixels += p.layout.width as u64 * p.layout.height as u64;
                stats.frames += 1;
                stats.bytes += bytes;
            }
        }
    }
    if let Some(file) = &mut output {
        file.flush().map_err(Error::from_io)?;
    }
    stats.finish(common, "Decoded");
    Ok(())
}
