//! Changing-video packet pipeline control. Preparation and source I/O are untimed.
use jpeg_xs::raw::*;
use jpeg_xs::*;
use std::fs::File;
use std::io::BufReader;
#[path = "../../zenjpegxs/src/oracle_config.rs"]
mod oracle_config;
#[path = "support/streaming.rs"]
mod streaming;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert!(
        [8, 9, 10].contains(&args.len()),
        "input.y4m frames bpp threads cpus rounds pipeline|pipeline-c|pipeline-rust [period_ns] [decode_batch]"
    );
    let count: usize = args[2].parse().unwrap();
    let bpp_numerator: u32 = args[3].parse().unwrap();
    let threads: usize = args[4].parse().unwrap();
    assert!(
        count > 1 && threads == 4,
        "this cohort freezes four codec workers"
    );
    let cpus: Vec<usize> = args[5].split(',').map(|s| s.parse().unwrap()).collect();
    let _affinity = zenbench::platform::pin_current_thread(&cpus).unwrap();
    let rounds: usize = args[6].parse().unwrap();
    assert!(rounds >= count);
    let stage = args[7].as_str();
    let pacing_ns = args.get(8).map_or(0, |s| s.parse::<u64>().unwrap());
    let decode_batch = args.get(9).map_or(4, |s| s.parse::<usize>().unwrap());
    assert!(["pipeline", "pipeline-c", "pipeline-rust"].contains(&stage));
    let mut source = y4m::decode(BufReader::new(File::open(&args[1]).unwrap())).unwrap();
    assert_eq!(
        source.get_bit_depth(),
        8,
        "this cohort uses native eight-bit YUV planes"
    );
    let format = match source.get_colorspace() {
        y4m::Colorspace::C422 => ColourFormat::Yuv422,
        y4m::Colorspace::C444 => ColourFormat::Yuv444,
        y4m::Colorspace::C420
        | y4m::Colorspace::C420jpeg
        | y4m::Colorspace::C420mpeg2
        | y4m::Colorspace::C420paldv => ColourFormat::Yuv420,
        other => panic!("unsupported source colorspace {other:?}"),
    };
    let cfg = EncoderSessionConfig {
        width: source.get_width().try_into().unwrap(),
        height: source.get_height().try_into().unwrap(),
        format,
        bit_depth: 8,
        bpp_numerator,
        threads,
        color_transform: false,
        slice_packetization: true,
        ..Default::default()
    };
    let mut encoder = EncoderSession::new(cfg.clone()).unwrap();
    let layout = encoder.layout();
    let strides = layout.planes.map(|p| p.width);
    let mut inputs = Vec::with_capacity(count);
    let mut streams = Vec::with_capacity(count);
    let mut goldens = Vec::with_capacity(count);
    let mut different = false;
    for i in 0..count {
        let frame = source
            .read_frame()
            .expect("every requested source frame is required");
        let planes = [
            frame.get_y_plane().to_vec(),
            frame.get_u_plane().to_vec(),
            frame.get_v_plane().to_vec(),
            Vec::new(),
        ];
        if i > 0 {
            different |= planes != inputs[0];
        }
        let encoded = encoder
            .encode(PlanesRef::U8(core::array::from_fn(|c| {
                (planes[c].as_slice(), strides[c] as usize)
            })))
            .unwrap();
        let control = zenjpegxs_cref::encode(
            &oracle_config::c_config(&cfg, true, threads as u32),
            &planes,
            strides,
        )
        .unwrap();
        assert_eq!(encoded.data, control, "source frame {i} encoded bytes");
        let golden = zenjpegxs_cref::decode(&control, 1, false, 0, false, 7)
            .unwrap()
            .planes;
        inputs.push(planes);
        streams.push(encoded);
        goldens.push(golden);
    }
    assert!(
        different,
        "a changing-video cohort must contain different source frames"
    );
    let frames: Vec<_> = inputs
        .iter()
        .zip(&streams)
        .zip(&goldens)
        .map(|((input, stream), golden)| streaming::PipelineFrame {
            input,
            stream: &stream.data,
            ranges: &stream.packets,
            golden,
        })
        .collect();
    let rate = source.get_framerate();
    eprintln!(
        "source_frames={count} source_fps={}/{} native_format={format:?} replay_period_ns={pacing_ns} rust_decode_batch={decode_batch}; complete planes at arrival, bounded packet transport, one frame in flight",
        rate.num, rate.den
    );
    streaming::pipeline_latency(
        &frames,
        cfg,
        rounds,
        true,
        false,
        true,
        stage,
        pacing_ns,
        decode_batch,
    );
}
