//! Pull packet prototype: no computation of later slices before output release.
use super::*;

struct PacketEncoder<'a> {
    encoder: &'a mut Encoder,
    input: PlanesRef<'a>,
    scratch: Option<EncoderScratch>,
    packet: Vec<u8>,
    next: usize,
    failed: bool,
}
impl<'a> PacketEncoder<'a> {
    fn new(encoder: &'a mut Encoder, input: PlanesRef<'a>) -> Result<Self> {
        if encoder.config.lossless {
            return Err(Error::BadParameter);
        }
        let packed = encoder.config.format == ColourFormat::PackedYuv444OrRgb;
        if matches!(input, PlanesRef::U8(_)) != (encoder.config.bit_depth <= 8) {
            return Err(Error::BadParameter);
        }
        for c in 0..if packed {
            1
        } else {
            encoder.pi.comps_num as usize
        } {
            input.check(
                c,
                encoder.pi.components[c].width,
                encoder.pi.components[c].height,
                packed,
            )?;
        }
        let mut scratch = match encoder.scratch.take() {
            Some(s) => s,
            None => EncoderScratch::new(&encoder.pi)?,
        };
        if scratch.contexts.is_empty() {
            scratch
                .contexts
                .try_reserve(1)
                .map_err(|_| Error::OutOfMemory)?;
            scratch
                .contexts
                .push(EncodeWorker::new(&encoder.pi, &encoder.config)?);
        }
        encoder.frame_tag = encoder.frame_tag.wrapping_add(1);
        if let Some(dwt) = &mut scratch.contexts[0].dwt {
            dwt.begin_frame(encoder.frame_tag);
        }
        Ok(Self {
            encoder,
            input,
            scratch: Some(scratch),
            packet: Vec::new(),
            next: 0,
            failed: false,
        })
    }
    fn next_packet(&mut self) -> Result<Option<&[u8]>> {
        if self.failed {
            return Err(Error::EncodeFrame);
        }
        let slice = match self.next.checked_sub(1) {
            None => {
                self.next = 1;
                return Ok(Some(&self.encoder.header));
            }
            Some(s) if s == self.encoder.pi.slice_num as usize => return Ok(None),
            Some(s) => s,
        };
        let result = self.pack(slice);
        if let Err(e) = result {
            self.failed = true;
            return Err(e);
        }
        self.next += 1;
        Ok(Some(&self.packet))
    }
    fn pack(&mut self, slice: usize) -> Result<()> {
        let encoder = &*self.encoder;
        let scratch = self.scratch.as_mut().unwrap();
        if slice == 0 && encoder.config.cpu_profile == CpuProfile::LowCpu {
            while scratch.low_cpu.len() < encoder.pi.comps_num as usize {
                scratch
                    .low_cpu
                    .try_reserve(1)
                    .map_err(|_| Error::OutOfMemory)?;
                scratch.low_cpu.push(LowCpuContext::new(&encoder.pi)?);
            }
            if scratch.low_coeff.is_none() {
                scratch.low_coeff = Some(ComponentCoefficients::new(&encoder.pi, &encoder.pe)?);
            }
            encoder.dwt_components(
                &self.input,
                0,
                &mut scratch.low_cpu,
                &mut scratch.low_coeff.as_mut().unwrap().data,
                false,
            )?;
        }
        resize(&mut self.packet, encoder.slice_sizes[slice] as usize)?;
        self.packet.fill(0);
        let actual = encoder.encode_slice(
            &self.input,
            slice,
            &mut self.packet,
            scratch.low_coeff.as_ref(),
            &mut scratch.contexts[0],
        )?;
        self.packet.truncate(actual);
        Ok(())
    }
}
impl Drop for PacketEncoder<'_> {
    fn drop(&mut self) {
        self.encoder.scratch = self.scratch.take();
    }
}

#[test]
fn pull_packets_match_c_and_aborted_frame_reuse() {
    for profile in [CpuProfile::LowLatency, CpuProfile::LowCpu] {
        for v in 0..=2 {
            for depth in [8, 12] {
                for rate in [
                    RateControl::PerPrecinct,
                    RateControl::PerPrecinctMovePadding,
                    RateControl::PerSlice,
                    RateControl::PerSliceMaxRate,
                ] {
                    let cfg = EncoderConfig {
                        width: 128,
                        height: 97,
                        bit_depth: depth,
                        format: ColourFormat::Rgb,
                        cpu_profile: profile,
                        color_transform: profile == CpuProfile::LowLatency,
                        decom_v: v,
                        slice_height: 16,
                        bpp_numerator: 8,
                        rate_control: rate,
                        slice_packetization: true,
                        threads: 1,
                        ..Default::default()
                    };
                    let mut encoder = Encoder::new(cfg.clone()).unwrap();
                    for seed in [19, 23, 19] {
                        let input =
                            crate::test_input::TestInput::new(encoder.layout(), seed, false);
                        let expected = input.oracle(&cfg);
                        {
                            let mut aborted =
                                PacketEncoder::new(&mut encoder, input.planes()).unwrap();
                            assert!(aborted.next_packet().unwrap().is_some());
                            assert!(aborted.next_packet().unwrap().is_some());
                        }
                        let mut stream = PacketEncoder::new(&mut encoder, input.planes()).unwrap();
                        let mut bytes = Vec::new();
                        let mut packets = 0;
                        while let Some(p) = stream.next_packet().unwrap() {
                            bytes.extend_from_slice(p);
                            packets += 1;
                        }
                        assert!(stream.next_packet().unwrap().is_none());
                        assert_eq!(packets, stream.encoder.pi.slice_num as usize + 1);
                        assert_eq!(
                            bytes, expected,
                            "profile={profile:?} V={v} depth={depth} rate={rate:?} seed={seed}"
                        );
                    }
                }
            }
        }
    }
}
