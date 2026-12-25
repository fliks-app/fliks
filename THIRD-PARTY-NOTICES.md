# Third-party notices

Fliks itself is licensed under the **GNU Affero General Public License v3.0**
(see [`LICENSE`](./LICENSE)).

Each Fliks distribution bundles unmodified third-party programs, each under its
own license. Their corresponding source is publicly available from the upstream
projects and archives linked below.

## Server: Docker image

Built `FROM` the **fliks-engine** image (`ghcr.io/fliks-app/engine`, version pinned in
`engine.lock`), itself built on **Ubuntu 26.04**, whose packages keep their own licenses (see
`/usr/share/doc/*/copyright` in the image). The engine starts `fliks-server` and invokes the
programs below as **separate processes**, so they are aggregated alongside
Fliks rather than linked into it.

| Component | License | Source |
|---|---|---|
| fliks-engine (the video and streaming engine, built from the engine repository) | AGPL-3.0-or-later | https://github.com/fliks-app/engine |
| jellyfin-ffmpeg (ffmpeg / ffprobe, bundles libva, Intel iHD driver, oneVPL) | GPL-3.0-or-later | https://github.com/jellyfin/jellyfin-ffmpeg |
| intel-opencl-icd (amd64 only, Ubuntu archive) | MIT | https://github.com/intel/compute-runtime |
| MKVToolNix (`mkvmerge`, `mkvextract`) | GPL-2.0-or-later | https://mkvtoolnix.download |
| Chromaprint (`libchromaprint-tools`, `fpcalc`) | LGPL-2.1-or-later | https://github.com/acoustid/chromaprint |
| Tesseract OCR | Apache-2.0 | https://github.com/tesseract-ocr/tesseract |
| Tesseract trained data (`tesseract-ocr-*` language packs) | Apache-2.0 | https://github.com/tesseract-ocr/tessdata |
| subtile-ocr (compiled from crates.io) | GPL-3.0 | https://github.com/gwen-lg/subtile-ocr |
| pgsrip (PyPI) | MIT | https://github.com/ratoaq2/pgsrip |
| pysrt (PyPI, pgsrip dependency) | GPL-3.0 | https://github.com/byroot/pysrt |
| opencv-python-headless (PyPI, bundles an LGPL FFmpeg) | Apache-2.0 | https://github.com/opencv/opencv-python |
| ffsubsync (PyPI) | MIT | https://github.com/smacke/ffsubsync |
| libarchive (built into `fliks-server` on Linux through `libarchive2-sys`, reads CB7 and CBR) | BSD-2-Clause | https://www.libarchive.org |
| PostgreSQL client (PGDG archive, `pg_dump` for the backup before a migration) | PostgreSQL License | https://www.postgresql.org |
| ffmpeg-pitch (FFmpeg built with `--enable-gpl --enable-librubberband`, for key changes; license and source pointer in `/usr/share/doc/ffmpeg-pitch`) | GPL-3.0-or-later | https://ffmpeg.org |
| Rubber Band Library (`librubberband2`, Ubuntu archive, used by ffmpeg-pitch) | GPL-2.0-or-later | https://breakfastquay.com/rubberband/ |
| whisper.cpp (`whisper-cli` v1.9.5, built from the sha256-pinned release tarball with its Vulkan backend, for lyrics alignment) | MIT | https://github.com/ggml-org/whisper.cpp |
| Vulkan loader (`libvulkan1`, Ubuntu archive, used by whisper-cli; licence in `/usr/share/doc/libvulkan1`) | Apache-2.0 | https://github.com/KhronosGroup/Vulkan-Loader |
| Mesa Vulkan drivers (`mesa-vulkan-drivers`, Ubuntu archive, Intel and AMD; licences in `/usr/share/doc/mesa-vulkan-drivers`) | MIT and others (see the package) | https://www.mesa3d.org |
| ONNX Runtime (CPU build 1.31.1, loaded at run time by `fliks-engine` for the model jobs; `LICENSE` and `ThirdPartyNotices.txt` in `/usr/share/doc/onnxruntime`) | MIT | https://github.com/microsoft/onnxruntime |

## Server: provider plugins

`fliks-server` embeds the provider plugin archives pinned in `server/providers.lock` (`fliks.tmdb`,
`fliks.tvdb`, `fliks.openlibrary`, `fliks.bnf`, `fliks.googlebooks`, `fliks.audible`,
`fliks.audnexus`, `fliks.thexem`, `fliks.musicbrainz`, `fliks.fanarttv`, `fliks.lrclib`) at build time. They are built from
https://github.com/fliks-app/plugins and licensed **AGPL-3.0-or-later**, like Fliks; each plugin
folder there holds its own `LICENSE`.

## Server: karaoke models

No model weights ship in the image. An administrator downloads them on request from the model
page, which shows each licence before the download:

| Model | License | Source |
|---|---|---|
| Spleeter 2 stems (vocals, accompaniment), ONNX export published by sherpa-onnx | MIT | https://github.com/deezer/spleeter |
| SwiftF0 (voice pitch) | MIT | https://github.com/lars76/swift-f0 |
| Whisper small, ggml 5-bit conversion published by whisper.cpp | MIT | https://github.com/openai/whisper |
| wav2vec2 French CTC (XLSR-53 by Meta AI fine-tuned by Jonatas Grosman, converted to half-precision ONNX) | Apache-2.0 | https://huggingface.co/jonatasgrosman/wav2vec2-large-xlsr-53-french |
| wav2vec2 English CTC (Large LV-60 self-trained by Meta AI, converted to half-precision ONNX) | Apache-2.0 | https://huggingface.co/facebook/wav2vec2-large-960h-lv60-self |
| Omnilingual ASR CTC 300M (Meta AI), ONNX conversion published by OpenVoiceOS | Apache-2.0 | https://huggingface.co/facebook/omniASR-CTC-300M |

## Server: Windows and macOS apps

Both bundle the programs below; `fliks-engine` starts `fliks-server`, and the other programs run as
separate processes. The `karaoke/` programs ship with the engine's karaoke pack (macOS arm64 and
Windows x64 only, pinned in `engine.lock`).

| Component | License | Source |
|---|---|---|
| fliks-engine (release binary pinned in `engine.lock`) | AGPL-3.0-or-later | https://github.com/fliks-app/engine |
| jellyfin-ffmpeg (portable build) | GPL-3.0-or-later | https://github.com/jellyfin/jellyfin-ffmpeg |
| PostgreSQL (Windows: EDB binaries; macOS: Homebrew bottle) | PostgreSQL License | https://www.postgresql.org |
| ONNX Runtime (official release 1.31.1 in `karaoke/`, CoreML provider on macOS and CPU build on Windows, loaded at run time by `fliks-engine`; `LICENSE` and `ThirdPartyNotices.txt` in `karaoke/licenses/onnxruntime`) | MIT | https://github.com/microsoft/onnxruntime |
| whisper.cpp (`whisper-cli` v1.9.5 in `karaoke/`, Metal on macOS, for lyrics alignment) | MIT | https://github.com/ggml-org/whisper.cpp |
| ffmpeg-pitch (`karaoke/ffmpeg-pitch`, FFmpeg built with `--enable-gpl --enable-librubberband` and libopus, for key changes and stem encoding; license texts and source offer in `karaoke/licenses/ffmpeg-pitch/SOURCE`) | GPL-3.0-or-later | https://ffmpeg.org |
| Rubber Band Library (linked statically into ffmpeg-pitch) | GPL-2.0-or-later | https://breakfastquay.com/rubberband/ |
| Opus (`libopus`, linked statically into ffmpeg-pitch) | BSD-3-Clause | https://opus-codec.org |
| Microsoft Visual C++ runtime DLLs (Windows only) | Microsoft redistributable license | https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist |

The Windows ML runtime of Microsoft (the Windows App SDK framework package) is not distributed by Fliks: when
the user has installed it on the machine, `fliks-engine` loads it from there, under Microsoft's own terms, to
run karaoke models on the graphics card.

## Desktop client

The desktop client plays media through **mpv**. On Linux and macOS, libmpv is
loaded **into the Fliks process**; mpv's GPL-2.0-or-later terms are compatible
with Fliks' AGPL-3.0. The Linux and Windows builds link an FFmpeg configured with
`--enable-gpl --enable-version3`, so each is distributed under GPL-3.0. The macOS build
(DMG and Mac App Store) is LGPL: `desktop/scripts/build-libmpv-mac.sh` builds every library
below from the pinned upstream sources it names, and the app ships each licence with its
source URL in `Contents/Resources/licenses`.

| Component | License | Source |
|---|---|---|
| libmpv (Linux: built with `-Dgpl=true`, FFmpeg, libass, libplacebo and libunibreak linked statically) | GPL-3.0 | https://github.com/mpv-player/mpv |
| libmpv 0.41.0 (macOS, `-Dgpl=false`, one dylib with the libraries below linked statically) | LGPL-2.1-or-later | https://github.com/mpv-player/mpv |
| FFmpeg 8.1.2 (macOS, no `--enable-gpl` / `--enable-version3`) | LGPL-2.1-or-later | https://ffmpeg.org |
| libplacebo 7.351.0 (macOS) | LGPL-2.1-or-later | https://code.videolan.org/videolan/libplacebo |
| FriBidi 1.0.18 (macOS) | LGPL-2.1-or-later | https://github.com/fribidi/fribidi |
| libass 0.17.4 (macOS) | ISC | https://github.com/libass/libass |
| FreeType 2.14.3 (macOS) | FreeType License (FTL) | https://freetype.org |
| HarfBuzz 15.2.0 (macOS) | MIT | https://github.com/harfbuzz/harfbuzz |
| Little CMS 2.20 (macOS) | MIT | https://github.com/mm2/Little-CMS |
| dav1d 1.5.5 (macOS) | BSD-2-Clause | https://code.videolan.org/videolan/dav1d |
| libunibreak 6.1 (macOS) | zlib | https://github.com/adah1972/libunibreak |
| OpenSSL 3.5.9 (macOS, TLS for playback) | Apache-2.0 | https://www.openssl.org |
| mpv.exe and its DLLs (Windows: Fliks' mpv built by `desktop/scripts/build-mpv-windows.sh` against the MSYS2 UCRT64 packages, GPL variant) | GPL-3.0 | https://github.com/clementdelestre/mpv and https://packages.msys2.org |
| SDL3 (Linux, bundled with the compositor addon) | zlib | https://github.com/libsdl-org/SDL |
| libva-x11 and libXpresent (Linux .deb and AppImage, from the Ubuntu 24.04 archive, `libva-x11-2` and `libxpresent1`) | MIT | https://github.com/intel/libva and https://gitlab.freedesktop.org/xorg/lib/libxpresent |
| Electron (bundles Chromium) | MIT (Chromium: BSD-3-Clause and others) | https://github.com/electron/electron |

## Client: reader fonts and PDF viewer

The web and app clients copy the files below out of their npm packages at build time
(`client/angular.json` assets), so they ship as separate files.

| Component | License | Source | Use |
|---|---|---|---|
| Literata (`@fontsource-variable/literata`) | OFL-1.1 | https://github.com/googlefonts/literata | reader font; license text at `reader-fonts/literata/LICENSE` |
| Atkinson Hyperlegible (`@fontsource/atkinson-hyperlegible`) | OFL-1.1 | https://github.com/googlefonts/atkinson-hyperlegible | reader font; license text at `reader-fonts/atkinson-hyperlegible/LICENSE` |
| pdfjs-dist worker | Apache-2.0 | https://github.com/mozilla/pdf.js | PDF reader |
| OpenJPEG decoder (pdfjs-dist `openjpeg_nowasm_fallback.js`) | BSD-2-Clause | https://github.com/uclouvain/openjpeg | JPEG 2000 images in PDFs; license texts at `pdfjs/wasm/LICENSE_OPENJPEG` and `LICENSE_PDFJS_OPENJPEG` |
| JBIG2 decoder from PDFium (pdfjs-dist `jbig2_nowasm_fallback.js`) | BSD-3-Clause AND Apache-2.0 | https://pdfium.googlesource.com/pdfium | JBIG2 images in PDFs; license texts at `pdfjs/wasm/LICENSE_JBIG2` and `LICENSE_PDFJS_JBIG2` |

## Server: reaction emoji artwork

The watch-party reactions ship the animated artwork below, resized (see
`server/public/emoji/LICENSE.md`). It is the one modified third-party asset.

| Component | License | Source | Modification |
|---|---|---|---|
| Noto Emoji Animation (Google) | CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/) | https://googlefonts.github.io/noto-emoji-animation/ | resized to 72 px animated WebP |

## Emoji data

The watch-party reaction picker uses the two datasets below. Both are compiled from the Unicode
Consortium's emoji and CLDR data (Unicode-3.0).

| Component | License | Source | Use |
|---|---|---|---|
| emojibase-data | MIT | https://github.com/milesj/emojibase | localized names and groups, bundled as one lazy chunk per UI language |
| emojis (Rust crate) | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/rossmacarthur/emojis | server-side check that a reaction is a standard emoji |

## Server: KEPUB conversion

The `kepub` crate (`server/crates/kepub`) is a Rust port of the transformations of
**kepubify** (https://github.com/pgaskin/kepubify), linked into every server build. kepubify's
license applies to the ported logic:

> MIT License
>
> Copyright (c) 2016 Patrick Gaskin
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
> associated documentation files (the "Software"), to deal in the Software without restriction,
> including without limitation the rights to use, copy, modify, merge, publish, distribute,
> sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or
> substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
> NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
> NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
> DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## Mobile apps (Android and iOS)

The store apps wrap the web client with Capacitor and add the native components below. The npm
packages inside the web client are listed in `3rdpartylicenses.txt`, shipped next to this file.

| Component | License | Source | Use |
|---|---|---|---|
| Capacitor (iOS and Android runtimes, `@capacitor/*` plugins) | MIT | https://github.com/ionic-team/capacitor | native shell around the web client |
| AndroidX Media3 (`media3-exoplayer`, `-exoplayer-hls`, `-datasource`, `-ui`, `-session`) | Apache-2.0 | https://github.com/androidx/media | native Android player and media session |
| AndroidX MediaRouter | Apache-2.0 | https://developer.android.com/jetpack/androidx/releases/mediarouter | Cast route picker (Play and GitHub builds) |
| Google Cast SDK for Android (`play-services-cast-framework`) | Proprietary, Google Play Services terms | https://developers.google.com/cast | Chromecast sender (Play and GitHub builds) |
| Firebase Cloud Messaging (`firebase-messaging`) | Apache-2.0 (the Google Play Services it needs is proprietary) | https://github.com/firebase/firebase-android-sdk | push notifications (Play and GitHub builds) |
| Google Cast SDK for iOS (`google-cast-sdk`) | Proprietary, Google Cast SDK terms | https://developers.google.com/cast | Chromecast sender |

The Android `libre` flavor (no Google Play Services, no Firebase) is a build option and is not
published.

## Package-manager dependencies

npm, Cargo (the Rust crates linked into `fliks-server` and the provider plugins), Gradle, CocoaPods
and Swift packages declare their own licenses in their
respective manifests; this file covers the programs embedded outside them. The web client's npm
licenses are generated at build time into `3rdpartylicenses.txt`.
