# Pinned MTL oracle build

`tools/build-mtl-oracle.py output --c-prefix sdk_prefix` prepares and builds
MTL 26.09 (`9762c314ed24bd628d3f808b95a94c3aa8525723`), DPDK 26.07 and the
SDK's JPEG XS plugin in isolated directories. `--prepare-only` stops after
source/dependency preparation; `--resume` preserves attempt logs and continues.
`--install-prefix` selects an explicit private local installation path.

The builder applies the nine DPDK patches shipped by this exact MTL source.
MTL uses Clang with its existing warning-as-error policy, plus the explicit
release-only debug-counter reference patch in `reference/mtl-patches`.
Development packages are extracted privately. No host package repair, NIC
configuration or hugepage reservation is performed.

The generic DPDK CPU target enables ring and stack mempool drivers. MTL requests
stack operations by default. Keep the installed DPDK plugins under a private
local path: its loader rejects world-writable ancestors, including ordinary
shared artifact storage. Source/build artifacts can remain in shared storage.

The successful complete build records source/archive/patch hashes, commands,
private runtime paths and a builder hash in `progress.json`. Ryzen 9 5900XT,
2026-11-09:

```text
run-heavy: done rc=0 28s | peak-RSS 0.25GiB | min-avail 47894MiB | peak-load 1.51
```

Compilation alone does not establish codec callbacks, transport or latency.
The separate [loopback gate](README.md) owns that execution evidence.
