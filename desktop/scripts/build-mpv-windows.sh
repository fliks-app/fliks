#!/usr/bin/env bash
# Build desktop/native/vendor/mpv.exe and the DLLs it loads, in an MSYS2 UCRT64 (x64) or
# CLANGARM64 (ARM64) shell with the
# packages libmpv.yml installs. Counterpart of build-libmpv-{linux,mac}.sh; GPL like MSYS2's FFmpeg.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
. "$ROOT/desktop/scripts/mpv-source.sh"
OUT="$ROOT/desktop/native/vendor"
WORK="${FLIKS_MPV_WORK:-$ROOT/desktop/native/.mpv-windows}"

mpv_checkout "$WORK/mpv"
# Fliks drives mpv over IPC with --no-config: no Lua, and its own SMTC addon owns the media keys.
meson setup "$WORK/build" "$WORK/mpv" --buildtype=release -Dgpl=true -Dlibmpv=false \
  -D{d3d11,d3d-hwaccel,shaderc,spirv-cross,lcms2,uchardet,vulkan}=enabled \
  -D{lua,javascript,win32-smtc,libcurl,libarchive,rubberband,vapoursynth}=disabled
meson compile -C "$WORK/build"
"$WORK/build/mpv.com" -v --no-config --version

rm -rf "$OUT" && mkdir -p "$OUT"
cp "$WORK/build/mpv.exe" "$OUT/"
ldd "$OUT/mpv.exe" | awk -v p="$MINGW_PREFIX/bin/" 'index($3, p) == 1 {print $3}' | xargs -r cp -t "$OUT/"
echo "==> $OUT: mpv.exe + $(ls "$OUT"/*.dll | wc -l) DLLs, $(du -sh "$OUT" | cut -f1)"
