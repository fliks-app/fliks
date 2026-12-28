#!/usr/bin/env bash
# Put this OS's mpv build (desktop/libmpv.lock) into desktop/native/vendor; on macOS its
# headers go to desktop/native/.libmpv/include for the addon.
set -euo pipefail
cd "$(dirname "$0")/../native"
. ../libmpv.lock
case "$(uname -s)" in
  Linux) sha=$LIBMPV_LINUX_X86_64 name=libmpv-linux-x86_64-${sha:0:8}.so.2 ;;
  Darwin) sha=$LIBMPV_MACOS_ARM64 name=libmpv-macos-arm64-${sha:0:8}.tar.xz ;;
  # Node's arch, not uname's: the MSYS shells are x64 programs on ARM64 too.
  MINGW*|MSYS*|CYGWIN*|CLANGARM64*)
    if [ "$(node -p process.arch)" = arm64 ]; then sha=$MPV_WINDOWS_ARM64 arch=arm64
    else sha=$MPV_WINDOWS_X86_64 arch=x86_64; fi
    name=mpv-windows-$arch-${sha:0:8}.7z ;;
esac
file="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/$name"
curl -fsSL -o "$file" "https://github.com/${GITHUB_REPOSITORY:-fliks-app/fliks}/releases/download/libmpv/$name"
echo "$sha  $file" | sha256sum -c - 2>/dev/null || echo "$sha  $file" | shasum -a 256 -c -
mkdir -p vendor
case "$name" in
  *.so.2) install -m 755 "$file" vendor/libmpv.so.2 ;;
  *.tar.xz) rm -rf .libmpv && tar -xJf "$file" && mkdir -p .libmpv && mv include .libmpv/ \
    && rm -rf vendor/licenses && mv libmpv.dylib licenses vendor/ ;;
  *.7z) 7z x -y -ovendor "$file" >/dev/null ;;
esac
rm -f "$file"
echo "vendored $name"
