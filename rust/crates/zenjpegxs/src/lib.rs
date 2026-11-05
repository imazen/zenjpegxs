//! JPEG XS (ISO/IEC 21122) encoder and decoder in safe Rust.
//!
//! A port of SVT-JPEG-XS 0.10.0 that aims to produce byte-identical codestreams
//! and pixel-identical decodes. `PORTING.md` at the repository root maps every
//! module to its C source and names the differential gate that proves it.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![allow(clippy::too_many_arguments, clippy::needless_range_loop)]

extern crate alloc;

mod error;
mod kernels;
mod pi;
mod reader;
mod types;
mod writer;

mod decoder;
mod encoder;
mod header;

pub use decoder::{DecodedInfo, Decoder, DecoderConfig};
pub use encoder::{EncodedFrame, Encoder, EncoderConfig};
pub use error::Error;
pub use header::{FrameInfo, probe_frame};
pub use types::{
    ColourFormat, CpuProfile, ImageLayout, PlaneLayout, PlanesMut, PlanesRef, ProxyMode,
    QuantType, RateControl, SignHandling, VerticalPrediction,
};
