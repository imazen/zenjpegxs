#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."

destination=reference/SVT-JPEG-XS
if [[ -e "$destination" || -L "$destination" ]]; then
    echo "$destination already exists" >&2
    exit 1
fi

revision=$(tr -d '\r\n' < reference/upstream-revision.txt)
if [[ ! "$revision" =~ ^[0-9a-f]{40}$ ]]; then
    echo 'Invalid pinned SVT-JPEG-XS revision' >&2
    exit 1
fi

staging=$(mktemp -d reference/.svt-fetch.XXXXXXXX)
trap 'rm -r -- "$staging"' EXIT
curl --fail --silent --show-error --location --retry 3 --retry-all-errors \
    --connect-timeout 15 --max-time 120 \
    --output "$staging/source.tar.gz" \
    "https://codeload.github.com/OpenVisualCloud/SVT-JPEG-XS/tar.gz/$revision"
mkdir "$staging/source"
tar -xzf "$staging/source.tar.gz" --strip-components=1 -C "$staging/source"
python3 tools/verify-reference.py --reference "$staging/source"
mv -- "$staging/source" "$destination"
