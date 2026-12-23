//! JPEG XS (ISO/IEC 21122) encoder and decoder in safe Rust.
//!
//! A port of SVT-JPEG-XS 0.10.0 that aims to produce byte-identical codestreams
//! and pixel-identical decodes. `PORTING.md` at the repository root maps every
//! module to its C source and names the differential gate that proves it.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![allow(clippy::too_many_arguments, clippy::needless_range_loop)]

extern crate alloc;

whereat::define_at_crate_info!();

// The test harness uses std even when exercising the no_std product path.
#[cfg(all(test, not(feature = "std")))]
extern crate std;

mod aligned;
mod binary_search;
mod dwt;
mod error;
mod execution;
mod idwt;
mod kernels;
mod mct;
mod nlt;
mod pack;
mod pi;
mod pi_enc;
mod profile;
mod quant;
mod rc;
mod reader;
mod types;
#[cfg(test)]
mod unary;
mod unpack;
mod v210;
#[cfg(all(test, not(zenjpegxs_internal_tests)))]
#[path = "v210_tests.rs"]
mod v210_tests;
mod weights;
mod writer;

mod decoder;
mod encode;
mod encoder;
mod encoding_options;
mod header;
mod image;
#[cfg(not(zenjpegxs_internal_tests))]
mod pixels;

pub use decoder::{
    DecodedInfo, Decoder, DecoderConfig, DecoderOutputFormat, PacketDecoder, PacketFramer,
    PacketKind,
};
pub use encode::{EncodeJob, Encoder, EncoderConfig};
pub use encoder::{EncodedFrame, EncoderSession, EncoderSessionConfig, PacketEncoder};
pub use encoding_options::{
    BitsPerPixel, ColorTransform, FrameRate, Level, LevelSelection, OutputBudget, Profile,
    ProfileSelection,
};
pub use error::{Error, Result};
pub use header::{FrameInfo, probe_frame};
pub use image::ImageRef;
pub use types::{
    ColourFormat, CpuProfile, ImageLayout, PlaneLayout, PlanesMut, PlanesRef, ProxyMode, QuantType,
    RateControl, SignHandling, VerticalPrediction,
};
pub use whereat::At;
pub use zenpixels;

#[cfg(test)]
mod oracle_config;
#[cfg(test)]
mod test_input;

#[cfg(test)]
mod encode_tests;
#[cfg(all(test, not(zenjpegxs_internal_tests)))]
mod image_tests;

/// Native frame and packet execution.
pub mod native {
    pub use crate::{
        Decoder, DecoderConfig, EncodedFrame, Encoder, EncoderSession, EncoderSessionConfig,
        ImageRef, PacketDecoder, PacketEncoder, PlanesMut, PlanesRef,
    };
}

/// Shared image contracts; native frame sessions remain available independently.
#[cfg(feature = "zencodec")]
pub mod codec;
