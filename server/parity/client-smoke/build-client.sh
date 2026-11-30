#!/usr/bin/env bash
# Builds the web client of a release tag (default: the latest release) into <out>/client/dist/client/browser.
# Usage: build-client.sh <out-dir> [tag]
set -euo pipefail
out=$(realpath -m "$1")
tag=${2:-$(gh release view --json tagName -q .tagName)}
root=$(git rev-parse --show-toplevel)
mkdir -p "$out"
git -C "$root" rev-parse -q --verify "refs/tags/$tag" >/dev/null || git -C "$root" fetch -q --depth=1 origin "refs/tags/$tag:refs/tags/$tag"
# the layout the Dockerfile builds in: ../desktop contract and ../THIRD-PARTY-NOTICES.md next to client/
git -C "$root" archive "$tag" client desktop/src/shared/contract.ts THIRD-PARTY-NOTICES.md | tar -x -C "$out"
cd "$out/client"
npm ci --no-audit --no-fund
npm run build
echo "$tag" >"$out/tag"
echo "client $tag built in $out/client/dist/client/browser" >&2
