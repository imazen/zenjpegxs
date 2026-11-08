//! Incremental slice reconstruction controls using the existing numerical body.
use super::*;
use crate::{ColourFormat, Encoder, EncoderConfig};
use alloc::vec;

#[test]
fn slice_reconstruction_needs_only_current_slice_and_two_previous_precincts() {
    for vertical in 0..=2 {
        for height in [4, 5, 17, 32, 33, 97] {
            for rct in [false, true] {
                let cfg = EncoderConfig {
                    width: 128,
                    height,
                    bit_depth: 8,
                    format: ColourFormat::Rgb,
                    color_transform: rct,
                    decom_v: vertical,
                    slice_height: 16,
                    bpp_numerator: 8,
                    slice_packetization: true,
                    threads: 1,
                    ..Default::default()
                };
                let mut encoder = Encoder::new(cfg.clone()).unwrap();
                let input = crate::test_input::TestInput::new(encoder.layout(), 19, false);
                let frame = encoder.encode(input.planes()).unwrap();
                assert_eq!(frame.data, input.oracle(&cfg));
                let expected = zenjpegxs_cref::decode(&frame.data, 1, false, 0, false, 7)
                    .unwrap()
                    .planes;
                let decoder = Decoder::new(
                    &frame.data,
                    DecoderConfig {
                        threads: 1,
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(decoder.header.cpih == 0 || decoder.rct_precinct);
                let pi = &decoder.pi;
                let mut dynamic = HeaderDynamic::default();
                header::get_header(
                    &mut BitReader::new(&frame.data),
                    &mut HeaderConst::default(),
                    &mut dynamic,
                )
                .unwrap();
                let mut coeff = Coefficients::metadata(pi).unwrap();
                coeff.data = zeros(coeff.stride * (pi.precincts_per_slice as usize + 2)).unwrap();
                let mut precincts: Vec<_> = (0..=pi.precincts_col_num)
                    .map(|_| DecPrecinct::new(pi).unwrap())
                    .collect();
                let mut state = Reconstruction::new(pi, decoder.rct_precinct).unwrap();
                let strides = decoder.layout.planes.map(|p| p.width as usize + 7);
                let mut pixels: [Vec<u8>; 4] = core::array::from_fn(|c| {
                    vec![0xa5; strides[c] * decoder.layout.planes[c].height as usize]
                });
                for (slice, packet) in frame.packets[1..].iter().enumerate() {
                    let first = slice * pi.precincts_per_slice as usize;
                    let count = (pi.precincts_line_num as usize - first)
                        .min(pi.precincts_per_slice as usize);
                    let offset = first - coeff.first_precinct;
                    let end = packet.end
                        - if slice + 1 == pi.slice_num as usize {
                            2
                        } else {
                            0
                        };
                    unpack_slice(
                        pi,
                        &dynamic,
                        slice,
                        &frame.data[packet.start..end],
                        &mut coeff.data[offset * coeff.stride..(offset + count) * coeff.stride],
                        coeff.stride,
                        &coeff.offsets,
                        &mut precincts,
                    )
                    .unwrap();
                    let [a, b, c, d] = pixels.each_mut().map(Vec::as_mut_slice);
                    decoder
                        .slices_range(
                            &coeff,
                            &dynamic,
                            slice,
                            slice + 1,
                            &mut Output::new(PlanesMut::U8([
                                (a, strides[0]),
                                (b, strides[1]),
                                (c, strides[2]),
                                (d, strides[3]),
                            ])),
                            &mut state,
                        )
                        .unwrap();
                    let next = first + count;
                    let retain = next.min(2);
                    let start = (next - retain - coeff.first_precinct) * coeff.stride;
                    coeff
                        .data
                        .copy_within(start..start + retain * coeff.stride, 0);
                    coeff.first_precinct = next - retain;
                }
                assert_eq!(pixels, expected, "V={vertical} H={height} RCT={rct}");
            }
        }
    }
}
