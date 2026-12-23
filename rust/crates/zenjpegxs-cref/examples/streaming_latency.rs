//! Same-input C/Rust packet latency control. Setup and file I/O are untimed.
use std::time::Instant;
#[path = "support/streaming.rs"]
mod streaming;
use jpeg_xs::raw::*;
use jpeg_xs::*;
use streaming::*;
use zenjpegxs_cref as _;
#[path = "../../zenjpegxs/src/oracle_config.rs"]
mod oracle_config;
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert!(
        [8, 9, 10].contains(&args.len()),
        "input.rgb width height bpp threads cpus rounds [separate|shared|shared-calls|shared-yield] [all|pipeline|pipeline-c|pipeline-rust]"
    );
    let shared = args.get(8).is_some_and(|s| s != "separate");
    let calls = args.get(8).is_some_and(|s| s == "shared-calls");
    let cooperative = args.get(8).is_some_and(|s| s == "shared-yield");
    let stage = args.get(9).map_or("all", String::as_str);
    assert!(["all", "pipeline", "pipeline-c", "pipeline-rust"].contains(&stage));
    if let Some(mode) = args.get(8) {
        assert!(["shared", "shared-calls", "shared-yield", "separate"].contains(&mode.as_str()));
    }
    let width: u32 = args[2].parse().unwrap();
    let height: u32 = args[3].parse().unwrap();
    let bpp: u32 = args[4].parse().unwrap();
    let threads: u32 = args[5].parse().unwrap();
    assert!(
        [1, 4].contains(&threads),
        "this benchmark freezes one/four-worker configurations"
    );
    let rounds: usize = args[7].parse().unwrap();
    assert!(rounds > 0);
    assert!(
        !shared || calls || threads > 1,
        "endpoint-scoped shared pools need at least two workers"
    );
    let cpus: Vec<usize> = args[6].split(',').map(|s| s.parse().unwrap()).collect();
    let _affinity = zenbench::platform::pin_current_thread(&cpus).unwrap();
    let raw = std::fs::read(&args[1]).unwrap();
    let pixels = width as usize * height as usize;
    assert_eq!(raw.len(), pixels * 3);
    let input: [Vec<u8>; 4] = core::array::from_fn(|c| {
        if c < 3 {
            raw.as_chunks::<3>().0.iter().map(|p| p[c]).collect()
        } else {
            Vec::new()
        }
    });
    let pointers = input.each_ref().map(|p| p.as_ptr());
    let lengths = input.each_ref().map(|p| u32::try_from(p.len()).unwrap());
    let strides = [width, width, width, 0];
    let rust_config = EncoderSessionConfig {
        width,
        height,
        format: ColourFormat::Rgb,
        bit_depth: 8,
        bpp_numerator: bpp,
        threads: threads as usize,
        color_transform: true,
        slice_packetization: true,
        ..Default::default()
    };
    let config = oracle_config::c_config(&rust_config, true, threads);
    let mut capacity = 0;
    let mut error = 0;
    let c = CEncoder(unsafe { xs_bench_encoder_new(config.as_ptr(), &mut capacity, &mut error) });
    assert_eq!(error, 0);
    assert!(!c.0.is_null());
    let mut cbytes = vec![0; capacity as usize];
    let mut encoder = EncoderSession::new(rust_config.clone()).unwrap();
    let mut reference: Option<(Vec<u8>, Vec<std::ops::Range<usize>>)> = None;
    for round in 0..if stage == "all" { rounds + 2 } else { 2 } {
        for arm in if round % 2 == 0 {
            ["C", "Rust"]
        } else {
            ["Rust", "C"]
        } {
            let mut times = Vec::with_capacity(height.div_ceil(16) as usize + 1);
            let mut ranges = Vec::with_capacity(height.div_ceil(16) as usize + 1);
            let mut rustbytes = Vec::with_capacity(capacity as usize);
            let start = Instant::now();
            if arm == "C" {
                assert_eq!(
                    unsafe {
                        xs_bench_send_picture(
                            c.0,
                            pointers.as_ptr(),
                            lengths.as_ptr(),
                            strides.as_ptr(),
                            cbytes.as_mut_ptr(),
                            capacity,
                        )
                    },
                    0
                );
                loop {
                    let (mut offset, mut used, mut last) = (0, 0, 0);
                    assert_eq!(
                        unsafe {
                            xs_bench_get_packet(
                                c.0,
                                &mut offset,
                                &mut used,
                                &mut last,
                                cbytes.as_mut_ptr(),
                            )
                        },
                        0
                    );
                    times.push(start.elapsed().as_nanos());
                    ranges.push(offset as usize..(offset + used) as usize);
                    let range = ranges.last().unwrap();
                    rustbytes.extend_from_slice(&cbytes[range.clone()]);
                    if last != 0 {
                        break;
                    }
                }
            } else {
                let mut session = encoder
                    .packets(PlanesRef::U8(core::array::from_fn(|c| {
                        (input[c].as_slice(), strides[c] as usize)
                    })))
                    .unwrap();
                while let Some(packet) = session.next_packet().unwrap() {
                    times.push(start.elapsed().as_nanos());
                    let at = rustbytes.len();
                    rustbytes.extend_from_slice(packet);
                    ranges.push(at..rustbytes.len());
                }
            }
            let bytes = &rustbytes;
            if let Some((expected, packets)) = &reference {
                assert!(
                    bytes == expected,
                    "byte mismatch: lengths {} / {}, first differing byte {:?}",
                    bytes.len(),
                    expected.len(),
                    bytes.iter().zip(expected).position(|(a, b)| a != b)
                );
                assert_eq!(&ranges, packets);
            } else {
                reference = Some((bytes.to_vec(), ranges.clone()));
            }
            if round >= 2 {
                println!(
                    "{{\"round\":{},\"arm\":\"{}\",\"threads\":{},\"width\":{},\"height\":{},\"bpp\":{},\"packet_count\":{},\"header_ns\":{},\"first_slice_ns\":{},\"final_packet_ns\":{}}}",
                    round - 2,
                    arm,
                    threads,
                    width,
                    height,
                    bpp,
                    times.len(),
                    times[0],
                    times[1],
                    times.last().unwrap()
                );
            }
        }
    }
    let (stream, ranges) = reference.unwrap();
    if stage == "all" {
        decoder_latency(&stream, &ranges, width, height, threads, rounds);
    }
    let golden = zenjpegxs_cref::decode(&stream, 1, false, 0, false, 7)
        .unwrap()
        .planes;
    pipeline_latency(
        &[PipelineFrame {
            input: &input,
            stream: &stream,
            ranges: &ranges,
            golden: &golden,
        }],
        rust_config,
        rounds,
        shared,
        calls,
        cooperative,
        stage,
        0,
        4,
    );
}

fn decoder_latency(
    stream: &[u8],
    ranges: &[std::ops::Range<usize>],
    width: u32,
    height: u32,
    threads: u32,
    rounds: usize,
) {
    // C dispatch pointers are process-global: scalar golden construction must
    // precede the timed all-CPU decoder's initialization.
    let golden = zenjpegxs_cref::decode(stream, 1, false, 0, false, 7)
        .unwrap()
        .planes;
    let mut error = 0;
    let c = CDecoder(unsafe {
        xs_bench_packet_decoder_new(stream.as_ptr(), stream.len(), threads, &mut error)
    });
    assert_eq!(error, 0);
    assert!(!c.0.is_null());
    let header = &stream[ranges[0].clone()];
    let mut decoder = PacketDecoder::new(
        header,
        DecoderConfig {
            threads: threads as usize,
            ..Default::default()
        },
    )
    .unwrap();
    let layout = decoder.layout();
    let strides = layout.planes.map(|p| p.width + 7);
    let mut cpixels: [Vec<u8>; 4] = core::array::from_fn(|i| {
        vec![0xa5; strides[i] as usize * layout.planes[i].height as usize]
    });
    let mut rpixels = cpixels.clone();
    let lengths = cpixels.each_ref().map(|p| u32::try_from(p.len()).unwrap());
    let pointers = cpixels.each_mut().map(|p| p.as_mut_ptr());
    for pacing_ns in [0u64, 16_666_666] {
        for round in 0..rounds + 2 {
            for arm in if round % 2 == 0 {
                ["C", "Rust"]
            } else {
                ["Rust", "C"]
            } {
                let start = Instant::now();
                let mut first_rows = None;
                let mut last_input = 0;
                let mut i = 0;
                while i < ranges.len() {
                    let n = if arm == "Rust" && i > 1 {
                        (threads as usize).min(ranges.len() - i)
                    } else {
                        1
                    };
                    let mut packets = [&[][..]; 4];
                    for j in i..i + n {
                        let due = std::time::Duration::from_nanos(
                            (pacing_ns as u128 * j as u128 / (ranges.len() - 1) as u128) as u64,
                        );
                        if let Some(wait) = due.checked_sub(start.elapsed())
                            && !wait.is_zero()
                        {
                            std::thread::sleep(wait);
                        }
                        if j + 1 == ranges.len() {
                            last_input = start.elapsed().as_nanos();
                        }
                        let packet = &stream[ranges[j].clone()];
                        packets[j - i] = packet;
                        if arm == "C" {
                            let mut used = 0;
                            assert_eq!(
                                unsafe {
                                    xs_bench_decode_packet(
                                        c.0,
                                        packet.as_ptr(),
                                        u32::try_from(packet.len()).unwrap(),
                                        u32::from(j + 1 == ranges.len()),
                                        pointers.as_ptr(),
                                        lengths.as_ptr(),
                                        strides.as_ptr(),
                                        &mut used,
                                    )
                                },
                                0
                            );
                            assert_eq!(used as usize, packet.len());
                        }
                    }
                    if arm == "Rust" {
                        if i == 0 {
                            decoder.start_frame(packets[0]).unwrap();
                        } else {
                            let rows = decoder.rows_for_packets(n).unwrap();
                            let mut c = 0;
                            let views = rpixels.each_mut().map(|p| {
                                let stride = strides[c] as usize;
                                let r = &rows[c];
                                c += 1;
                                (
                                    &mut p[r.start as usize * stride..r.end as usize * stride],
                                    stride,
                                )
                            });
                            let done = decoder
                                .decode_packets_raw(&packets[..n], PlanesMut::U8(views))
                                .unwrap();
                            assert_eq!(done, i + n == ranges.len());
                            if first_rows.is_none() && rows.iter().any(|r| !r.is_empty()) {
                                first_rows = Some(start.elapsed().as_nanos());
                            }
                        }
                    }
                    i += n;
                }
                let final_rows = start.elapsed().as_nanos();
                assert!(
                    if arm == "C" { &cpixels } else { &rpixels } == &golden,
                    "decoded frame differs from independent scalar C pixels"
                );
                if round >= 2 {
                    println!(
                        "{{\"stage\":\"decode\",\"round\":{},\"arm\":\"{}\",\"threads\":{},\"width\":{},\"height\":{},\"pacing_ns\":{},\"first_rows_ns\":{},\"last_input_ns\":{},\"final_rows_ns\":{},\"final_after_last_ns\":{}}}",
                        round - 2,
                        arm,
                        threads,
                        width,
                        height,
                        pacing_ns,
                        first_rows.map_or_else(|| "null".into(), |v| v.to_string()),
                        last_input,
                        final_rows,
                        final_rows - last_input
                    );
                }
            }
        }
    }
}
