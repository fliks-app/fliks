# Vega OS (Fire TV) build & deploy

Fire TV Sticks sold since late 2025 run Vega OS, which has no APKs: the app is a `.vpkg`.
Fire TVs on Android keep using the Android TV app.

`client/vega/` is a React Native for Vega app holding one WebView. Unlike Tizen and webOS, the web
client is **not bundled**: a page under `file:///pkg/assets` has the origin `null`, so Chromium blocks
its ES modules and the server refuses its API calls. The app asks for the server address on a small
bundled page, then opens the web client that server serves.

## 1. Prerequisites

- The [Vega SDK](https://developer.amazon.com/docs/vega/latest/install-vega-sdk.html), then
  `source ~/vega/env`
- `zip`, `node`, `npm`
- On the stick: Settings > My Fire TV > Developer Options > Developer Mode

```bash
vega exec vda connect <STICK_IP>:5555
```

## 2. Build, install, run

From `client/`:

```bash
npm run vega:build
# -> dist/Fliks-<version>-vega-{armv7,aarch64,x86_64}.vpkg; the sticks are armv7

vega device install-app -d <STICK_IP>:5555 -p dist/Fliks-<version>-vega-armv7.vpkg
vega device launch-app -d <STICK_IP>:5555 -a media.fliks.app.main
```

The version comes from `client/package.json`, and the build number from it too (7.7.2 is 7007002).
The build also generates the splash, the logo and the page's texts from the existing assets and the
`public/i18n` files of the web client.

## 3. Debug

DevTools only answer on a debug build:

```bash
npm run vega:build -- --debug
vega exec vda -s <STICK_IP>:5555 forward tcp:9229 tcp:9229
# then chrome://inspect, or http://localhost:9229
```

Screenshots taken there show the video black: it is drawn on a separate plane. The stick's own tool
sees it, along with the system keyboard: `gwsi-tool-screenshooter /tmp/scratch/a.png` in
`vda shell`, then `vda pull`. Never draw the `<video>` into a canvas, it kills the app.

Remote keys can be sent from the computer:

```bash
vega exec vda -s <STICK_IP>:5555 shell inputd-cli button_press KEY_BACK
```

## 4. How the shell and the web client talk

The page calls `window.ReactNativeWebView.postMessage` with a string:

| Message         | Sent by      | Effect                                                    |
| --------------- | ------------ | --------------------------------------------------------- |
| `exit`          | both         | closes the app                                            |
| `change-server` | web client   | opens the address page, in place of the `/setup` route    |
| `ready`         | address page | hides the splash                                          |
| `probe <url>`   | address page | the app fetches the url and answers through `onProbe`     |

A server is accepted when its `index.html` carries `<meta name="fliks-vega-shell">`. A Fliks server
without it is too old for the app, and the page says so.
