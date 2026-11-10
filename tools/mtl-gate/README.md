# MTL transport interoperability control

The actual pinned MTL 26.09 ST2110-22 pipeline and SDK JPEG XS plugin run over
kernel-socket UDP loopback. C and the private Rust frame bridge use the same
transport and plugin. The plugin's availability callbacks feed actual Rust
encode/decode calls; the test is independent of the FFmpeg/GStreamer frontends.

`just mtl-oracle output c_prefix` builds private DPDK/MTL/plugin installations.
The [build record](BUILD.md) covers source preparation and compiler controls.
MTL is pinned at `9762c314ed24bd628d3f808b95a94c3aa8525723`; DPDK is 26.07 with
the nine patches shipped in that MTL source. Archive and patch hashes are kept
in the build receipt. Development packages are extracted privately. DPDK uses
its generic CPU target and the ring/stack mempool drivers; no hardware PMD is
enabled. MTL builds with Clang and its unchanged warning-as-error policy, with
one explicit release debug-counter reference patch. Install under a private
local prefix: DPDK refuses plugin paths below world-writable directories.

`just mtl-test mtl framework media_binary fresh_output` exercises all nine
advertised progressive formats. A named `cases` subset is explicit. Inputs have
four changed/repeated 192×128 frames at 4 bpp; this exceeds the transport's
unchanged minimum codestream size. Each backend must reproduce native pixel
controls and transport the exact native codestream bytes in a separate bypass
run. Ten-bit MSB carrier samples and expected pixels are converted explicitly
from the same native LSB control.

`libmtl-nohuge` is an explicit test-only EAL argument interposer. It refuses PCI
devices, removes in-memory hugepage options and selects `--no-huge`,
`--no-shconf`, no telemetry and a 256 MiB allocation request. Runtime files go
under the caller's disk-backed scratch directory. Both backends use this same
control. No NIC binding, hugepage reservation or installed system library is
changed. It does not qualify hardware DPDK transport or network latency.

All nine formats pass both pixel and codestream controls for C and Rust:
36 transport processes, each carrying four frames. The 18 Rust processes record
72 encoder calls and 36 decoder calls; codestream bypass intentionally uses no
decoder. See the [receipt](../../benchmarks/mtl_interop_2026-11-09.json).

The kernel-loopback logs preserve MTL's loopback NUMA fallback and early
session-type diagnostic; neither prevents frame delivery. These generated
controls do not replace original NIC-backed sample tests. Interlaced, lossless,
configuration rejection, stalls and latency controls remain separate.
