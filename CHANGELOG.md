# Changelog

## [Unreleased]

### QUEUED BREAKING CHANGES

- None; the crate is unpublished and its initial API is under development.

### Added

- Safe Rust JPEG XS encoder/decoder translation targeting SVT-JPEG-XS 0.10.0 (a06ed320).
- Scoped slice workers and persistent RCT/DWT state (b2766e2c, 1bb889fd, 31d30bea).
- C byte/pixel gates, native ARM and WASI execution, and AVX-512 emulation (e63aeaa1).
- Explicit failing diagnostics for four undefined C colour-transform tails (ccafdac6).

### Fixed

- Compacted WGT indexing for missing 4:2:0 bands (da50b61d).
- Sd component-count validation and whole-frame output alignment (ebd00207).
- Oracle allocation geometry for subsampled Sd components (5951ea68).
