# Fliks desktop client (Linux) — rebuild / run / test

Native desktop client (macOS/Windows/Linux target; Linux is the dev platform).
A **thin client**: it connects to a remote Fliks server like the mobile apps —
it is NOT the menu-bar server host under `macos/`.

## Architecture (why the build has three parts)

- **Electron** loads the Angular client **offscreen** (`offscreen: true,
  transparent: true`) and paints it to a BGRA bitmap.
- A **native N-API addon** (`native/compositor/addon.cc`, SDL3 + GL 4.3 core) owns
  the single visible window, borderless: it draws its own title bar and rounds its
  corners through the alpha channel (GNOME draws no frame for Wayland clients, and
  libdecor's GTK plugin refuses a non-main thread). It composites **mpv video** (rendered into a GL FBO
  via libmpv's render API) under the **Angular UI bitmap**.
- Embedded **mpv** comes from a self-contained static **libmpv** (render API).
- ⚠️ **Three mpv backends — know which one you're debugging.**
  1. **Linux** — mpv runs **inside the native C++ addon** (`native/compositor/
     addon.cc`, libmpv render API, self-compositing SDL/GL window); its
     property/event plumbing (`time-pos`, `demuxer-cache-time`,
     `paused-for-cache`, `timeUpdate`, `stateChanged`) lives in addon.cc + the
     `LibmpvAddonPlayer` (`src/main/mpv/libmpv-addon-player.ts`, a `PlayerBackend`, shared with macOS).
  2. **Windows** — `MpvPlayer` (`src/main/mpv/mpv-player.ts`) spawns an mpv
     **subprocess** embedded via `--wid` into a child HWND, controlled over
     JSON-IPC. **NOT used on Linux or macOS.**
  3. **macOS**: `LibmpvAddonPlayer` (the same class as on Linux; `src/main/mpv/mac-addon.ts` loads the addon) wraps the
     **in-process** libmpv addon `native/player_mac/addon.mm`, which renders into
     a `CAMetalLayer` (render API, `vo=libmpv`, `hwdec=videotoolbox`,
     EDR/HDR-capable). mpv's subprocess `--wid` doesn't embed on macOS (0.41
     ignores the handle and opens its own window), so it CAN'T use backend #2.
     `PlayerSession` keeps it in **one window**: the layer's view sits right above
     the window's vibrancy view, under Chromium's compositor view. `vibrancy` is
     what makes the window translucent for Chromium (a page with alpha, cleared
     every frame) while keeping its title bar; a clear `backgroundColor` alone
     leaves Chromium treating its surface as opaque, so stale pixels pile up.
     AppKit then moves, resizes and animates video and UI together. Full screen
     animates the window's own frame (`live_fullscreen.mm`), so the page and the
     video keep drawing instead of AppKit's cross-fade of two snapshots taken
     before either redraws. A resize never waits for the video: its layer scales
     the last frame until mpv renders one at the new size.

  `PlayerSession.createPlayer()` picks #2/#3 by platform (Linux builds its backend in `index.ts`); all
  implement `PlayerBackend` (`src/main/mpv/player-backend.ts`), and `PlayerHost` (`window/player-host.ts`)
  owns the backend of all three: its start (`whenReady`, which the player IPC awaits), the Windows mpv respawn
  and the teardown order. All three share
  `src/main/mpv/subtitle-style.ts` (`mpvSubtitleProps`), `tracks.ts`
  (`parseTracks`), `load-options.ts` (the file-local `loadfile` options: `sid=no`,
  `alang`, `start`) and `first-frame-gate.ts` (`load()` resolves on first frame).
- This single-window compositor is the only model that works under **Mutter/X11**:
  an embedded mpv child window can't be composited beneath a sibling transparent
  overlay there, so we composite ourselves.
- Consequence: **HDR is SDR-tonemapped on Linux** (self-compositor render API
  uses `vo_gpu`, not gpu-next). Video plays; it just isn't true-HDR on screen.
  **Windows** spawns mpv as a subprocess with `--vo=gpu-next`, which reshapes
  Dolby Vision (and tonemaps HDR10/HLG) through libplacebo and outputs HDR10
  when the display reports headroom. On **macOS** the CAMetalLayer uses an
  RGBA16F backing + a **content-adaptive color
  pipeline** (`ApplyLayerColorConfig` in `native/player_mac/addon.mm`): on each
  video-reconfig it classifies the stream from `video-params/gamma`+`primaries`
  (SDR-709 / SDR-P3 / HDR10-PQ / HLG) and sets a matched
  {mpv `target-prim`/`-trc`/`-peak` ↔ `CALayer.colorspace` ↔
  `wantsExtendedDynamicRangeContent`} triple. EDR engages only when the display
  reports headroom **and** the float backing was obtained; otherwise mpv
  tone-maps down to the SDR pair. `target-colorspace-hint` is deliberately **not**
  set — it is inert on the render API (needs `vo=gpu-next` + a compatible
  swapchain). `FLIKS_HDR=no` forces the whole pipeline to SDR. On-device
  validation + a `CAMetalLayer` migration for `CAEDRMetadata` are tracked in #605.
  Dolby Vision P5 can't be reshaped locally on macOS: the render API only offers
  `gl_video`, which never applies the RPU, and has no gpu-next backend (upstream
  mpv PR #16818 is still a draft), so P5 stays a server transcode.

The three buildable units: **native addon** (C++), **main/preload bundle**
(esbuild), **Angular client** (`../client`).

## Dependencies (first-time setup)

System packages (Debian/Ubuntu) — the C++ addon compiles against these via
`pkg-config` and node-gyp needs a C++17 toolchain:
```bash
sudo apt install -y build-essential python3 pkg-config \
  libsdl3-dev libgl1-mesa-dev libegl1-mesa-dev libmpv-dev
```
- `build-essential` + `python3` → node-gyp.
- `pkg-config` + `libsdl3-dev` + `libgl1-mesa-dev` + `libegl1-mesa-dev` →
  the addon links SDL3 / desktop GL / EGL. Ubuntu 24.04 has no SDL3: the release
  builds it with `scripts/build-sdl3-linux.sh` and ships `native/vendor/libSDL3.so.0`,
  found through the addon's RUNPATH. Desktop GL, not GLES: mpv drops
  compute shaders on any GLES context, and they drive its HDR peak detection.
- `libmpv-dev` → addon **compiles** against mpv's headers (`client.h`,
  `render_gl.h`). Runtime uses the vendored self-contained libmpv below, not the
  system one.

Node packages (Node ≥ 20):
```bash
cd desktop && npm install
```

## Prerequisite: vendored libmpv (gitignored)

The runtime libmpv lives under `native/vendor/` and is **not in git** (`vendor/`
is ignored). `scripts/fetch-libmpv.sh` downloads this OS's build pinned in `desktop/libmpv.lock`
(sha256) from the `libmpv` release. Every OS builds the same mpv, the tag of the fork that
`scripts/mpv-source.sh` pins (upstream release + the fixes Fliks carries); after changing the build
scripts, run `gh workflow run libmpv.yml --ref <branch>`: it builds the three and prints the new lock lines. It must be
*self-contained* with hidden FFmpeg symbols, or Electron's bundled libffmpeg
clashes with libmpv's FFmpeg and crashes (`free(): invalid pointer` / abort).
Override the path with `FLIKS_MPV_PATH`.

**Linux** — `native/vendor/libmpv.so.2` (~31 MB self-contained static). Build it
with the build script, which drives mpv-build in a container and runs the
kill-switches itself:
```bash
desktop/scripts/build-libmpv-linux.sh           # ubuntu:24.04 → glibc 2.39 floor
BASE=ubuntu:22.04 desktop/scripts/build-libmpv-linux.sh
```
The base image is the minimum glibc every user of the `.deb` / AppImage then needs,
so it is an LTS rather than the newest release. Anything whose soname churns between
distro releases (libass, libplacebo, libunibreak) is linked statically and the
features that dragged in the rest (bluray, rubberband, drm/wayland EDID) are off —
a dynamic dep on one of those is what breaks the blob on a distro upgrade.
`vendor-libmpv-linux.sh` is the other half, at release time: it bundles next to the
lib the two SONAMEs a stock desktop still lacks. It guards on the exact `DT_NEEDED`
set, so a rebuilt libmpv means re-deriving its list.
Kill-switch (MUST print nothing):
```bash
nm -D native/vendor/libmpv.so.2 | grep ' av_'
```

**macOS** — `native/vendor/libmpv.dylib`, one self-contained dylib (FFmpeg, libass,
libplacebo, OpenSSL 3 and the rest linked statically; only `mpv_*` exported). Build it from
source with the same pins as Linux (LGPL-2.1, deployment target 13.0); needs Xcode CLT,
meson, ninja, pkg-config, git. Homebrew libraries are never used:
```bash
desktop/scripts/build-libmpv-mac.sh     # ~/.cache/fliks-libmpv-mac, then verify-libmpv-mac.sh
```
The dependency prefix is cached between runs (stamp per pinned version); the libmpv headers
the addon compiles against go to `native/.libmpv/include`, as with `fetch-libmpv.sh`.
`verify-libmpv-mac.sh` (MUST pass) rejects non-`mpv_*` exports, non-system dependencies and a
GPL/nonfree FFmpeg; `verify-minos-mac.sh` rejects a Mach-O that needs a newer macOS than
`mac.minimumSystemVersion`.

**Windows**: `native/vendor/mpv.exe` and its DLLs, built by `scripts/build-mpv-windows.sh` in an
MSYS2 UCRT64 (x64) or CLANGARM64 (ARM64) shell. Each architecture has its lock line, its CI leg
and its Velopack channel (`win`, `win-arm64`); ARM64 packages with `npm run dist:win:arm64`.

## Build

Run from the repo root unless noted. Use **absolute paths** or `cd` inside one
compound command (a bare `cd` between tool calls can prompt for permission).

1. **Native addon** (after editing `native/compositor/addon.cc`,
   `native/player_mac/addon.mm`, or `binding.gyp`). Targets the Electron 45 ABI.
   `binding.gyp` builds only the current OS's target (`fliks_compositor` on
   Linux, `fliks_player_mac` on macOS):
   ```bash
   # Linux:
   cd desktop/native && ../node_modules/.bin/node-gyp rebuild \
     --target=45.0.0 --dist-url=https://electronjs.org/headers --arch=x64
   # macOS (Apple Silicon):
   cd desktop/native && ../node_modules/.bin/node-gyp rebuild \
     --target=45.0.0 --dist-url=https://electronjs.org/headers --arch=arm64
   ```
   Output: `native/build/Release/fliks_compositor.node` (Linux) or
   `fliks_player_mac.node` (macOS).
   Windows builds `fliks_smtc_win.node` (System Media Transport Controls, C++/WinRT) the same way
   with `--arch=x64` or `--arch=arm64`; its `binding.gyp` target is `OS=='win'`.

2. **Main + preload bundle** (after editing `src/main/**` or `src/preload/**`):
   ```bash
   cd desktop && npm run build      # esbuild → dist/main/index.cjs + dist/preload/index.cjs
   # or just the main bundle: npm run build:main
   ```

3. **Angular client** (after editing `../client/**`):
   ```bash
   cd client && npm run build:dev
   ```
   - `--output-path` is overridden by `angular.json`; output always lands in
     `client/dist/client/browser`.
   - `client/dist/` has root-owned PWA assets (EACCES on overwrite), so the
     desktop app reads from a `/tmp` copy instead. After every client build:
     ```bash
     rm -rf /tmp/fliks-verify/browser && mkdir -p /tmp/fliks-verify/browser \
       && cp -r client/dist/client/browser/. /tmp/fliks-verify/browser/
     ```

**What to rebuild for a given edit:** addon.cc → step 1 (`dev-linux.sh` does it by itself when
`addon.cc` is newer than the built `.node`; a stale addon ignores new `load()` fields such as
`fileOptions` or `startPaused`). A new worktree has no `.node`, or a stale copy: run step 1 there
before its first launch (`strings fliks_compositor.node | grep startPaused` tells). `src/main`/`src/preload`
→ step 2. `client/**` → step 3 (+ the `/tmp` sync). Only the changed unit needs
rebuilding; the addon is reloaded fresh on each Electron start.

## Mac App Store build

`npm run dist:mas` (electron-builder `mas` target, `electron-builder.yml` `mas:`) builds the store
`.pkg` under `media.fliks.app` with the MAS Electron binary, the sandbox entitlements in
`build/entitlements.mas*.plist` and the provisioning profile at `build/embedded.provisionprofile`
(gitignored; CI writes it from `MAS_PROVISIONING_PROFILE_BASE64`). libmpv ships in
`Contents/Frameworks` there (`process.mas` in `mac-addon.ts`), and `process.mas` turns the
in-app updater off (`updater.ts` reports `storeManaged`). The `mas` leg of `desktop-release.yml`
validates the package against App Store Connect on every run and uploads it on a stable `v*` tag
when the repository variable `MAS_ENABLED` is `true`.

Local sandbox check on a Mac: `electron-builder --mac mas-dev --arm64 -c.mas.type=development` with a
macOS development profile that lists the Mac by its **Provisioning UDID** (System Information,
Hardware); a profile listing the hardware UUID gets the app killed at launch (exit 137).

## Run

From `desktop/` (Electron resolves `.` and `node_modules` there):
```bash
cd desktop && FLIKS_WEB_DIR=/tmp/fliks-verify/browser DISPLAY=:0 \
  ./node_modules/.bin/electron . --no-sandbox
```
Launch it as a **background task** so its stdout (logs) accumulates and you keep
working. `app.disableHardwareAcceleration()` is set: Chromium's GPU process
can't init on this box, so OSR uses CPU readback.

### Env vars

| var | default | purpose |
|-----|---------|---------|
| `FLIKS_WEB_DIR` | packaged `web/` | dir of the built Angular `index.html` |
| `FLIKS_MPV_PATH` | `native/vendor/libmpv.so.2` | self-contained libmpv |
| `FLIKS_HWDEC` | `no` (Linux) / `videotoolbox` (macOS) | mpv `hwdec` (e.g. `auto-copy`) |
| `FLIKS_MPV_LOGLEVEL` | `v` | libmpv log level (`warn` to quiet, `debug` for more) |
| `FLIKS_HDR` | enabled | macOS only: set to `no` to force SDR end-to-end (8-bit backing, no EDR, no PQ/HLG targets). Any other value enables the content-adaptive HDR pipeline. |

## Process management

Kill by **comm name**, never by `-f` path (that also matches your own shells):
```bash
pkill -x electron        # NOT  pkill -f .../desktop
```

## Logs (in the Electron stdout)

- `[compositor]` — native addon (GL/mpv init, fullscreen, resize).
- `[mpv]` — libmpv (verbose: every HLS segment URL + HTTP status; decode/render).
- `[renderer]` — Angular console.
- `[ipc]` / `[input]` — main process (load URLs, SDL input forwarding).

## Testing against a server

- The server URL is chosen **in-app** on the native server-setup screen. Point it
  at a local server or prod there.
- **Local server**: the dev stack of `docker-compose.dev.example.yml`, the engine
  front door on `localhost:3000` forwarding to `server` (`fliks-server`, cargo watch
  on `server/`). JWT secret `dev-secret` (the compose example).
- Prod (`fliks.delestre.me`) is a different machine — you can't inspect its files.

## Known constraints / gotchas

- **HDR** → SDR tonemap only on **Linux** (see Architecture). Expected there,
  not a bug. **Windows** (gpu-next) reshapes Dolby Vision and passes through
  HDR10/HLG on displays with headroom. **macOS** (EDR passthrough) passes
  through HDR10/HLG only: `addon.mm` has no Dolby Vision RPU handling, so a DV
  file falls back to whatever base layer/tonemap mpv produces without it. Both
  fall back to SDR tonemap when the display reports no headroom.
- **Resume into a transcode** (seek to a high segment): the engine produces
  seg-0/init a beat after the playlist. mpv is configured to **reconnect on HTTP
  4xx/5xx** (`demuxer-lavf-o` for the hls manifest, `stream-lavf-o` for every
  other open, both in `shared/mpv-stream-options.ts`) so it retries like Shaka
  instead of aborting on the first 404/503.
- `isNative` is true for Electron (the UA matches `\bElectron\/`), so the desktop
  resolves to the `DESKTOP` engine kind (`client/.../engine-traits.ts`), which
  sets `probesSegZero: true` (Shaka-like: the engine pre-spawns the seg-0 companion).
