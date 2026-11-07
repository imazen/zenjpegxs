# Changelog

## [Unreleased]

### QUEUED BREAKING CHANGES

- None; the crate is unpublished and its initial API is under development.

### Added

- Reusable encoded frame buffers through `Encoder::encode_into`, sharing the existing strided encoder and clearing output lengths on errors.
- Parity-gated isolated CPU/memory/heap profiling and optional Coz frame progress points, with attune/assembly attribution (caeab2c9).
- Representative real-image input preparation and persistent C/Rust frame benchmarks (fca15b25, 3b9f2756, 5bf4a902).

- Safe Rust JPEG XS encoder/decoder translation targeting SVT-JPEG-XS 0.10.0 (a06ed320).
- Scoped slice workers and persistent RCT/DWT state (b2766e2c, 1bb889fd, 31d30bea).
- C byte/pixel gates, native ARM and WASI execution, and AVX-512 emulation (e63aeaa1).
- Special-stream regressions for full/partial Sd tails at vertical levels 0/1/2 (71d0b4dd).

### Fixed

- Initialize every retained worker scheduler and join worker teardown, preventing late TLS registration and incomplete session cleanup.

- Reconstruct independent slice row spans in the retained decoder pool, including coupled RCT components and delayed IDWT boundaries.

- Retain decoder frame/reconstruction arenas and consolidate entropy storage, eliminating measured one-core steady-state allocation while preserving changed-frame/error recovery (34c1b5d1).
- Compacted WGT indexing for missing 4:2:0 bands (da50b61d).
- Sd component-count validation and whole-frame output alignment (ebd00207).
- Oracle allocation geometry for subsampled Sd components (5951ea68).
- Correct final Sd precinct reconstruction in the explicitly patched C oracle and Rust, replacing the four formerly unstable oracle cases with strict default identity checks (71d0b4dd).
- Reconstruct every raw Sd row in serial, parallel and slice-overlap output, using an explicit second C oracle correction and 176-case special gate (10edbb5b).
- Cover per-precinct RCT alongside raw alpha, extending the strict special gate to 200/200 on x86 and native ARM (6fe05494).
