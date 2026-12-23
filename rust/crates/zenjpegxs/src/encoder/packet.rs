//! Ordered pull packet encoding with explicit output backpressure.
use super::*;
use whereat::ResultAtExt as _;

/// A borrowed pull encoder. Each call releases one header or slice packet.
/// Slice work is prefetched in bounded batches of at most the configured workers.
/// Dropping it cancels the current frame and returns scratch storage to the encoder.
pub struct PacketEncoder<'a> {
    encoder: &'a mut EncoderSession,
    input: PlanesRef<'a>,
    scratch: Option<EncoderScratch>,
    packet: Vec<u8>,
    next: usize,
    failed: bool,
    batch_start: usize,
    batch_end: usize,
}
impl<'a> PacketEncoder<'a> {
    pub(super) fn new(encoder: &'a mut EncoderSession, input: PlanesRef<'a>) -> Result<Self> {
        if encoder.config.lossless {
            return crate::error::located(Error::BadParameter);
        }
        let packed = encoder.config.format == ColourFormat::PackedYuv444OrRgb;
        if matches!(input, PlanesRef::U8(_)) != (encoder.config.bit_depth <= 8) {
            return crate::error::located(Error::BadParameter);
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
        let workers = encoder
            .config
            .threads
            .max(1)
            .min(encoder.pi.slice_num as usize);
        while scratch.contexts.len() < workers {
            scratch
                .contexts
                .try_reserve(1)
                .map_err(|_| whereat::at!(Error::OutOfMemory))?;
            scratch
                .contexts
                .push(EncodeWorker::new(&encoder.pi, &encoder.config)?);
        }
        encoder.frame_tag = encoder.frame_tag.wrapping_add(1);
        for context in &mut scratch.contexts[..workers] {
            if let Some(dwt) = &mut context.dwt {
                dwt.begin_frame(encoder.frame_tag, encoder.msb_mask);
            }
        }
        let packet = core::mem::take(&mut encoder.packet_scratch);
        Ok(Self {
            encoder,
            input,
            scratch: Some(scratch),
            packet,
            next: 0,
            failed: false,
            batch_start: 0,
            batch_end: 0,
        })
    }
    /// Produce the next ordered packet, or `None` after the final slice.
    ///
    /// The returned bytes remain valid until the next mutable call. Holding the
    /// packet applies backpressure: no later slice is computed in that interval.
    pub fn next_packet(&mut self) -> Result<Option<&[u8]>> {
        if self.failed {
            return crate::error::located(Error::EncodeFrame);
        }
        let slice = match self.next.checked_sub(1) {
            None => {
                self.next = 1;
                return Ok(Some(&self.encoder.header));
            }
            Some(s) if s == self.encoder.pi.slice_num as usize => return Ok(None),
            Some(s) => s,
        };
        let result = if slice >= self.batch_end {
            self.pack(slice).at()
        } else {
            Ok(())
        };
        if let Err(e) = result {
            self.failed = true;
            return Err(e);
        }
        self.next += 1;
        let offset = self.encoder.slice_sizes[self.batch_start..slice]
            .iter()
            .map(|&v| v as usize)
            .sum::<usize>();
        Ok(Some(
            &self.packet[offset..offset + self.encoder.slice_sizes[slice] as usize],
        ))
    }
    fn pack(&mut self, slice: usize) -> Result<()> {
        let encoder = &*self.encoder;
        let scratch = self.scratch.as_mut().unwrap();
        if slice == 0 && encoder.config.cpu_profile == CpuProfile::LowCpu {
            while scratch.low_cpu.len() < encoder.pi.comps_num as usize {
                scratch
                    .low_cpu
                    .try_reserve(1)
                    .map_err(|_| whereat::at!(Error::OutOfMemory))?;
                scratch.low_cpu.push(LowCpuContext::new(&encoder.pi)?);
            }
            if scratch.low_coeff.is_none() {
                scratch.low_coeff = Some(ComponentCoefficients::new(&encoder.pi, &encoder.pe)?);
            }
            scratch
                .workers
                .run(encoder.config.threads.max(1), Error::EncodeFrame, || {
                    encoder.dwt_components(
                        &self.input,
                        0,
                        &mut scratch.low_cpu,
                        &mut scratch.low_coeff.as_mut().unwrap().data,
                        encoder.config.threads > 1,
                    )
                })?;
        }
        // Release the first slice without waiting for a parallel batch.
        // Later batches use the complete worker budget for sustained throughput.
        let count = if slice == 0 {
            1
        } else {
            encoder
                .config
                .threads
                .max(1)
                .min(encoder.pi.slice_num as usize - slice)
        };
        let size = encoder.slice_sizes[slice..slice + count]
            .iter()
            .map(|&v| v as usize)
            .sum();
        resize(&mut self.packet, size)?;
        self.packet.fill(0);
        let EncoderScratch {
            workers,
            contexts,
            lengths,
            low_coeff,
            ..
        } = scratch;
        // Keep a fixed pool budget for a short final batch. Resizing the pool
        // there would join/recreate workers twice per subsequent frame.
        let pool_threads = if slice == 0 {
            1
        } else {
            encoder
                .config
                .threads
                .max(1)
                .min(encoder.pi.slice_num as usize)
        };
        workers.run(pool_threads, Error::EncodeFrame, || {
            encoder.encode_jobs(
                &self.input,
                slice,
                &mut self.packet,
                &mut lengths[..count],
                &mut contexts[..count],
                low_coeff.as_ref(),
            )
        })?;
        self.batch_start = slice;
        self.batch_end = slice + count;
        Ok(())
    }
}
impl Drop for PacketEncoder<'_> {
    fn drop(&mut self) {
        self.encoder.scratch = self.scratch.take();
        self.encoder.packet_scratch = core::mem::take(&mut self.packet);
    }
}
