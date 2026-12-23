//! Shared packet benchmark transport. All scalar C goldens must be prepared
//! before initializing these all-CPU C sessions (dispatch pointers are global).
use super::oracle_config;
use jpeg_xs::raw::*;
use jpeg_xs::*;
use std::{ffi::c_void, time::Instant};

pub(super) struct PipelineFrame<'a> {
    pub input: &'a [Vec<u8>; 4],
    pub stream: &'a [u8],
    pub ranges: &'a [std::ops::Range<usize>],
    pub golden: &'a [Vec<u8>; 4],
}
unsafe extern "C" {
    pub(super) fn xs_bench_encoder_new(
        v: *const u32,
        capacity: *mut u32,
        error: *mut i32,
    ) -> *mut c_void;
    pub(super) fn xs_bench_encoder_free(ctx: *mut c_void);
    pub(super) fn xs_bench_packet_decoder_new(
        stream: *const u8,
        len: usize,
        threads: u32,
        error: *mut i32,
    ) -> *mut c_void;
    pub(super) fn xs_bench_decoder_free(ctx: *mut c_void);
    pub(super) fn xs_bench_decode_packet(
        ctx: *mut c_void,
        packet: *const u8,
        len: u32,
        last: u32,
        planes: *const *mut u8,
        lengths: *const u32,
        strides: *const u32,
        used: *mut u32,
    ) -> i32;
    pub(super) fn xs_bench_send_picture(
        ctx: *mut c_void,
        planes: *const *const u8,
        lengths: *const u32,
        strides: *const u32,
        out: *mut u8,
        capacity: u32,
    ) -> i32;
    pub(super) fn xs_bench_get_packet(
        ctx: *mut c_void,
        offset: *mut u32,
        used: *mut u32,
        last: *mut u32,
        base: *mut u8,
    ) -> i32;
}
pub(super) struct CEncoder(pub(super) *mut c_void);
impl Drop for CEncoder {
    fn drop(&mut self) {
        unsafe { xs_bench_encoder_free(self.0) }
    }
}
pub(super) struct CDecoder(pub(super) *mut c_void);
impl Drop for CDecoder {
    fn drop(&mut self) {
        unsafe { xs_bench_decoder_free(self.0) }
    }
}
#[allow(clippy::too_many_arguments)]
pub(super) fn pipeline_latency(
    frames: &[PipelineFrame<'_>],
    cfg: EncoderSessionConfig,
    rounds: usize,
    shared: bool,
    calls: bool,
    cooperative: bool,
    stage: &str,
    pacing_ns: u64,
    decode_batch: usize,
) {
    assert!(!frames.is_empty());
    assert!((1..=4).contains(&decode_batch));
    assert!(
        pacing_ns == 0 || stage != "pipeline",
        "paced C/Rust arms run separately"
    );
    let (width, height, bpp, threads) =
        (cfg.width, cfg.height, cfg.bpp_numerator, cfg.threads as u32);
    let stream = frames[0].stream;
    let ranges = frames[0].ranges;
    let config = oracle_config::c_config(&cfg, true, threads);
    let (mut capacity, mut error) = (0, 0);
    let c = CEncoder(unsafe { xs_bench_encoder_new(config.as_ptr(), &mut capacity, &mut error) });
    assert_eq!(error, 0);
    assert!(!c.0.is_null());
    let d = CDecoder(unsafe {
        xs_bench_packet_decoder_new(stream.as_ptr(), stream.len(), threads, &mut error)
    });
    assert_eq!(error, 0);
    assert!(!d.0.is_null());
    let mut cbytes = vec![0; capacity as usize];
    let mut encoder = EncoderSession::new(cfg).unwrap();
    let layout = encoder.layout();
    let instrides = layout.planes.map(|p| p.width);
    let strides = layout.planes.map(|p| p.width + 7);
    let mut cpixels: [Vec<u8>; 4] = core::array::from_fn(|c| {
        vec![0xa5; strides[c] as usize * layout.planes[c].height as usize]
    });
    let outs = cpixels.each_mut().map(|p| p.as_mut_ptr());
    let outlens = cpixels.each_ref().map(|p| u32::try_from(p.len()).unwrap());
    // Rust endpoints share threads+1 reusable transport buffers.
    // There is at most one frame in flight, and the producer waits for final rows.
    let host = if shared {
        Some(
            rayon_core::ThreadPoolBuilder::new()
                .num_threads(threads as usize)
                .build()
                .unwrap(),
        )
    } else {
        None
    };
    std::thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::sync_channel::<(Vec<u8>, Option<(Instant, usize)>)>(
            threads as usize + 1,
        );
        let (recycle, mut recycled) =
            std::sync::mpsc::sync_channel::<Vec<u8>>(threads as usize + 1);
        let (done, mut completed) = std::sync::mpsc::sync_channel(1);
        let (started, startup) = std::sync::mpsc::sync_channel(1);
        let max_packet = frames
            .iter()
            .flat_map(|f| f.ranges)
            .map(|r| r.len())
            .max()
            .unwrap();
        let rpixels = cpixels.clone();
        let host_ref = host.as_ref();
        let consumer = scope.spawn(move || {
            let consume = move || {
                let mut decoder = PacketDecoder::new(
                    &stream[ranges[0].clone()],
                    DecoderConfig {
                        threads: threads as usize,
                        ..Default::default()
                    },
                )
                .unwrap();
                started.send(()).unwrap();
                let mut pixels = rpixels;
                let mut batch: Vec<Vec<u8>> = Vec::with_capacity(threads as usize);
                while let Ok((bytes, frame_start)) = receive.recv() {
                    let (start, frame_index) = frame_start.expect("frame begins with a header");
                    let ranges = frames[frame_index].ranges;
                    let rust_golden = frames[frame_index].golden;
                    decoder.start_frame(&bytes).unwrap();
                    recycle.send(bytes).unwrap();
                    let mut first = None;
                    let mut at = 1;
                    while at < ranges.len() {
                        let n = if at == 1 {
                            1
                        } else {
                            (threads as usize).min(decode_batch).min(ranges.len() - at)
                        };
                        batch.clear();
                        for _ in 0..n {
                            let (bytes, frame_start) = queue_recv(&receive, cooperative).unwrap();
                            assert!(frame_start.is_none());
                            batch.push(bytes);
                        }
                        let rows = decoder.rows_for_packets(n).unwrap();
                        let mut c = 0;
                        let views = pixels.each_mut().map(|p| {
                            let stride = strides[c] as usize;
                            let r = &rows[c];
                            c += 1;
                            (
                                &mut p[r.start as usize * stride..r.end as usize * stride],
                                stride,
                            )
                        });
                        let last = {
                            let mut packets = [&[][..]; 4];
                            for (i, bytes) in batch.iter().enumerate() {
                                packets[i] = bytes;
                            }
                            let decoder = &mut decoder;
                            let packets = &packets[..n];
                            let operation =
                                move || decoder.decode_packets_raw(packets, PlanesMut::U8(views));
                            if calls && let Some(pool) = host_ref {
                                pool.install(operation).unwrap()
                            } else {
                                operation().unwrap()
                            }
                        };
                        if first.is_none() {
                            first = Some(start.elapsed().as_nanos());
                        }
                        if last {
                            let elapsed = start.elapsed().as_nanos();
                            assert!(pixels == *rust_golden);
                            done.send((first.unwrap(), elapsed)).unwrap();
                        }
                        for bytes in batch.drain(..) {
                            recycle.send(bytes).unwrap();
                        }
                        at += n;
                    }
                }
            };
            if !calls && let Some(pool) = host_ref {
                pool.install(consume)
            } else {
                consume()
            }
        });
        startup.recv().unwrap();
        let mut buffers: Vec<Vec<u8>> = (0..threads + 1)
            .map(|_| Vec::with_capacity(max_packet))
            .collect();
        let mut epoch = Instant::now();
        for round in 0..rounds + 2 {
            if round == 2 {
                epoch = Instant::now();
            }
            let due = if round >= 2 && pacing_ns > 0 {
                let due = epoch
                    + std::time::Duration::from_nanos(
                        pacing_ns.checked_mul((round - 2) as u64).unwrap(),
                    );
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                }
                Some(due)
            } else {
                None
            };
            let frame_index = round.saturating_sub(2) % frames.len();
            let frame = &frames[frame_index];
            let (input, stream, ranges, golden) =
                (frame.input, frame.stream, frame.ranges, frame.golden);
            let ins = input.each_ref().map(|p| p.as_ptr());
            let inlens = input.each_ref().map(|p| u32::try_from(p.len()).unwrap());
            for arm in if round % 2 == 0 {
                ["C", "Rust"]
            } else {
                ["Rust", "C"]
            } {
                if (stage == "pipeline-c" && arm != "C")
                    || (stage == "pipeline-rust" && arm != "Rust")
                {
                    continue;
                }
                let requested = Instant::now();
                let arrival_lateness =
                    due.map_or(0, |due| requested.saturating_duration_since(due).as_nanos());
                if arm == "C" {
                    let start = requested;
                    let mut first_slice = 0;
                    let mut count = 0;
                    assert_eq!(
                        unsafe {
                            xs_bench_send_picture(
                                c.0,
                                ins.as_ptr(),
                                inlens.as_ptr(),
                                instrides.as_ptr(),
                                cbytes.as_mut_ptr(),
                                capacity,
                            )
                        },
                        0
                    );
                    loop {
                        let (mut offset, mut len, mut last) = (0, 0, 0);
                        assert_eq!(
                            unsafe {
                                xs_bench_get_packet(
                                    c.0,
                                    &mut offset,
                                    &mut len,
                                    &mut last,
                                    cbytes.as_mut_ptr(),
                                )
                            },
                            0
                        );
                        if count == 1 {
                            first_slice = start.elapsed().as_nanos();
                        }
                        assert!(
                            cbytes[offset as usize..(offset + len) as usize]
                                == stream[ranges[count].clone()],
                            "C pipeline packet differs from frozen bytes"
                        );
                        let mut used = 0;
                        assert_eq!(
                            unsafe {
                                xs_bench_decode_packet(
                                    d.0,
                                    cbytes.as_ptr().wrapping_add(offset as usize),
                                    len,
                                    last,
                                    outs.as_ptr(),
                                    outlens.as_ptr(),
                                    strides.as_ptr(),
                                    &mut used,
                                )
                            },
                            0
                        );
                        assert_eq!(used, len);
                        count += 1;
                        if last != 0 {
                            break;
                        }
                    }
                    let elapsed = start.elapsed().as_nanos();
                    assert_eq!(count, ranges.len());
                    assert!(cpixels == *golden);
                    if round >= 2 {
                        println!(
                            "{{\"stage\":\"pipeline\",\"rust_shared_pool\":{},\"rust_pool_calls\":{},\"rust_pool_yield\":{},\"round\":{},\"sequence_frame\":{},\"arm\":\"C\",\"threads\":{},\"width\":{},\"height\":{},\"bpp\":{},\"first_slice_ns\":{},\"first_rows_ns\":null,\"final_rows_ns\":{},\"pacing_ns\":{},\"arrival_lateness_ns\":{},\"deadline_lateness_ns\":{}}}",
                            shared,
                            calls,
                            cooperative,
                            round - 2,
                            frame_index,
                            threads,
                            width,
                            height,
                            bpp,
                            first_slice,
                            elapsed,
                            pacing_ns,
                            arrival_lateness,
                            if pacing_ns > 0 {
                                (elapsed + arrival_lateness).saturating_sub(pacing_ns as u128)
                            } else {
                                0
                            }
                        );
                    }

                    continue;
                }

                let encoder = &mut encoder;
                let buffers = &mut buffers;
                let recycled = &mut recycled;
                let completed = &mut completed;
                let send = &send;
                let mut produce = move || {
                    let start = requested;
                    let mut first_slice = 0;
                    let mut count = 0;
                    let mut session = encoder
                        .packets(PlanesRef::U8(core::array::from_fn(|c| {
                            (input[c].as_slice(), instrides[c] as usize)
                        })))
                        .unwrap();
                    while let Some(packet) =
                        pooled_next(if calls { host_ref } else { None }, &mut session).unwrap()
                    {
                        if count == 1 {
                            first_slice = start.elapsed().as_nanos();
                        }
                        assert!(
                            packet == &stream[ranges[count].clone()],
                            "Rust pipeline packet differs from frozen bytes"
                        );
                        let mut bytes = buffers
                            .pop()
                            .unwrap_or_else(|| queue_recv(recycled, cooperative).unwrap());
                        bytes.clear();
                        bytes.extend_from_slice(packet);
                        send.send((
                            bytes,
                            if count == 0 {
                                Some((start, frame_index))
                            } else {
                                None
                            },
                        ))
                        .unwrap();
                        count += 1;
                    }
                    let (first, elapsed) = queue_recv(completed, cooperative).unwrap();
                    assert_eq!(count, ranges.len());
                    if round >= 2 {
                        println!(
                            "{{\"stage\":\"pipeline\",\"rust_shared_pool\":{},\"rust_pool_calls\":{},\"rust_pool_yield\":{},\"round\":{},\"sequence_frame\":{},\"arm\":\"Rust\",\"threads\":{},\"width\":{},\"height\":{},\"bpp\":{},\"first_slice_ns\":{},\"first_rows_ns\":{},\"final_rows_ns\":{},\"pacing_ns\":{},\"arrival_lateness_ns\":{},\"deadline_lateness_ns\":{}}}",
                            shared,
                            calls,
                            cooperative,
                            round - 2,
                            frame_index,
                            threads,
                            width,
                            height,
                            bpp,
                            first_slice,
                            first,
                            elapsed,
                            pacing_ns,
                            arrival_lateness,
                            if pacing_ns > 0 {
                                (elapsed + arrival_lateness).saturating_sub(pacing_ns as u128)
                            } else {
                                0
                            }
                        );
                    }
                };
                if !calls && let Some(pool) = host_ref {
                    pool.install(produce)
                } else {
                    produce()
                }
            }
        }
        drop(send);
        consumer.join().unwrap();
    });
}

// Keep channel waits outside the shared pool so all workers remain available
// for codec jobs. Both endpoints enter it only for individual codec calls.
fn pooled_next<'s>(
    pool: Option<&rayon_core::ThreadPool>,
    session: &'s mut PacketEncoder<'_>,
) -> Result<Option<&'s [u8]>> {
    if let Some(pool) = pool {
        pool.install(move || session.next_packet())
    } else {
        session.next_packet()
    }
}

fn queue_recv<T>(
    receiver: &std::sync::mpsc::Receiver<T>,
    cooperative: bool,
) -> std::result::Result<T, std::sync::mpsc::RecvError> {
    if !cooperative {
        return receiver.recv();
    }
    loop {
        match receiver.try_recv() {
            Ok(value) => return Ok(value),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err(std::sync::mpsc::RecvError);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                if !matches!(rayon_core::yield_now(), Some(rayon_core::Yield::Executed)) {
                    std::thread::yield_now();
                }
            }
        }
    }
}
