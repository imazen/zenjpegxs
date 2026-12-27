//! Memcheck diagnostic: exercise worker creation/joining without codec math,
//! frames, C calls or the FFI boundary. This is not a codec correctness test.
#![forbid(unsafe_code)]

whereat::define_at_crate_info!();

#[cfg(test)]
use jpeg_xs::Decoder;
#[cfg(test)]
use jpeg_xs::raw::EncoderSession;

#[allow(dead_code)]
#[path = "../src/error.rs"]
mod error;
#[allow(dead_code)]
#[path = "../src/execution.rs"]
mod execution;

fn main() {
    let pools: usize = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "256".into())
        .parse()
        .expect("pool count");
    for _ in 0..pools {
        let mut workers = execution::Workers::default();
        for _ in 0..2 {
            workers
                .run(5, error::Error::BadParameter, || {
                    assert_eq!(execution::join(|| 17, || 23), (17, 23));
                    Ok(())
                })
                .expect("pool control");
        }
    }
}
