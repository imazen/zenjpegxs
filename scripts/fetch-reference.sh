#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
sha=$(tr -d '\n\r' < "$root/reference/upstream-revision.txt")
url=https://github.com/OpenVisualCloud/SVT-JPEG-XS.git
dest="$root/reference/SVT-JPEG-XS"
# A source-only handoff must be compared before replacing it. Never overwrite it.
if [[ -d "$dest" && ! -d "$dest/.git" ]]; then
    python3 "$root/tools/verify-reference.py"
    exit 0
fi
if [[ ! -d "$dest" ]]; then
    jj git clone "$url" "$dest"
fi
cd "$dest"
jj git fetch
jj new "$sha" -m 'reference: pinned SVT-JPEG-XS oracle'
actual=$(jj log -r @- --no-graph -T 'commit_id')
[[ "$actual" == "$sha" ]] || { echo "Reference revision mismatch: $actual" >&2; exit 1; }
