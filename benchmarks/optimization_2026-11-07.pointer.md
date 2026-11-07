# Optimization evidence archive — 2026-11-07

The [comparison](performance_2026-11-07.md) and
[optimization record](optimization_2026-11-06.md) own the measured findings.
Generated traces, streams and binaries remain outside git.

Canonical directory, verified on 2026-11-07:

- tower: `/mnt/user/coefficient/output/zenjpegxs/optimization-2026-11-06/`
- r5900xt NFS view: `/mnt/tower/output/zenjpegxs/optimization-2026-11-06/`

`ARCHIVE.json` records 42,572 files and 6,848,859,700 bytes.
`SHA256SUMS` SHA-256:
`6a086ddf0553db8e39cdfda43a153860aef326c0a6fd19bdbfbbfe62870bd74e`.
The completed archiver hashes every selected file, checks for changes during
reading and rechecks directory membership. An independent manifest-hash check
and three deterministically sampled file checks also pass. Metadata excludes
the manifest/index/progress files and their partial counterparts, as listed in
`ARCHIVE.json`; this avoids self-referential checksums.

Required completed evidence:

| Directory | Coverage |
|---|---|
| `full-direct-v7/` | 468/468 timing configurations, 30 rounds per arm |
| `allocation-full-direct-decode/` | 468/468 configurations; 3,744 Heaptrack recordings; 1,872 zero-delta pairs |
| `locality-direct-decode/` | 7/7 matched ownership CPU/cache windows |
| `direct-final-profile-v2/` | 16/16 CPU, stall and IBS windows |
| `pilot-direct-decode-null-1/` | 4/4 same-executable repeat controls |
| `binaries/i270/zenjpegxs-optimize-20261106/source-snapshots/` | 56/56 source archives |
| `final-evidence/source-snapshots-final/` | 2/2 final source archives, through report commit ac8801ae |

The archive also retains native ARM/WASI/emulated validation binaries and logs,
the two current Coz recordings, input/build metadata, failed/partial attempts,
historical experiments, derived tables and profiling tools. Historical prototype
source candidates are not presented as verified source-to-executable mappings.
The frozen input source collection remains in the sibling
`performance-2026-11-06/` archive, whose hashes the final input audit verifies.

Measured native executable:
`f71e36fb3cfbea90bb9d93cee71bb1cbf071ef0cdc0309de78d484bc2d7d02db`.
Build source: `8c484bfc9d30188269d82684e57f65a6dad2c21c`.
Landed codec: `89a2227d37a34a674b33c01766e49efa211fa8d6`.

Resolve the current archive and verify its manifest with:

```sh
ssh r5900xt 'cat /mnt/tower/output/zenjpegxs/optimization-2026-11-06/ARCHIVE.json'
ssh r5900xt 'sha256sum /mnt/tower/output/zenjpegxs/optimization-2026-11-06/SHA256SUMS'
```

The archive command's complete stdout/stderr is outside the sealed directory:
`r5900xt:~/tmp/zenjpegxs-final-archive-20261107.log`, copied to the same path on
i270. It is excluded from the sealed data because it grows while hashing.

```text
run-heavy: done rc=0 150s | peak-RSS 0.21GiB | min-avail 48509MiB | peak-load 1.08
```
