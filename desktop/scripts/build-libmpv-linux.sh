#!/usr/bin/env bash
# Builds vendor/libmpv.so.2 in docker, FFmpeg symbols hidden (Electron's libffmpeg clashes); see desktop/CLAUDE.md.
# BASE (default ubuntu:24.04) sets the glibc floor. Keep the pins in step with build-libmpv-mac.sh.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT="$ROOT/desktop/native/vendor"
BASE="${BASE:-ubuntu:24.04}"

UNIBREAK_VERSION=6.1
LIBASS_VERSION=0.17.4
LIBPLACEBO_VERSION=v7.387.0
FFMPEG_VERSION=n8.1.2
. "$ROOT/desktop/scripts/mpv-source.sh"

echo "==> building libmpv (mpv $MPV_VERSION, ffmpeg $FFMPEG_VERSION) on $BASE"
docker build \
  --file "$ROOT/desktop/scripts/libmpv-linux.Dockerfile" \
  --tag "fliks-libmpv:${MPV_VERSION}-${BASE//[:.]/-}" \
  --build-arg "BASE=$BASE" \
  --build-arg "JOBS=$(nproc)" \
  --build-arg "UNIBREAK_VERSION=$UNIBREAK_VERSION" \
  --build-arg "LIBASS_VERSION=$LIBASS_VERSION" \
  --build-arg "LIBPLACEBO_VERSION=$LIBPLACEBO_VERSION" \
  --build-arg "FFMPEG_VERSION=$FFMPEG_VERSION" \
  --build-arg "MPV_REPO=$MPV_REPO" \
  --build-arg "MPV_COMMIT=$MPV_COMMIT" \
  "$ROOT/desktop/scripts"

mkdir -p "$OUT"
cid="$(docker create "fliks-libmpv:${MPV_VERSION}-${BASE//[:.]/-}")"
trap 'docker rm -f "$cid" >/dev/null 2>&1 || true' EXIT
docker cp "$cid:/libmpv.so.2" "$OUT/libmpv.so.2.new"

echo "==> verifying"
fail=0
if nm -D "$OUT/libmpv.so.2.new" | grep -q ' av_'; then
  echo "REJECTED: exports FFmpeg symbols — they would clash with Electron's libffmpeg" >&2; fail=1
fi
if ldd "$OUT/libmpv.so.2.new" | grep -q 'not found'; then
  echo "REJECTED: unresolved dependencies on this host:" >&2
  ldd "$OUT/libmpv.so.2.new" | grep 'not found' >&2; fail=1
fi
[ "$fail" = 0 ] || { rm -f "$OUT/libmpv.so.2.new"; exit 1; }

mv "$OUT/libmpv.so.2.new" "$OUT/libmpv.so.2"
chmod 755 "$OUT/libmpv.so.2"
echo "==> $OUT/libmpv.so.2 ($(du -h "$OUT/libmpv.so.2" | cut -f1)), dynamic deps:"
objdump -p "$OUT/libmpv.so.2" | awk '/NEEDED/ {print "    " $2}'
