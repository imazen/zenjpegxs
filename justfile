set shell := ["bash", "-euo", "pipefail", "-c"]

check:
    df -h /home
    free -h
    mkdir -p "$HOME/tmp"
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo check --workspace 2>&1 | tee "$HOME/tmp/zenjpegxs-check.log"

fmt:
    cd rust && cargo fmt -p zenjpegxs -p zenjpegxs-cref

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
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo test --workspace --features '{{features}}' -- --nocapture 2>&1 | tee "$HOME/tmp/zenjpegxs-tests.log"

corruption mode="payload" count="4096":
    df -h /home
    free -h
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo run -p zenjpegxs --example corruption -- '{{mode}}' '{{count}}' 2>&1 | tee "$HOME/tmp/zenjpegxs-corruption-{{mode}}.log"

check-target target="wasm32-unknown-unknown":
    df -h /home
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo check -p zenjpegxs --lib --no-default-features --target '{{target}}' 2>&1 | tee "$HOME/tmp/zenjpegxs-check-{{target}}.log"
