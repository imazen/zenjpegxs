#!/usr/bin/env bash
# Source-only integration dependencies; jj leaves Git submodules unpopulated.
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")/.." && pwd)
mkdir -p "$root/reference/media-deps"
while read -r repo revision; do
    destination="$root/reference/media-deps/$repo"
    if [[ ! -d "$destination/.jj" ]]; then
        test ! -e "$destination"
        jj git init --colocate "$destination"
        jj -R "$destination" git remote add origin "https://github.com/imazen/$repo.git"
    fi
    (set -o noclobber; date -u +'%Y-%m-%dT%H:%M:%SZ media-reference pinned-source-preparation' > "$destination/.workongoing")
    trap 'rm -f "$destination/.workongoing"' EXIT
    printf "\n.workongoing\n" >> "$destination/.git/info/exclude"
    test -z "$(git -C "$destination" status --porcelain --untracked-files=no)"
    actual=$(jj -R "$destination" log -r '@-' --no-graph -T 'commit_id')
    if [[ "$actual" != "$revision" ]]; then
        jj -R "$destination" git fetch
        jj -R "$destination" new "$revision" -m 'Pinned container integration dependency'
    fi
    actual=$(jj -R "$destination" log -r '@-' --no-graph -T 'commit_id')
    test "$actual" = "$revision"
    rm -f "$destination/.workongoing"
    trap - EXIT
done <<'PINS'
zencodec 1816b4d082234c04c3805411b437b8396040f522
zenavif 711326a295f3eea707e175dcca53ba047fe5e921
zenextras eda87e5a4c0d4b68cee25b13cbf0cb3ab5b51b28
PINS
