set shell := ["bash", "-euo", "pipefail", "-c"]

check:
    df -h /home
    free -h
    mkdir -p "$HOME/tmp"
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo check --workspace 2>&1 | tee "$HOME/tmp/zenjpegxs-check.log"

fmt:
    cd rust && cargo fmt -p zenjpegxs -p zenjpegxs-cref
    cd tools/wasm-gate && cargo fmt

clippy:
    df -h /home
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo clippy --workspace --all-targets 2>&1 | tee "$HOME/tmp/zenjpegxs-clippy.log"

view-c path first="1" last="99999":
    python3 tools/view-c.py {{path}} {{first}} {{last}}

reference:
    scripts/fetch-reference.sh

verify-reference:
    python3 tools/verify-reference.py

oracle:
    df -h /home
    free -h
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo build -p zenjpegxs-cref 2>&1 | tee "$HOME/tmp/zenjpegxs-oracle.log"

identity suite="smoke" filter="":
    df -h /home
    free -h
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo run -p zenjpegxs --example identity -- {{suite}} '{{filter}}' 2>&1 | tee "$HOME/tmp/zenjpegxs-identity-{{suite}}.log"

test features="avx512":
    df -h /home
    free -h
    cd rust && TMPDIR="$HOME/tmp" XS_INCLUDE_UNDEFINED=0 XS_ONLY= flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo test --workspace --features '{{features}}' -- --nocapture 2>&1 | tee "$HOME/tmp/zenjpegxs-tests.log"

corruption mode="payload" count="4096":
    df -h /home
    free -h
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo run -p zenjpegxs --example corruption -- '{{mode}}' '{{count}}' 2>&1 | tee "$HOME/tmp/zenjpegxs-corruption-{{mode}}.log"

check-target target="wasm32-unknown-unknown":
    df -h /home
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo check -p zenjpegxs --lib --no-default-features --target '{{target}}' 2>&1 | tee "$HOME/tmp/zenjpegxs-check-{{target}}.log"

wasm-fixtures:
    mkdir -p /mnt/v/output/zenjpegxs/wasm-gate
    df -h /home
    cd rust && TMPDIR="$HOME/tmp" XS_EXPORT_FIXTURES=/mnt/v/output/zenjpegxs/wasm-gate flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo run -p zenjpegxs --example identity -- smoke 2>&1 | tee "$HOME/tmp/zenjpegxs-wasm-fixtures.log"

wasm-gate:
    df -h /home
    cd tools/wasm-gate && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo build --target wasm32-wasip1 2>&1 | tee "$HOME/tmp/zenjpegxs-wasm-build.log"
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- wasmtime --dir /mnt/v/output/zenjpegxs/wasm-gate tools/wasm-gate/target/wasm32-wasip1/debug/zenjpegxs-wasm-gate.wasm /mnt/v/output/zenjpegxs/wasm-gate 2>&1 | tee "$HOME/tmp/zenjpegxs-wasm-run.log"

wasm-simd:
    df -h /home
    cd tools/wasm-gate && TMPDIR="$HOME/tmp" CARGO_TARGET_DIR=target/simd128 RUSTFLAGS='-C target-feature=+simd128' flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo build --target wasm32-wasip1 2>&1 | tee "$HOME/tmp/zenjpegxs-wasm-simd-build.log"
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- wasmtime --dir /mnt/v/output/zenjpegxs/wasm-gate tools/wasm-gate/target/simd128/wasm32-wasip1/debug/zenjpegxs-wasm-gate.wasm /mnt/v/output/zenjpegxs/wasm-gate 2>&1 | tee "$HOME/tmp/zenjpegxs-wasm-simd-run.log"

sde sde:
    #!/usr/bin/env bash
    set -euo pipefail
    df -h /home
    export TMPDIR="$HOME/tmp"
    cd rust
    flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo test -p zenjpegxs --features avx512 --lib --no-run --message-format=json > "$HOME/tmp/zenjpegxs-sde-build.jsonl" 2> "$HOME/tmp/zenjpegxs-sde-build.log"
    xs_test_bin=$(python3 -c 'import json,sys; print(next(a["executable"] for l in sys.stdin if (a:=json.loads(l)).get("reason")=="compiler-artifact" and a.get("executable")))' < "$HOME/tmp/zenjpegxs-sde-build.jsonl")
    flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- '{{sde}}' -spr -- "$xs_test_bin" --nocapture 2>&1 | tee "$HOME/tmp/zenjpegxs-sde-tests.log"

sde-identity sde suite="smoke":
    df -h /home
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo build --release -p zenjpegxs --example identity --features avx512 2>&1 | tee "$HOME/tmp/zenjpegxs-sde-frame-build.log"
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- python3 tools/sde-identity.py '{{sde}}' rust/target/release/examples/identity '{{suite}}' 2>&1 | tee "$HOME/tmp/zenjpegxs-sde-identity-{{suite}}.log"

# determinate selects all stable C-oracle fixtures; all also runs four known-undefined cases.
special mode="determinate" filter="":
    #!/usr/bin/env bash
    set -euo pipefail
    case '{{mode}}' in determinate) xs_undefined=0;; all) xs_undefined=1;; *) exit 2;; esac
    df -h /home
    cd rust
    TMPDIR="$HOME/tmp" XS_INCLUDE_UNDEFINED="$xs_undefined" XS_ONLY='{{filter}}' flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo test -p zenjpegxs --test special_streams -- --nocapture 2>&1 | tee "$HOME/tmp/zenjpegxs-special-{{mode}}.log"
