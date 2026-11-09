// Append this test to current-upstream src/dwt.rs, before the DWT correction.
#[cfg(test)]
#[test]
fn reference_inverse_witness() {
    let mut out=[0;4];
    inverse_2d(2,2,&[1],&[-1],&[1],&[-1],&mut out).unwrap();
    assert_eq!(out,[0,0,1,0]);
}
