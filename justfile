set shell := ["bash", "-euo", "pipefail", "-c"]

heavy_runner := env_var_or_default("RUN_HEAVY", "run-heavy")

check:
    df -h /home
    free -h
    mkdir -p "$HOME/tmp"
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo check --workspace 2>&1 | tee "$HOME/tmp/zenjpegxs-check.log"

fmt:
    cd rust && cargo fmt -p jpeg-xs -p zenjpegxs-cref -p zenjpegxs-test-ffi -p jpegxs-cli
    cd tools/wasm-gate && cargo fmt

clippy:
    df -h /home
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo clippy --workspace --all-targets 2>&1 | tee "$HOME/tmp/zenjpegxs-clippy.log"

streaming-latency-build:
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --release -p zenjpegxs-cref --example streaming_latency

streaming-video output frames="60":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/fetch-streaming-video.py '{{output}}' --frames '{{frames}}'

sequence-latency-build:
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --release -p zenjpegxs-cref --example sequence_latency

sequence-latency binary input frames bpp threads cpus rounds stage output period="0":
    test ! -e '{{output}}'
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- '{{binary}}' '{{input}}' '{{frames}}' '{{bpp}}' '{{threads}}' '{{cpus}}' '{{rounds}}' '{{stage}}' '{{period}}' > '{{output}}' 2>&1

sequence-cohort binary input output cpus="2,3,4,5":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-sequence-cohort.py '{{binary}}' '{{input}}' '{{output}}' --cpus '{{cpus}}'

streaming-test:
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo test -p jpeg-xs --all-targets

streaming-latency binary input width height bpp threads cpus rounds output runtime="separate" stage="all":
    test ! -e '{{output}}'
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- '{{binary}}' '{{input}}' '{{width}}' '{{height}}' '{{bpp}}' '{{threads}}' '{{cpus}}' '{{rounds}}' '{{runtime}}' '{{stage}}' > '{{output}}' 2>&1

streaming-perf binary input width height bpp threads cpus rounds output runtime="shared" stage="pipeline-rust":
    test ! -e '{{output}}.log' && test ! -e '{{output}}.perf'
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- sudo -n perf stat -e task-clock,cycles,instructions,context-switches,branches,branch-misses,cache-misses -o '{{output}}.perf' -- '{{binary}}' '{{input}}' '{{width}}' '{{height}}' '{{bpp}}' '{{threads}}' '{{cpus}}' '{{rounds}}' '{{runtime}}' '{{stage}}' > '{{output}}.log' 2>&1

gstreamer-test gst framework fixtures output mode="progressive":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/test-gstreamer-oracle.py '{{gst}}' '{{framework}}' '{{fixtures}}' '{{output}}' --mode '{{mode}}'

gstreamer-oracle output c_prefix:
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/build-gstreamer-oracle.py '{{output}}' --c-prefix '{{c_prefix}}'

mtl-oracle output c_prefix options="":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/build-mtl-oracle.py '{{output}}' --c-prefix '{{c_prefix}}' {{options}}

mtl-test mtl framework media output cases="":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/test-mtl-oracle.py '{{mtl}}' '{{framework}}' '{{media}}' '{{output}}' {{if cases == "" { "" } else { "--cases '" + cases + "'" }}}

framework-test oracle media output cases="":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/test-framework-oracle.py '{{oracle}}' '{{media}}' '{{output}}' {{if cases == "" { "" } else { "--cases '" + cases + "'" }}}

framework-oracle output rust_library:
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/build-framework-oracle.py '{{output}}' --rust-library '{{rust_library}}'

media-reference:
    scripts/fetch-media-deps.sh

media-test:
    cd tools/media-gate && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo test

container-live media oracle fixture output:
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/test-container-live.py '{{media}}' '{{oracle}}' '{{fixture}}' '{{output}}'

media-build:
    cd tools/media-gate && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --release

view-c path first="1" last="99999":
    python3 tools/view-c.py {{path}} {{first}} {{last}}

reference:
    scripts/fetch-reference.sh

verify-reference:
    python3 tools/verify-reference.py

# Run only on an idle eligible host. The filter makes Rust coverage explicit.
upstream-rust output features="" filter="*Rust*":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-upstream-tests.py '{{output}}' --features '{{features}}' --filter '{{filter}}' 2>&1 | tee '{{output}}.log'

upstream-rust-checked output features="" filter="*Rust*":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-upstream-tests.py '{{output}}' --features '{{features}}' --filter '{{filter}}' --memcheck 2>&1 | tee '{{output}}.log'

upstream-rust-apps output features="" filter="*Rust*":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-upstream-tests.py '{{output}}' --features '{{features}}' --filter '{{filter}}' --apps 2>&1 | tee '{{output}}.log'

upstream-fuzz-replay binary output input="--self-test":
    test ! -e '{{output}}'
    mkdir -p '{{output}}'
    TMPDIR="$HOME/tmp" XS_RUST_RECEIPT='{{output}}/receipt.json' flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- '{{binary}}' '{{input}}' 2>&1 | tee '{{output}}/replay.log'

# Strict acceptance gate; unknown cases, missing receipts and skips fail closed.
upstream-parity output features="":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-upstream-tests.py '{{output}}' --features '{{features}}' --require-parity 2>&1 | tee '{{output}}.log'

upstream-coverage inventory results output:
    python3 tools/upstream-tests/coverage.py '{{inventory}}' '{{output}}' --rust-xml '{{results}}'

upstream-evidence-tests:
    python3 tools/upstream-tests/test_coverage.py

upstream-oomify build output:
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/upstream-tests/run_oomify.py '{{build}}' '{{output}}' 2>&1 | tee '{{output}}.log'

upstream-oomify-trace run backend index output kind="encoder":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/upstream-tests/debug_oomify.py '{{run}}' '{{backend}}' '{{index}}' '{{output}}' --kind '{{kind}}' 2>&1 | tee '{{output}}.wrapper.log'

upstream-test-source-check:
    python3 tools/upstream-tests/source_lock.py reference/SVT-JPEG-XS

upstream-test-source-candidate output:
    python3 tools/upstream-tests/source_lock.py reference/SVT-JPEG-XS --write-candidate '{{output}}'

upstream-test-review reference revision output:
    python3 tools/upstream-tests/source_lock.py '{{reference}}' --revision '{{revision}}' --write-candidate '{{output}}'

upstream-rust-test binary output filter="*Rust*":
    test ! -e '{{output}}.xml' && test ! -e '{{output}}.log'
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- '{{binary}}' '--gtest_filter={{filter}}' '--gtest_output=xml:{{output}}.xml' 2>&1 | tee '{{output}}.log'

upstream-rust-memcheck binary output filter="*Rust*":
    test ! -e '{{output}}.xml' && test ! -e '{{output}}.log' && test ! -e '{{output}}-memcheck.log'
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- valgrind --error-exitcode=99 --track-origins=yes --leak-check=full --show-leak-kinds=all --errors-for-leak-kinds=definite,indirect --error-limit=no '--log-file={{output}}-memcheck.log' '{{binary}}' '--gtest_filter={{filter}}' '--gtest_output=xml:{{output}}.xml' 2>&1 | tee '{{output}}.log'

memcheck-pool-control output pools="256":
    test ! -e '{{output}}.log' && test ! -e '{{output}}-memcheck.log'
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --release -p jpeg-xs --example runtime_pool_control
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- valgrind --error-exitcode=99 --leak-check=full --show-leak-kinds=all --errors-for-leak-kinds=definite,indirect '--log-file={{output}}-memcheck.log' rust/target/release/examples/runtime_pool_control '{{pools}}' 2>&1 | tee '{{output}}.log'

memcheck-dispatch-control library output repetitions="4096":
    test ! -e '{{output}}'
    mkdir -p '{{output}}'
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- c++ -O2 -std=c++17 tools/upstream-tests/dispatch-control.cc '{{library}}' -ldl -lpthread -lm -o '{{output}}/control' 2>&1 | tee '{{output}}/build.log'
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- valgrind --error-exitcode=99 --leak-check=full --show-leak-kinds=all --errors-for-leak-kinds=definite,indirect '--log-file={{output}}/memcheck.log' '{{output}}/control' '{{repetitions}}' 2>&1 | tee '{{output}}/run.log'

oracle:
    df -h /home
    free -h
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build -p zenjpegxs-cref 2>&1 | tee "$HOME/tmp/zenjpegxs-oracle.log"

identity suite="smoke" filter="":
    df -h /home
    free -h
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo run -p jpeg-xs --example identity -- {{suite}} '{{filter}}' 2>&1 | tee "$HOME/tmp/zenjpegxs-identity-{{suite}}.log"

test features="avx512":
    df -h /home
    free -h
    cd rust && TMPDIR="$HOME/tmp" XS_ONLY= flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo test --workspace --features '{{features}}' -- --nocapture 2>&1 | tee "$HOME/tmp/zenjpegxs-tests.log"

corruption mode="payload" count="4096":
    df -h /home
    free -h
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo run -p jpeg-xs --example corruption -- '{{mode}}' '{{count}}' 2>&1 | tee "$HOME/tmp/zenjpegxs-corruption-{{mode}}.log"

check-target target="wasm32-unknown-unknown":
    df -h /home
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo check -p jpeg-xs --lib --no-default-features --target '{{target}}' 2>&1 | tee "$HOME/tmp/zenjpegxs-check-{{target}}.log"

wasm-fixtures:
    mkdir -p /mnt/v/output/zenjpegxs/wasm-gate
    df -h /home
    cd rust && TMPDIR="$HOME/tmp" XS_EXPORT_FIXTURES=/mnt/v/output/zenjpegxs/wasm-gate flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo run -p jpeg-xs --example identity -- smoke 2>&1 | tee "$HOME/tmp/zenjpegxs-wasm-fixtures.log"

wasm-gate:
    df -h /home
    cd tools/wasm-gate && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --target wasm32-wasip1 2>&1 | tee "$HOME/tmp/zenjpegxs-wasm-build.log"
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- wasmtime --dir /mnt/v/output/zenjpegxs/wasm-gate tools/wasm-gate/target/wasm32-wasip1/debug/zenjpegxs-wasm-gate.wasm /mnt/v/output/zenjpegxs/wasm-gate 2>&1 | tee "$HOME/tmp/zenjpegxs-wasm-run.log"

# Reuse the C byte/pixel fixtures in a capped target runtime container.
cross-runtime target fixtures output:
    ZENJPEGXS_RUNTIME_FIXTURES='{{fixtures}}' TMPDIR="$HOME/tmp" CROSS_CONTAINER_OPTS='--memory=12g --memory-swap=12g --cpus=4 --cpu-shares=256' flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cross run --locked --manifest-path tools/wasm-gate/Cargo.toml --target '{{target}}' -- '{{fixtures}}' 2>&1 | tee '{{output}}'

wasm-simd:
    df -h /home
    cd tools/wasm-gate && TMPDIR="$HOME/tmp" CARGO_TARGET_DIR=target/simd128 RUSTFLAGS='-C target-feature=+simd128' flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --target wasm32-wasip1 2>&1 | tee "$HOME/tmp/zenjpegxs-wasm-simd-build.log"
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- wasmtime --dir /mnt/v/output/zenjpegxs/wasm-gate tools/wasm-gate/target/simd128/wasm32-wasip1/debug/zenjpegxs-wasm-gate.wasm /mnt/v/output/zenjpegxs/wasm-gate 2>&1 | tee "$HOME/tmp/zenjpegxs-wasm-simd-run.log"

sde sde:
    #!/usr/bin/env bash
    set -euo pipefail
    df -h /home
    export TMPDIR="$HOME/tmp"
    cd rust
    flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo test -p jpeg-xs --features avx512 --lib --no-run --message-format=json > "$HOME/tmp/zenjpegxs-sde-build.jsonl" 2> "$HOME/tmp/zenjpegxs-sde-build.log"
    xs_test_bin=$(python3 -c 'import json,sys; print(next(a["executable"] for l in sys.stdin if (a:=json.loads(l)).get("reason")=="compiler-artifact" and a.get("executable")))' < "$HOME/tmp/zenjpegxs-sde-build.jsonl")
    flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- '{{sde}}' -spr -- "$xs_test_bin" --nocapture 2>&1 | tee "$HOME/tmp/zenjpegxs-sde-tests.log"

sde-identity sde suite="smoke":
    df -h /home
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --release -p jpeg-xs --example identity --features avx512 2>&1 | tee "$HOME/tmp/zenjpegxs-sde-frame-build.log"
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/sde-identity.py '{{sde}}' rust/target/release/examples/identity '{{suite}}' 2>&1 | tee "$HOME/tmp/zenjpegxs-sde-identity-{{suite}}.log"

# Both names select every fixture; retained for existing validation commands.
special mode="all" filter="":
    #!/usr/bin/env bash
    set -euo pipefail
    case '{{mode}}' in determinate|all) ;; *) exit 2;; esac
    df -h /home
    cd rust
    TMPDIR="$HOME/tmp" XS_ONLY='{{filter}}' flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo test -p jpeg-xs --test special_streams -- --nocapture 2>&1 | tee "$HOME/tmp/zenjpegxs-special-{{mode}}.log"

# Run the actual special-stream test executable under Memcheck, including the C oracle.
memcheck-special log_dir filter="":
    #!/usr/bin/env bash
    set -euo pipefail
    export TMPDIR="$HOME/tmp"
    mkdir -p '{{log_dir}}'
    xs_log_dir=$(cd '{{log_dir}}' && pwd)
    for xs_log_name in build.jsonl build.log unit.log memcheck.log; do
        if test -e "$xs_log_dir/$xs_log_name"; then
            echo "Choose a new log directory to preserve existing results" >&2
            exit 2
        fi
    done
    cd rust
    flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo test -p jpeg-xs --test special_streams --no-run --message-format=json > "$xs_log_dir/build.jsonl" 2> "$xs_log_dir/build.log"
    xs_test_bin=$(python3 -c 'import json,sys; print(next(a["executable"] for l in sys.stdin if (a:=json.loads(l)).get("reason")=="compiler-artifact" and a.get("executable") and a["target"]["name"]=="special_streams"))' < "$xs_log_dir/build.jsonl")
    XS_ONLY='{{filter}}' flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- valgrind --error-exitcode=99 --track-origins=yes --leak-check=full --show-leak-kinds=all --errors-for-leak-kinds=definite,indirect --error-limit=no "--log-file=$xs_log_dir/memcheck.log" "$xs_test_bin" --nocapture > "$xs_log_dir/unit.log" 2>&1

# Distinguish libtest startup/shutdown allocations from codec allocations.
memcheck-runtime log_dir:
    #!/usr/bin/env bash
    set -euo pipefail
    export TMPDIR="$HOME/tmp"
    mkdir -p '{{log_dir}}'
    xs_log_dir=$(cd '{{log_dir}}' && pwd)
    if test -e "$xs_log_dir/runtime-control" || test -e "$xs_log_dir/memcheck.log"; then
        echo "Choose a new log directory to preserve existing results" >&2
        exit 2
    fi
    flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- rustc --test --edition 2024 -C debuginfo=2 tools/memcheck-runtime-control.rs -o "$xs_log_dir/runtime-control" > "$xs_log_dir/build.log" 2>&1
    flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- valgrind --error-exitcode=99 --leak-check=full --show-leak-kinds=all --errors-for-leak-kinds=definite,indirect "--log-file=$xs_log_dir/memcheck.log" "$xs_log_dir/runtime-control" > "$xs_log_dir/unit.log" 2>&1

# Check the recorded PID and artifacts, then update durable progress.
memcheck-status log_dir:
    python3 tools/memcheck-status.py '{{log_dir}}'

performance-build:
    cd rust && cargo fmt -p zenjpegxs-cref
    cd rust && TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --release -p zenjpegxs-cref --example performance 2>&1 | tee "$HOME/tmp/zenjpegxs-performance-build.log"

performance-input-build:
    cd tools/bench-inputs && cargo fmt
    cd tools/bench-inputs && TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --release 2>&1 | tee "$HOME/tmp/zenjpegxs-performance-input-build.log"

performance-run binary inputs output:
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-performance.py '{{binary}}' '{{inputs}}' '{{output}}' 2>&1 | tee '{{output}}.log'

# Explicit six-arm protocol, preserving the historical five-arm baseline.
performance-reuse binary inputs output pilot="":
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-performance.py '{{binary}}' '{{inputs}}' '{{output}}' --reuse-output {{pilot}} 2>&1 | tee '{{output}}.log'

performance-reuse-only binary inputs output pilot="":
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-performance.py '{{binary}}' '{{inputs}}' '{{output}}' --reuse-output-only {{pilot}} 2>&1 | tee '{{output}}.log'

performance-clippy:
    cd rust && TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo clippy --release -p zenjpegxs-cref --example performance -- -D warnings 2>&1 | tee "$HOME/tmp/zenjpegxs-performance-clippy.log"

performance-analyze run output:
    python3 tools/analyze-performance.py '{{run}}' '{{output}}'

performance-status run:
    python3 tools/performance-status.py '{{run}}'

performance-report run analysis build output:
    python3 tools/report-performance.py '{{run}}' '{{analysis}}' '{{build}}' '{{output}}'

performance-audit run:
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/performance-status.py '{{run}}' --verify-artifacts --verify-inputs 2>&1 | tee '{{run}}/audit.log'

performance-resume binary inputs run label:
    test ! -e '{{run}}-resume-{{label}}.log'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-performance.py '{{binary}}' '{{inputs}}' '{{run}}' --resume 2>&1 | tee '{{run}}-resume-{{label}}.log'

performance-archive run logfile:
    test ! -e '{{logfile}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/archive-performance.py '{{run}}' 2>&1 | tee '{{logfile}}'

profile-build features="" debug="line-tables-only" log="$HOME/tmp/zenjpegxs-profile-build.log":
    test ! -e {{log}}
    cd rust && cargo fmt -p zenjpegxs-cref
    cd rust && TMPDIR="$HOME/tmp" CARGO_PROFILE_RELEASE_DEBUG='{{debug}}' '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --release -p zenjpegxs-cref --example performance --features '{{features}}' 2>&1 | tee {{log}}

# Use a fresh tag: profiler recordings and parity fixtures are never overwritten.
sequence-summary run log output:
    python3 tools/summarize-sequence.py '{{run}}' '{{log}}' '{{output}}'

interop-build log target="rust/target":
    test ! -e '{{log}}'
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- bash -ec 'cargo fmt --manifest-path tools/interop-gate/Cargo.toml --check; cargo clippy --locked --all-targets --manifest-path tools/interop-gate/Cargo.toml --target-dir "$1" -- -D warnings; cargo build --locked --release --manifest-path tools/interop-gate/Cargo.toml --target-dir "$1"' -- '{{target}}' 2>&1 | tee '{{log}}'

interop-camera-fetch output ids="all":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/fetch-interop-camera.py '{{output}}' --ids '{{ids}}' 2>&1 | tee '{{output}}.log'

interop binary output cameras="" label="published-crates" declared="false":
    #!/usr/bin/env bash
    set -euo pipefail
    xs_interop_args=()
    if test -n '{{cameras}}'; then xs_interop_args+=(--cameras '{{cameras}}'); fi
    if test '{{declared}}' = true; then xs_interop_args+=(--declared-profiles); elif test '{{declared}}' != false; then exit 2; fi
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-interop.py '{{binary}}' '{{output}}' --label '{{label}}' "${xs_interop_args[@]}" 2>&1 | tee '{{output}}.log'

interop-diagnostic-build source output published target="rust/target" no_prediction="" axis_order="":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/build-interop-diagnostic.py '{{source}}' '{{output}}' --target '{{target}}' --published-binary '{{published}}' {{no_prediction}} {{axis_order}} 2>&1 | tee '{{output}}.log'

interop-axis-control binary output:
    test ! -e '{{output}}'
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- '{{binary}}' 2>&1 | tee '{{output}}'

interop-signalling-audit run output:
    python3 tools/audit-signalling.py '{{run}}' '{{output}}'

interop-summary run log output diagnostic_build="" axis_log="" axis_binary="":
    #!/usr/bin/env bash
    set -euo pipefail
    xs_summary_args=()
    if test -n '{{diagnostic_build}}'; then xs_summary_args+=(--diagnostic-build '{{diagnostic_build}}'); fi
    if test -n '{{axis_log}}'; then xs_summary_args+=(--axis-control-log '{{axis_log}}' --axis-control-binary '{{axis_binary}}'); fi
    python3 tools/summarize-interop.py '{{run}}' '{{log}}' '{{output}}' "${xs_summary_args[@]}"

# Use a fresh tag: profiler recordings and parity fixtures are never overwritten.
profile tool binary baseline output arm="rust-encode" frames="300" tag="profile" coz="":
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/profile-performance.py '{{binary}}' '{{baseline}}' '{{output}}' --tool '{{tool}}' --arm '{{arm}}' --frames '{{frames}}' --tag '{{tag}}' --coz '{{coz}}'

profile-analyze directory tag pattern="*":
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/analyze-profile.py '{{directory}}' --tag '{{tag}}' --match '{{pattern}}'

coz-build source work install log:
    test ! -e '{{log}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/build-coz.py '{{source}}' '{{work}}' '{{install}}' 2>&1 | tee '{{log}}'

profile-asm symbol output:
    test ! -e '{{output}}'
    cd rust && TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo asm -p jpeg-xs --lib --asm --full-name '{{symbol}}' > '{{output}}' 2>&1

profile-annotate directory symbol output:
    test ! -e '{{output}}'
    TMPDIR="$HOME/tmp" DEBUGINFOD_URLS= '{{heavy_runner}}' --mem 12G --jobs 4 -- perf annotate -f --stdio --stdio-color never --no-source -i '{{directory}}/perf.data' -s '{{symbol}}' > '{{output}}' 2>&1

profile-disassemble binary symbol output:
    test ! -e '{{output}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- objdump -d -C --disassemble='{{symbol}}' '{{binary}}' > '{{output}}' 2>&1

optimize-check suite log:
    test ! -e '{{log}}'
    cd rust && TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- bash -ec 'cargo fmt -p jpegxs; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace; cargo build --release -p jpeg-xs --example identity; cargo build --release -p zenjpegxs-cref --example performance; target/release/examples/identity "$1"' -- '{{suite}}' 2>&1 | tee '{{log}}'

optimize-portability log:
    test ! -e '{{log}}'
    cd rust && TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- bash -ec 'cargo clippy -p jpeg-xs --lib --no-default-features -- -D warnings; for target in wasm32-unknown-unknown wasm32-wasip1 aarch64-unknown-linux-gnu armv7-unknown-linux-gnueabihf i686-unknown-linux-gnu; do cargo check -p jpeg-xs --lib --target "$target"; done' 2>&1 | tee '{{log}}'

profile-output-reuse binary output frames profile threads api="native":
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/profile-output-reuse.py '{{binary}}' '{{output}}' --frames '{{frames}}' --profile '{{profile}}' --threads '{{threads}}' --api '{{api}}'

allocation-matrix binary baseline output source flags="":
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/measure-allocations.py '{{binary}}' '{{baseline}}' '{{output}}' --source-commit '{{source}}' {{flags}} 2>&1 | tee '{{output}}.log'

# Refresh all native frame gates and bounded corruption after hot-loop changes.
optimization-gates log heavy=(env_var_or_default("RUN_HEAVY", "run-heavy")):
    test ! -e '{{log}}'
    cd rust && TMPDIR="$HOME/tmp" '{{heavy}}' --mem 12G --jobs 4 -- bash -ec 'cargo fmt -p jpeg-xs -p zenjpegxs-cref --check; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace --all-targets; cargo test --workspace --doc; cargo build --release -p jpeg-xs --example identity --example corruption --features avx512; for suite in smoke matrix knobs edges lossless profiles; do target/release/examples/identity "$suite"; done; target/release/examples/corruption payload 4096; target/release/examples/corruption headers 880; target/release/examples/corruption truncate 4097' 2>&1 | tee '{{log}}'

# A fresh directory preserves earlier runtime evidence and fixture bytes.
optimization-runtime sde logs fixtures="/mnt/v/output/zenjpegxs/wasm-gate":
    #!/usr/bin/env bash
    set -euo pipefail
    test ! -e '{{logs}}'
    mkdir -p '{{logs}}'
    xs_runtime_logs=$(cd '{{logs}}' && pwd)
    xs_runtime_root=$PWD
    export TMPDIR="$HOME/tmp"
    xs_runtime_completed=0
    xs_runtime_label=wasm-build
    xs_runtime_progress() {
        python3 -c 'import json,pathlib,sys,time; p=pathlib.Path(sys.argv[1]); q=p.with_suffix(".part"); q.write_text(json.dumps(dict(stage=sys.argv[2],completed=int(sys.argv[3]),required=8,activity=sys.argv[4],pid=int(sys.argv[5]),updated=time.time()))+"\n"); q.replace(p)' "$xs_runtime_logs/progress.json" "$1" "$xs_runtime_completed" "$xs_runtime_label" "$$"
    }
    trap 'xs_runtime_progress failed' ERR
    xs_runtime_progress running
    df -h /home
    free -h
    cd tools/wasm-gate
    '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --target wasm32-wasip1 > "$xs_runtime_logs/wasm-build.log" 2>&1
    xs_runtime_completed=1; xs_runtime_label=wasm-run; xs_runtime_progress running
    '{{heavy_runner}}' --mem 12G --jobs 4 -- wasmtime --dir '{{fixtures}}' target/wasm32-wasip1/debug/zenjpegxs-wasm-gate.wasm '{{fixtures}}' > "$xs_runtime_logs/wasm-run.log" 2>&1
    xs_runtime_completed=2; xs_runtime_label=wasm-simd-build; xs_runtime_progress running
    CARGO_TARGET_DIR=target/simd128 RUSTFLAGS='-C target-feature=+simd128' '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo build --target wasm32-wasip1 > "$xs_runtime_logs/wasm-simd-build.log" 2>&1
    xs_runtime_completed=3; xs_runtime_label=wasm-simd-run; xs_runtime_progress running
    '{{heavy_runner}}' --mem 12G --jobs 4 -- wasmtime --dir '{{fixtures}}' target/simd128/wasm32-wasip1/debug/zenjpegxs-wasm-gate.wasm '{{fixtures}}' > "$xs_runtime_logs/wasm-simd-run.log" 2>&1
    xs_runtime_completed=4; xs_runtime_label=sde-build; xs_runtime_progress running
    cd "$xs_runtime_root/rust"
    '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo test -p jpeg-xs --features avx512 --lib --no-run --message-format=json > "$xs_runtime_logs/sde-build.jsonl" 2> "$xs_runtime_logs/sde-build.log"
    xs_runtime_completed=5; xs_runtime_label=sde-unit; xs_runtime_progress running
    xs_runtime_test=$(python3 -c 'import json,sys; print(next(a["executable"] for l in sys.stdin if (a:=json.loads(l)).get("reason")=="compiler-artifact" and a.get("executable")))' < "$xs_runtime_logs/sde-build.jsonl")
    '{{heavy_runner}}' --mem 12G --jobs 4 -- '{{sde}}' -spr -- "$xs_runtime_test" --nocapture > "$xs_runtime_logs/sde-unit.log" 2>&1
    xs_runtime_completed=6; xs_runtime_progress running
    cd "$xs_runtime_root"
    for suite in matrix knobs; do
        xs_runtime_label=sde-$suite; xs_runtime_progress running
        '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/sde-identity.py '{{sde}}' rust/target/release/examples/identity "$suite" > "$xs_runtime_logs/sde-$suite.log" 2>&1
        xs_runtime_completed=$((xs_runtime_completed + 1)); xs_runtime_progress running
    done
    sha256sum rust/target/release/examples/identity "$xs_runtime_test" tools/wasm-gate/target/wasm32-wasip1/debug/zenjpegxs-wasm-gate.wasm tools/wasm-gate/target/simd128/wasm32-wasip1/debug/zenjpegxs-wasm-gate.wasm > "$xs_runtime_logs/binary-sha256.txt"
    xs_runtime_progress complete

optimization-compare output args:
    python3 tools/compare-optimization.py --output '{{output}}' {{args}}

performance-stage name source features="":
    python3 tools/stage-performance.py rust/target/release/examples/performance "$HOME/tmp/zenjpegxs-optimize-20261106" '{{name}}' '{{source}}' --features '{{features}}'

performance-stage-archive binary directory name source archive:
    python3 tools/stage-performance.py '{{binary}}' '{{directory}}' '{{name}}' '{{source}}' --source-archive '{{archive}}'

performance-build-controls root before before_revision after after_revision output:
    python3 tools/build-samepath-controls.py '{{root}}' '{{before}}' '{{before_revision}}' '{{after}}' '{{after_revision}}' '{{output}}'

optimization-profile binary baseline output:
    test ! -e '{{output}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/profile-optimized.py '{{binary}}' '{{baseline}}' '{{output}}' 2>&1 | tee '{{output}}.log'

performance-driver-control:
    python3 tools/test-performance-driver.py

# Raw traces retain every stack; summary rendering avoids repeated symbol formatting.
allocation-summary trace output:
    test ! -e '{{output}}.txt'
    test ! -e '{{output}}.massif'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- heaptrack_print -f '{{trace}}' --print-peaks=0 --print-allocators=0 --print-temporary=0 -M '{{output}}.massif' --massif-detailed-freq 0 > '{{output}}.txt' 2>&1

optimization-archive directory log gates:
    test ! -e '{{log}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/archive-optimization.py '{{directory}}' {{gates}} > '{{log}}' 2>&1

optimization-locality before after baseline output:
    test ! -e '{{output}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/profile-locality.py '{{before}}' '{{after}}' '{{baseline}}' '{{output}}' > '{{output}}.log' 2>&1

optimization-msrv log:
    test ! -e '{{log}}'
    df -h /home
    free -h
    cd rust && TMPDIR="$HOME/tmp" CARGO_TARGET_DIR=target/msrv-1.89 '{{heavy_runner}}' --mem 12G --jobs 4 -- bash -ec 'cargo +1.89 check -p jpeg-xs --lib --features avx512; cargo +1.89 check -p jpeg-xs --lib --no-default-features --features avx512' > '{{log}}' 2>&1

optimized-performance-report run analysis build audit log repeat output:
    python3 tools/report-optimized-performance.py '{{run}}' '{{analysis}}' '{{build}}' '{{audit}}' '{{log}}' '{{repeat}}' '{{output}}'

optimization-sources first output log extra="":
    test ! -e '{{log}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/export-optimization-sources.py '{{first}}' '{{output}}' {{extra}} > '{{log}}' 2>&1

# Explicit uniform mode applies to both the Rust encoder and the pinned C oracle.
uniform-quant-test log:
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo test -p jpeg-xs --lib uniform_ -- --nocapture > '{{log}}' 2>&1

perf-adoption before after inputs output mode="uniform" baseline="66127e152257" cpuset="":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/run-perf-adoption.py '{{before}}' '{{after}}' '{{inputs}}' '{{output}}' --quantizer '{{mode}}' --baseline-commit '{{baseline}}' {{cpuset}}

uniform-profile binary baseline output stream arm tag tool="stat":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/profile-performance.py '{{binary}}' '{{baseline}}' '{{output}}' --tool '{{tool}}' --arm '{{arm}}' --frames 300 --tag '{{tag}}' --uniform --stream '{{stream}}'

perf-adoption-analyze run output:
    python3 tools/analyze-perf-adoption.py '{{run}}' '{{output}}'

raw-gcli-test log:
    cd rust && TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- cargo test -p jpeg-xs --lib raw_gcli_ -- --nocapture > '{{log}}' 2>&1

lossless-profile binary baseline output stream arm tag tool="stat":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 12G --jobs 4 -- python3 tools/profile-performance.py '{{binary}}' '{{baseline}}' '{{output}}' --tool '{{tool}}' --arm '{{arm}}' --frames 300 --tag '{{tag}}' --lossless --stream '{{stream}}'

# Affinity and caps are explicit on shared hybrid hosts; background gates stay enabled.
perf-adoption-i270 before after inputs output mode="uniform" baseline="266222e3164a":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 8G --jobs 4 -- python3 tools/run-perf-adoption.py '{{before}}' '{{after}}' '{{inputs}}' '{{output}}' --quantizer '{{mode}}' --baseline-commit '{{baseline}}' --cpuset --one-cpu 0 --four-cpus 0,1,2,3 --memory 8G

perf-counters directory output scope:
    python3 tools/collect-perf-counters.py '{{directory}}' '{{output}}' --scope '{{scope}}'

perf-kernel-build output log:
    TMPDIR="$HOME/tmp" CARGO_INCREMENTAL=0 flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 8G --jobs 4 -- taskset -c 0-3 bash -ec 'cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings; cargo test --manifest-path rust/Cargo.toml --workspace --lib; cargo build --manifest-path rust/Cargo.toml --release -p zenjpegxs-cref --example performance; cp rust/target/release/examples/performance "$1"' -- '{{output}}' > '{{log}}' 2>&1

i270-counter-pairs before after inputs stream output arm log mode="uniform" events="{cpu_core/cpu-cycles/u,cpu_core/instructions/u,cpu_core/branch-instructions/u,cpu_core/branch-misses/u},task-clock,context-switches,page-faults" image="1003" edge="1024":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 8G --jobs 4 -- taskset -c 0-3 python3 tools/run-counter-pairs.py '{{before}}' '{{after}}' '{{inputs}}' '{{stream}}' '{{output}}' --arm '{{arm}}' --mode '{{mode}}' --events '{{events}}' --id '{{image}}' --edge '{{edge}}' > '{{log}}' 2>&1

# Parity and portable builds for an encoder kernel change, on bounded i270 cores.
perf-encoder-gates log:
    TMPDIR="$HOME/tmp" CARGO_INCREMENTAL=0 flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 8G --jobs 4 -- taskset -c 0-3 bash -ec 'cargo build --manifest-path rust/Cargo.toml --release -p jpeg-xs --example identity; for suite in smoke knobs lossless matrix; do rust/target/release/examples/identity "$suite"; done; for target in aarch64-unknown-linux-gnu i686-unknown-linux-gnu wasm32-unknown-unknown; do cargo check --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features --target "$target"; done; cargo check --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features --features avx512' > '{{log}}' 2>&1

# Opt-in FFmpeg parser update; retain the original frontend as a separate control.
framework-payload-skip output rust_library:
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 8G --jobs 4 -- taskset -c 0-3 python3 tools/build-framework-oracle.py '{{output}}' --rust-library '{{rust_library}}' --parser-payload-skip > '{{output}}.log' 2>&1

upstream-progress output:
    python3 tools/supervise-upstream.py '{{output}}'

# The same frozen 468-cell protocol, with hard hybrid-CPU placement on i270.
performance-i270 binary inputs output quantizer="deadzone":
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 8G --jobs 4 -- taskset -c 0-3 python3 tools/run-performance.py '{{binary}}' '{{inputs}}' '{{output}}' --reuse-output-only --cpuset --one-cpu 0 --four-cpus 0,1,2,3 --memory 8G --quantizer '{{quantizer}}' > '{{output}}.log' 2>&1

# Separate current-main C control with the documented profile/Sd corrections.
performance-current-c output log:
    TMPDIR="$HOME/tmp" CARGO_INCREMENTAL=0 flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 8G --jobs 4 -- taskset -c 0-3 bash -ec 'python3 tools/prepare-current-c.py "$1"; XS_C_ORACLE_SOURCE="$1/source" XS_C_ORACLE_LOCK="$1/source.lock.json" XS_C_ORACLE_REVISION=2dc3564845f7d4377dc550b9b9bba199960d8683 XS_C_ORACLE_EXTRA_PATCH="$1/auto-profile.patch" cargo build --manifest-path rust/Cargo.toml --release -p zenjpegxs-cref --example performance; cp rust/target/release/examples/performance "$1/performance-current-c"' -- '{{output}}' > '{{log}}' 2>&1

# Final renamed-package checks; platform execution remains separately reported.
polish-check log:
    TMPDIR="$HOME/tmp" CARGO_INCREMENTAL=0 flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 8G --jobs 4 -- taskset -c 0-3 bash -ec 'cargo fmt --manifest-path rust/Cargo.toml -p jpeg-xs -p zenjpegxs-cref -p zenjpegxs-test-ffi -p jpegxs-cli --check; cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings; cargo test --manifest-path rust/Cargo.toml --workspace --all-targets; cargo test --manifest-path rust/Cargo.toml --workspace --doc; cargo run --manifest-path rust/Cargo.toml -p jpeg-xs --example encode_rgb; for target in aarch64-unknown-linux-gnu i686-unknown-linux-gnu wasm32-unknown-unknown; do cargo check --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features --target "$target"; done; cargo check --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features --features avx512; cargo check --manifest-path tools/media-gate/Cargo.toml --locked; cargo check --manifest-path tools/interop-gate/Cargo.toml --locked; cargo check --manifest-path tools/wasm-gate/Cargo.toml --locked' > '{{log}}' 2>&1

polish-finish log:
    TMPDIR="$HOME/tmp" CARGO_INCREMENTAL=0 flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 8G --jobs 4 -- taskset -c 0-3 bash -ec 'cargo clippy --manifest-path rust/Cargo.toml -p jpeg-xs --example encode_rgb -- -D warnings; cargo run --manifest-path rust/Cargo.toml -p jpeg-xs --example encode_rgb; for target in aarch64-unknown-linux-gnu i686-unknown-linux-gnu wasm32-unknown-unknown; do cargo check --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features --target "$target"; done; cargo check --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features --features avx512; cargo check --manifest-path tools/media-gate/Cargo.toml --locked; cargo check --manifest-path tools/interop-gate/Cargo.toml --locked; cargo check --manifest-path tools/wasm-gate/Cargo.toml --locked' > '{{log}}' 2>&1

# Keep custom identifier patterns and all scan output outside the checkout.
history-audit output gitleaks git_sizer patterns:
    TMPDIR="$HOME/tmp" flock "$HOME/tmp/zenjpegxs-heavy.lock" '{{heavy_runner}}' --mem 4G --jobs 2 -- python3 tools/audit-git-history.py '{{output}}' --gitleaks '{{gitleaks}}' --git-sizer '{{git_sizer}}' --patterns '{{patterns}}'

# Native Unix runtime and C-oracle checks (macOS ARM64 or Linux).
native-platform fixtures log:
    test ! -e '{{log}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- sh -ec 'cargo clippy --locked --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings; cargo test --locked --manifest-path rust/Cargo.toml --workspace --all-targets; cargo test --locked --manifest-path rust/Cargo.toml --workspace --doc; cargo run --locked --manifest-path rust/Cargo.toml -p jpeg-xs --example encode_rgb; for suite in smoke matrix knobs lossless; do cargo run --locked --manifest-path rust/Cargo.toml -p jpeg-xs --example identity -- "$suite"; done; cargo run --locked --manifest-path tools/wasm-gate/Cargo.toml -- "$1" 1; cargo run --locked --manifest-path tools/wasm-gate/Cargo.toml -- "$1" 4; cargo check --locked --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features' native-platform '{{fixtures}}' > '{{log}}' 2>&1

msrv-check log:
    test ! -e '{{log}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- sh -ec 'cargo +1.89 check --locked --manifest-path rust/Cargo.toml -p jpeg-xs --lib; cargo +1.89 check --locked --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features; cargo clippy --locked --manifest-path tools/wasm-gate/Cargo.toml -- -D warnings' > '{{log}}' 2>&1

cli-check log:
    test ! -e '{{log}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- sh -ec 'cargo fmt --manifest-path rust/Cargo.toml -p jpegxs-cli --check; cargo clippy --locked --manifest-path rust/Cargo.toml -p jpegxs-cli --all-targets -- -D warnings; cargo test --locked --manifest-path rust/Cargo.toml -p jpegxs-cli --all-targets; cargo build --locked --manifest-path rust/Cargo.toml -p jpegxs-cli' > '{{log}}' 2>&1

cli-c-apps source build log:
    test ! -e '{{build}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- sh -ec 'cmake -S "$1" -B "$2" -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_APPS=ON -DBUILD_TESTING=OFF -DBUILD_SHARED_LIBS=OFF -DNATIVE=OFF -DJPEGXS_LTO=OFF -DCMAKE_C_FLAGS=-fwrapv "-DCMAKE_OUTPUT_DIRECTORY=$2/bin"; cmake --build "$2" --parallel 4 --target SvtJpegxsEncApp SvtJpegxsDecApp' cli-c-apps '{{source}}' '{{build}}' > '{{log}}' 2>&1

cli-parity encoder decoder fixtures output c_encoder c_decoder reference:
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- python3 tools/test-cli.py '{{encoder}}' '{{decoder}}' '{{fixtures}}' '{{output}}' --c-encoder '{{c_encoder}}' --c-decoder '{{c_decoder}}' --reference '{{reference}}'

cli-native fixtures output log:
    test ! -e '{{output}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- sh -ec 'cargo clippy --locked --manifest-path rust/Cargo.toml -p jpegxs-cli --all-targets -- -D warnings; cargo test --locked --manifest-path rust/Cargo.toml -p jpegxs-cli --all-targets; cargo build --locked --manifest-path rust/Cargo.toml -p jpegxs-cli; python3 tools/test-cli.py rust/target/debug/jpegxs-enc rust/target/debug/jpegxs-dec "$1" "$2"' cli-native '{{fixtures}}' '{{output}}' > '{{log}}' 2>&1

cli-release log:
    test ! -e '{{log}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 8G --jobs 4 -- cargo build --locked --release --manifest-path rust/Cargo.toml -p jpegxs-cli > '{{log}}' 2>&1

cli-workspace log:
    test ! -e '{{log}}'
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 8G --jobs 4 -- sh -ec 'cargo +1.89 check --locked --manifest-path rust/Cargo.toml -p jpegxs-cli; cargo check --locked --manifest-path rust/Cargo.toml -p jpegxs-cli --features avx512; cargo clippy --locked --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings; cargo test --locked --manifest-path rust/Cargo.toml --workspace --all-targets; cargo test --locked --manifest-path rust/Cargo.toml --workspace --doc; cargo tree --locked --manifest-path rust/Cargo.toml -p jpegxs-cli --edges normal' > '{{log}}' 2>&1

benchmark-report python="python3":
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 4G --jobs 2 -- '{{python}}' tools/render-benchmark-report.py benchmarks/i270_frame_calls_2026-11-09.json benchmarks/reports/i270_2026-11-09.html

# Geometry-free native encoder API and the unchanged low-level/C contracts.
encoder-api-test:
    cd rust && cargo fmt -p jpeg-xs -p zenjpegxs-cref -p zenjpegxs-test-ffi -p jpegxs-cli --check
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --features avx512
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- cargo test --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features encode_tests
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- cargo test --manifest-path rust/Cargo.toml --workspace --doc
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --features avx512 -- -D warnings
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- cargo check --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features
    TMPDIR="$HOME/tmp" '{{heavy_runner}}' --mem 6G --jobs 4 -- cargo run --manifest-path rust/Cargo.toml -p jpeg-xs --example encode_rgb

# Shared contracts pinned to zencodec main; serializes with the upstream lane.
shared-contract-test:
    flock "$HOME/tmp/jpegxs-20261110-heavy.lock" {{heavy_runner}} --mem 6G --jobs 4 -- cargo test --manifest-path rust/Cargo.toml -p jpeg-xs --features media --test shared_contracts --test media_contracts

shared-contract-check:
    flock "$HOME/tmp/jpegxs-20261110-heavy.lock" {{heavy_runner}} --mem 6G --jobs 4 -- cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --features jpeg-xs/media,jpeg-xs/avx512 -- -D warnings
    flock "$HOME/tmp/jpegxs-20261110-heavy.lock" {{heavy_runner}} --mem 6G --jobs 4 -- cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --features jpeg-xs/media,jpeg-xs/avx512
    flock "$HOME/tmp/jpegxs-20261110-heavy.lock" {{heavy_runner}} --mem 4G --jobs 4 -- cargo test --manifest-path rust/Cargo.toml --workspace --doc --features jpeg-xs/media
    flock "$HOME/tmp/jpegxs-20261110-heavy.lock" {{heavy_runner}} --mem 4G --jobs 4 -- cargo check --manifest-path rust/Cargo.toml -p jpeg-xs --no-default-features --features media
    flock "$HOME/tmp/jpegxs-20261110-heavy.lock" {{heavy_runner}} --mem 4G --jobs 4 -- cargo check --manifest-path rust/Cargo.toml -p jpeg-xs --no-default-features --features media --target wasm32-unknown-unknown
    flock "$HOME/tmp/jpegxs-20261110-heavy.lock" {{heavy_runner}} --mem 4G --jobs 4 -- cargo +1.89.0 check --manifest-path rust/Cargo.toml -p jpeg-xs --no-default-features --features media

shared-contract-no-std-test:
    flock "$HOME/tmp/jpegxs-20261110-heavy.lock" {{heavy_runner}} --mem 6G --jobs 4 -- cargo test --manifest-path rust/Cargo.toml -p jpeg-xs --no-default-features --features media --test shared_contracts --test media_contracts

# Package jpeg-xs as crates.io builds it.
package:
    cd rust && cargo package --locked -p jpeg-xs && cargo package --list -p jpeg-xs && ls -l target/package/jpeg-xs-*.crate
