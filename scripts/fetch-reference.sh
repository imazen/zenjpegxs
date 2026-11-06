#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
sha=01bc7cc7123d2e4a3e330632fabec873f3cee62b
url=https://github.com/OpenVisualCloud/SVT-JPEG-XS.git
dest="$root/reference/SVT-JPEG-XS"
# A source-only handoff must be compared before replacing it. Never overwrite it.
if [[ -d "$dest" && ! -d "$dest/.git" ]]; then
    echo "Existing source-only reference at $dest; verify its provenance before replacement." >&2
    exit 1
fi
if [[ ! -d "$dest" ]]; then
    jj git clone "$url" "$dest"
fi
cd "$dest"
jj git fetch
jj new "$sha" -m 'reference: pinned SVT-JPEG-XS oracle'
actual=$(jj log -r @- --no-graph -T 'commit_id')
[[ "$actual" == "$sha" ]] || { echo "Reference revision mismatch: $actual" >&2; exit 1; }
