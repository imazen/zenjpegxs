set shell := ["bash", "-euo", "pipefail", "-c"]

check:
    df -h /home
    free -h
    mkdir -p "$HOME/tmp"
    cd rust && TMPDIR="$HOME/tmp" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo check --workspace 2>&1 | tee "$HOME/tmp/zenjpegxs-check.log"

fmt:
    cd rust && cargo fmt -p zenjpegxs -p zenjpegxs-cref

clippy:
    df -h /home
    cd rust && TMPDIR="$HOME/tmp" ~/work/claudehints/scripts/run-heavy --mem 12G --jobs 4 -- cargo clippy --workspace --all-targets 2>&1 | tee "$HOME/tmp/zenjpegxs-clippy.log"

view-c path first="1" last="99999":
    python3 tools/view-c.py {{path}} {{first}} {{last}}

reference:
    scripts/fetch-reference.sh
