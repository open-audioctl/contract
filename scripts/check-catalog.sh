#!/usr/bin/env bash
set -euo pipefail

# Build only trusted release repositories. No executable paths come from manifests.
contract=$(cd "$(dirname "$0")/.." && pwd)
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
mkdir "$root/contract"
cp -R "$contract/scripts" "$contract/crates" "$contract/Cargo.toml" "$contract/LICENSE" "$root/contract/"
fetch_revision() {
    local repo=$1 revision=$2
    [[ $revision =~ ^[0-9a-f]{40}$ ]]
    git init -q "$root/$repo"
    git -C "$root/$repo" fetch -q --depth=1 "https://github.com/open-audioctl/$repo.git" "$revision"
    git -C "$root/$repo" switch -q --detach FETCH_HEAD
}
fetch_revision driver-common ff1179c987af26d767a7c20b5455bb9275bae55d
for driver in razer sony soundcore technics fifine; do
    rev=$(jq -er --arg driver "$driver" '.drivers[] | select(.driverId == $driver) | .revision' "$contract/spec/recommendations/v1/drivers.json")
    fetch_revision "driver-$driver" "$rev"
    (
        cd "$root/driver-$driver"
        "$root/contract/scripts/export-sdk.sh" --dev-config .
        cargo build --locked --bin "open-audioctl-driver-$driver"
    )
done
"${PYTHON:-python3}" "$contract/scripts/generate_catalog.py" --root "$root"
"${PYTHON:-python3}" "$contract/scripts/generate_catalog.py" --root "$root" --check
node "$contract/tests/recommendations.mjs" "$root/ui-omarchy/Catalog.js"
node "$contract/tests/hid.mjs"
cd "$root"
sha256sum --check "$contract/spec/recommendations/v1/checksums.sha256"
