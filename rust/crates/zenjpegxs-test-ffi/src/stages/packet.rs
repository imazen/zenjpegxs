//! Private C transport: decode each complete slice as compressed input arrives.
//! Frame-sized pixel storage implements C's eventual get_frame ownership model;
//! compressed input is retained only to the current bounded header/slice unit.
#![forbid(unsafe_code)]
use crate::{
    DecoderConfig, Error, PacketDecoder, PacketFramer, PacketKind, PlanesMut, header,
    reader::BitReader,
};

pub(super) struct PacketInput {
    framer: PacketFramer,
    decoder: PacketDecoder,
    pub(super) bytes: [Vec<u8>; 4],
    pub(super) words: [Vec<u16>; 4],
    pub(super) complete: bool,
    pub(super) malformed_lcod: bool,
    malformed_remaining: usize,
}
impl PacketInput {
    pub(super) fn new(input: &[u8], config: DecoderConfig) -> crate::error::Result<Self> {
        let mut constant = header::HeaderConst::default();
        let mut dynamic = header::HeaderDynamic::default();
        let mut r = BitReader::new(input);
        header::get_header(&mut r, &mut constant, &mut dynamic)?;
        let decoder = PacketDecoder::new(&input[..r.offset as usize], config)?;
        let layout = decoder.layout();
        let mut bytes: [Vec<u8>; 4] = Default::default();
        let mut words: [Vec<u16>; 4] = Default::default();
        for c in 0..layout.plane_count as usize {
            let len = layout.planes[c].width as usize * layout.planes[c].height as usize;
            if layout.bit_depth <= 8 {
                bytes[c] = crate::unpack::zeros(len)?;
            } else {
                words[c] = crate::unpack::zeros(len)?;
            }
        }
        Ok(Self {
            framer: PacketFramer::new(dynamic.lcod as usize),
            decoder,
            bytes,
            words,
            complete: false,
            malformed_lcod: (dynamic.lcod as usize) < r.offset as usize,
            malformed_remaining: dynamic.lcod as usize,
        })
    }
    pub(super) fn push(&mut self, input: &[u8]) -> crate::error::Result<(usize, bool)> {
        self.complete = false;
        // Preserve the original C error-frame contract for an Lcod shorter than
        // its header: consume exactly Lcod bytes, queue an error, never stall.
        if self.malformed_lcod {
            let used = input.len().min(self.malformed_remaining);
            self.malformed_remaining -= used;
            self.complete = self.malformed_remaining == 0;
            return Ok((used, self.complete));
        }
        let mut used = 0;
        while used < input.len() {
            let n = self.framer.feed(&input[used..])?;
            used += n;
            if let Some((kind, packet)) = self.framer.packet() {
                match kind {
                    PacketKind::Header => self.decoder.start_frame(packet)?,
                    PacketKind::Slice { last } => {
                        let layout = self.decoder.layout();
                        let rows = self.decoder.rows();
                        macro_rules! decode {
                            ($storage:ident,$variant:ident) => {{
                                let mut c = 0;
                                let views = self.$storage.each_mut().map(|p| {
                                    let w = layout.planes[c].width as usize;
                                    let r = &rows[c];
                                    c += 1;
                                    (&mut p[r.start as usize * w..r.end as usize * w], w)
                                });
                                super::api::packet_slice_called();
                                let done = self
                                    .decoder
                                    .decode_packet_raw(packet, PlanesMut::$variant(views))?;
                                if done != last {
                                    return crate::error::located(Error::InvalidBitstream);
                                }
                            }};
                        }
                        if layout.bit_depth <= 8 {
                            decode!(bytes, U8);
                        } else {
                            decode!(words, U16);
                        }
                        self.complete = last;
                    }
                }
                self.framer.advance()?;
                if self.complete {
                    return Ok((used, true));
                }
            } else if n == 0 {
                return crate::error::located(Error::InvalidBitstream);
            }
        }
        Ok((used, false))
    }
}
