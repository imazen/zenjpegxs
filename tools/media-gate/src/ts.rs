//! Single-program JPEG XS MPEG-TS transport for interoperability controls.
//! Stream-type/descriptor mapping follows the pinned SVT FFmpeg integration.
use zencodec_media::container::{MuxFinish, MuxHint, MuxTiming, Muxer};
use zencodec_media::packet::Packet;
use zencodec_media::session::SessionError;
use zencodec_media::track::TrackInfo;
use zenjpegxs::{ColourFormat, Decoder, DecoderConfig, ImageLayout};

#[derive(Clone, Copy, Debug)]
pub struct TsError(&'static str);
impl std::fmt::Display for TsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for TsError {}
type Result<T> = std::result::Result<T, SessionError<TsError>>;
fn bad<T>(message: &'static str) -> Result<T> {
    Err(SessionError::Codec(TsError(message)))
}

pub struct TsMuxer {
    pending: Vec<u8>,
    counters: [u8; 3],
    fps_num: u32,
    fps_den: u32,
    layout: Option<ImageLayout>,
    track: Option<TrackInfo>,
}
impl TsMuxer {
    pub fn new(fps_num: u32, fps_den: u32) -> Self {
        Self {
            pending: Vec::new(),
            counters: [0; 3],
            fps_num,
            fps_den,
            layout: None,
            track: None,
        }
    }
    fn table(&mut self, table: &mut Vec<u8>, pid: u16, counter: usize) {
        let len = table.len() + 1; // section_length starts after its own field.
        table[1] = 0xb0 | ((len >> 8) as u8 & 15);
        table[2] = len as u8;
        let crc = crc32(table);
        table.extend_from_slice(&crc.to_be_bytes());
        let mut packet = [0xff; 188];
        packet[..5].copy_from_slice(&[
            0x47,
            0x40 | (pid >> 8) as u8,
            pid as u8,
            0x10 | self.counters[counter],
            0,
        ]);
        self.counters[counter] = (self.counters[counter] + 1) & 15;
        packet[5..5 + table.len()].copy_from_slice(table);
        self.pending.extend_from_slice(&packet);
    }
    fn tables(&mut self, layout: ImageLayout) -> Result<()> {
        self.table(&mut vec![0, 0, 0, 0, 1, 0xc1, 0, 0, 0, 1, 0xf0, 0], 0, 0);
        let sampling: u16 = match layout.format {
            ColourFormat::Rgb => 0x0101,
            ColourFormat::Yuv444 | ColourFormat::FourComponents => 1,
            ColourFormat::Yuv422 | ColourFormat::Yuv422Alpha => 0,
            ColourFormat::Yuv420 => 2,
            _ => return bad("MPEG-TS control supports RGB and three-plane YUV"),
        };
        // Match the C descriptor's rational frame-rate coding.
        let (den, num) = if self.fps_den == 1001 {
            (
                2,
                self.fps_num
                    .checked_add(500)
                    .ok_or(SessionError::Codec(TsError("frame rate overflow")))?
                    / 1000,
            )
        } else if self.fps_num.is_multiple_of(self.fps_den) {
            (1, self.fps_num / self.fps_den)
        } else {
            return bad("frame rate cannot be represented in JPEG XS descriptor");
        };
        if num > 65535 {
            return bad("frame rate too large");
        }
        let frat = (den << 24) | num;
        let mut pmt = vec![
            2, 0, 0, 0, 1, 0xc1, 0, 0, 0xe1, 0, 0xf0, 0, 0x32, 0xe1, 0, 0xf0, 31, 0x3f, 29, 0x14, 0,
        ];
        pmt.extend_from_slice(&(layout.width as u16).to_be_bytes());
        pmt.extend_from_slice(&(layout.height as u16).to_be_bytes());
        pmt.extend_from_slice(&0u32.to_be_bytes()); // unspecified bitrate
        pmt.extend_from_slice(&frat.to_be_bytes());
        pmt.extend_from_slice(&sampling.to_be_bytes());
        pmt.extend_from_slice(&[0; 9]); // Ppih/Plev/buffer size/model unspecified
        pmt.extend_from_slice(&[2, 2, 2, 0x1f]); // unspecified CICP, reserved flags
        self.table(&mut pmt, 0x1000, 1);
        Ok(())
    }
    fn pes(&mut self, payload: &[u8], pts: u64) {
        let size = u16::try_from(payload.len() + 8).unwrap_or(0);
        let p = pts & ((1u64 << 33) - 1);
        let mut header = vec![
            0,
            0,
            1,
            0xe0,
            (size >> 8) as u8,
            size as u8,
            0x80,
            0x80,
            5,
            0x21 | ((p >> 29) as u8 & 14),
            (p >> 22) as u8,
            ((p >> 14) as u8 & 0xfe) | 1,
            (p >> 7) as u8,
            ((p << 1) as u8 & 0xfe) | 1,
        ];
        header.extend_from_slice(payload);
        let mut at = 0;
        while at < header.len() {
            let first = at == 0;
            let n = (header.len() - at).min(if first { 176 } else { 184 });
            let mut packet = [0xff; 188];
            packet[..4].copy_from_slice(&[
                0x47,
                if first { 0x41 } else { 1 },
                0,
                0x10 | self.counters[2],
            ]);
            self.counters[2] = (self.counters[2] + 1) & 15;
            let offset = if n == 184 {
                4
            } else {
                packet[3] |= 0x20;
                let adaptation = 183 - n;
                packet[4] = adaptation as u8;
                if adaptation > 0 {
                    packet[5] = 0;
                }
                if first {
                    packet[5] = 0x50; // random-access and PCR
                    packet[6..12].copy_from_slice(&[
                        (p >> 25) as u8,
                        (p >> 17) as u8,
                        (p >> 9) as u8,
                        (p >> 1) as u8,
                        (((p & 1) as u8) << 7) | 0x7e,
                        0,
                    ]);
                }
                5 + adaptation
            };
            packet[offset..].copy_from_slice(&header[at..at + n]);
            self.pending.extend_from_slice(&packet);
            at += n;
        }
    }
}
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte) << 24;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x80000000 != 0 { 0x04c11db7 } else { 0 };
        }
    }
    crc
}
impl Muxer for TsMuxer {
    type Error = TsError;
    fn begin(&mut self, tracks: &[TrackInfo], _: MuxHint) -> Result<MuxTiming> {
        if self.track.is_some() || tracks.len() != 1 || self.fps_num == 0 || self.fps_den == 0 {
            return bad("expected one track and a nonzero frame rate");
        }
        self.track = Some(tracks[0].clone());
        Ok(MuxTiming::streaming())
    }
    fn write_packet(&mut self, packet: Packet, pulse: Option<&dyn zencodec::Pulse>) -> Result<()> {
        pulse.unwrap_or(&zencodec::NoPulse).check()?;
        let Some(track) = self.track.as_ref() else {
            return bad("begin must precede packets");
        };
        if packet.track() != track.index() || packet.config_epoch() != track.config_epoch() {
            return bad("track configuration changed");
        }
        let Some(pts) = packet.pts() else {
            return bad("PTS required");
        };
        if pts.base() != track.time_base() || packet.dts().is_some_and(|d| d != pts) {
            return bad("expected equal PTS/DTS in the declared track clock");
        }
        let layout = Decoder::new(packet.bytes(), DecoderConfig::default())
            .map_err(|_| SessionError::Codec(TsError("invalid JPEG XS frame")))?
            .layout();
        if self.layout.is_some_and(|previous| previous != layout) {
            return bad("JPEG XS layout changed");
        }
        let ticks = u128::try_from(pts.ticks())
            .map_err(|_| SessionError::Codec(TsError("negative PTS")))?;
        let ticks = (ticks * 90_000 * u128::from(self.fps_den) + u128::from(self.fps_num) / 2)
            / u128::from(self.fps_num);
        let ticks =
            u64::try_from(ticks).map_err(|_| SessionError::Codec(TsError("PTS overflow")))?;
        self.pending
            .try_reserve(
                packet
                    .bytes()
                    .len()
                    .checked_mul(2)
                    .and_then(|n| n.checked_add(376))
                    .ok_or(SessionError::Codec(TsError("output size overflow")))?,
            )
            .map_err(|_| SessionError::Codec(TsError("allocation failed")))?;
        self.tables(layout)?;
        self.pes(packet.bytes(), ticks);
        self.layout = Some(layout);
        Ok(())
    }
    fn pending_output(&self) -> &[u8] {
        &self.pending
    }
    fn consume_output(&mut self, n: usize) {
        self.pending.drain(..n.min(self.pending.len()));
    }
    fn take_output(&mut self, into: &mut Vec<u8>) {
        into.append(&mut self.pending);
    }
    fn finish(self, pulse: Option<&dyn zencodec::Pulse>) -> Result<MuxFinish> {
        pulse.unwrap_or(&zencodec::NoPulse).check()?;
        Ok(MuxFinish::new(self.pending, vec![]))
    }
}
