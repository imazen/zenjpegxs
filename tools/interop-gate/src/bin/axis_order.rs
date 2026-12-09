//! A minimal integer-lifting witness, run against the unmodified published crate.
#![forbid(unsafe_code)]
use serde_json::json;

fn inverse_pair(low: i32, high: i32) -> [i32; 2] {
    let even = low - ((high + 1) >> 1);
    [even, high + even]
}

fn main() {
    let input = [0, 0, 1, 0];
    // For two samples, forward 5/3 is h=b-a, l=a+((h+1)>>1).
    // Vertical columns: (0,1)->(1,1), (0,0)->(0,0).
    // Horizontal rows: (1,0)->(1,-1), for both low and high rows.
    let normative = [1, -1, 1, -1]; // LL, HL, LH, HH, one sample each.
    let (mut ll, mut hl, mut lh, mut hh) = ([0], [0], [0], [0]);
    oxideav_jpeg_xs::dwt::forward_2d(2, 2, &input, &mut ll, &mut hl, &mut lh, &mut hh).unwrap();
    let published_coefficients = [ll[0], hl[0], lh[0], hh[0]];
    assert_eq!(published_coefficients, [1, 0, 1, -1]);
    assert_ne!(published_coefficients, normative);

    // Inverse reverses the pass order: horizontal, then vertical.
    let low = inverse_pair(normative[0], normative[1]);
    let high = inverse_pair(normative[2], normative[3]);
    let left = inverse_pair(low[0], high[0]);
    let right = inverse_pair(low[1], high[1]);
    let canonical = [left[0], right[0], left[1], right[1]];
    assert_eq!(canonical, input);
    let mut published_output = [0; 4];
    oxideav_jpeg_xs::dwt::inverse_2d(
        2,
        2,
        &normative[0..1],
        &normative[1..2],
        &normative[2..3],
        &normative[3..4],
        &mut published_output,
    )
    .unwrap();
    assert_eq!(published_output, [0, -1, 2, 0]);
    let mut self_roundtrip = [0; 4];
    oxideav_jpeg_xs::dwt::inverse_2d(2, 2, &ll, &hl, &lh, &hh, &mut self_roundtrip).unwrap();
    assert_eq!(self_roundtrip, input);
    println!(
        "{}",
        json!({"scope":"published oxideav-jpegxs 0.0.9 integer 2D lifting order witness; not a performance test",
            "input":input,"normative_vertical_then_horizontal_coefficients":normative,
            "published_coefficients":published_coefficients,
            "normative_inverse":canonical,"published_inverse_of_normative_coefficients":published_output,
            "published_self_roundtrip":self_roundtrip})
    );
}
