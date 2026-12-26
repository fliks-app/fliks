# Store listing assets

Everything a store asks for **around** the app package: listing icons, banners,
the description documents and the screenshots. Icons, banners and documents live in one
directory per store; screenshots are shared by all stores in `screenshots/`.

In-app assets are **not** here — they are build inputs and stay next to the
code that packages them:

| What | Where |
|---|---|
| Tizen home icon (1024×1024) | `client/tizen/icon.png` |
| webOS icon (400×400) + splash (1920×1080) | `client/webos/icon.png`, `splash.png` |
| tvOS App Icon layers + Top Shelf | `appletv/Sources/Resources/Assets.xcassets/` |
| iOS app + marketing icon (1024×1024) | `client/ios/App/App/Assets.xcassets/AppIcon.appiconset/` |
| Android launcher icon | `client/android/app/src/main/res/mipmap-*/` |
| Brand logo / icon sources (SVG) | `client/public/fliks-logo*.svg`, `fliks-icon.svg` |

Signed packages are never committed — CI produces them (`tizen-publish.yml`
keeps the store-signed widget as a build artifact, deliberately not a public
release asset, because a signature embeds the author certificate).

---

## screenshots/: shared by every store

One tree, `screenshots/<locale>/<device>/NN-*.jpg`. A device set is stored once and every store that
takes that device reads it from here, so no image is duplicated between stores. `NN-` is the upload
order, the rest names the scene (`04-movie-detail-big-buck-bunny.jpg`).

| Device | Size | Used by |
|---|---|---|
| `phone` | 1080x2340 | Google Play |
| `tablet` | 2560x1600 landscape | Google Play, both the 7-inch and 10-inch slots |
| `tv` | 1920x1080 | Google Play TV, Amazon Fire TV, Samsung, LG (`store/tools/lg-screenshots.py` resizes to 1280x720) |
| `iphone` | 1206x2622 | App Store; the required size, slot `APP_IPHONE_61` per fastlane's deliver table |
| `ipad` | 2064x2752 portrait | App Store (`APP_IPAD_PRO_3GEN_129`) |
| `appletv` | 3840x2160 | App Store tvOS |
| `mac` | 2560x1600 | Mac App Store, the app window |
| `web` | 1920x1080 | The web client with no browser frame: TrueNAS app catalog, docs |

Every set is captured against a demo server in en-US and fr-FR, with the same scenes (home, movies
list, genres, Big Buck Bunny detail, player, search) where the device allows. Apple stores take PNG or
JPEG without alpha and with exact dimensions; keep files JPEG q92 4:4:4.

How each set is captured:

- `phone`, `tablet`, `tv`: the debug APK on Android 16 emulators, phone in portrait (landscape
  player), tablet landscape (10-inch), TV the Android TV image; status bar in demo mode (9:41).
- `iphone`, `ipad`: the iOS app in the iPhone 17 and iPad Pro 13-inch simulators. Playback needs the Mac
  unlocked: a locked session has no audio output, and WebKit's GPU process aborts when the player starts it.
- `appletv`: the tvOS app in the Apple TV 4K simulator, driven by a UI test. No genres view and no trending
  on tvOS, so that set skips those two scenes and its search shot shows a query's results.
- `mac`: the released desktop client's window at its default 1280x800 on a Retina screen.
- `web`: the web client in Chromium (kiosk, 1920x1080) on a virtual display.

The player shows no translated text, so each device's `05-player-*` is captured once and the same file
serves every locale. The capture scripts drive each app against the demo server (sign-in, library names in the capture
language) and live outside this repo, next to that server.

---

## Pushed at release

A stable release tag pushes these screenshots to the stores that have an API, inside the publish step
each already runs. A set is only replaced when it differs from the store's (checksums, in order), except on
Amazon, whose API returns no checksum. A locale the store has no listing for is skipped.
On App Store Connect the repo is authoritative per platform: for a locale that has any of the platform's
device dirs, a store set with no local dir is removed at the next release. Only the devices a platform
owns count (an iOS locale is judged on `iphone` and `ipad` only).

| Store | Script | Devices pushed |
|---|---|---|
| Google Play | `.github/scripts/play-publish.py` | `phone`, `tablet` (both tablet slots), `tv` per locale with a listing |
| App Store (iOS) | `.github/scripts/asc-submit.py` | `iphone`, `ipad` |
| App Store (tvOS) | `.github/scripts/asc-submit.py` | `appletv` |
| Mac App Store | `.github/scripts/asc-submit.py` | `mac` |
| Amazon Appstore | `.github/scripts/amazon-publish.sh` | `tablet`, `tv` (Fire TV), and the `store/amazon/` icons and Fire TV background, per locale with a listing |

Apple only takes screenshot changes while the version is editable, so they are synced just before the
submission. Samsung and LG have no API: those are uploaded by hand.

Amazon's API takes no Vega OS package: after a release, upload its `Fliks-<version>-vega-armv7.vpkg` in the
Developer Console, on the Vega OS track of the same listing. Texts and images are shared with the APK.

---

## Publishing secrets

Repo secrets the release workflows need. Tizen: `client/tizen/README.md`; Windows signing: `windows/README.md`.

### Android (`android-publish.yml`)

- `ANDROID_UPLOAD_KEYSTORE_BASE64`, `ANDROID_UPLOAD_KEYSTORE_PASSWORD`, `ANDROID_UPLOAD_KEY_ALIAS`,
  `ANDROID_UPLOAD_KEY_PASSWORD`
- `ANDROID_GOOGLE_SERVICES_JSON_BASE64` (optional: without it the build has no push)
- `PLAY_STORE_SERVICE_ACCOUNT_JSON`
- `AMAZON_APPSTORE_CLIENT_ID`, `AMAZON_APPSTORE_CLIENT_SECRET`, `AMAZON_APPSTORE_APP_ID`

The release also gets `android-version.json` (AGP's output metadata), which F-Droid's update check reads.
A tag that lands while Amazon still reviews the previous release is skipped with a warning (the next tag
ships); an `amazon_tag` dispatch then fails.

### Apple (`appstore-publish.yml`, `tvos-publish.yml`)

Both use the same secrets (an Apple Distribution certificate covers every platform of the team):

- `APPSTORE_API_KEY_ID` (10 characters, shown next to the key)
- `APPSTORE_API_ISSUER_ID` (UUID at the top of the Keys page)
- `APPSTORE_API_KEY_P8_BASE64` (the `.p8` file, base64-encoded: `base64 -i AuthKey_XXX.p8 | pbcopy`)
- `IOS_DIST_CERT_P12_BASE64`, `IOS_DIST_CERT_PASSWORD`
- `APPLE_TEAM_ID`

Mint the API key in App Store Connect → Users and Access → Keys → App Store Connect API → "+", with role
"App Manager" or "Admin" (submitting for review needs one of them). The `.p8` downloads only once.

One-time tvOS setup: add the tvOS platform to the existing `media.fliks.app` record in App Store Connect
(same bundle id as iOS, which keeps both under one listing).

---

## samsung/ — Samsung Apps TV Seller Office

| Slot | File | Requirement |
|---|---|---|
| Logo Asset With Transparency | `icons/logo-1920x1080.png` | 1920×1080, 32-bit PNG (RGBA), ≤ 300 KB |
| Background Image | `icons/background-1920x1080.jpg` | 1920×1080, 24-bit PNG or JPG, ≤ 300 KB |
| 512×423 Full Color Asset | `icons/fullcolor-512x423.png` | exactly 512×423 PNG, ≤ 300 KB |
| Screenshots | `screenshots/<locale>/tv/` | the shared TV set, 1920×1080, shown in file-name order |
| App Description | `app-description.pptx` | mandatory document; missing sections get the app rejected |

The 16:9 and 1:1 assets are generated by Seller Office from the logo and the
background; the 512×423 one is not, it must be uploaded separately.

### Getting the signed package for a submission

`tizen-publish.yml` signs on every release tag. The signed widget is a build
artifact rather than a release asset, so fetch it from the tag's run:

```bash
run=$(gh run list --workflow=tizen-publish.yml --branch v2.1.0 --limit 1 \
        --json databaseId -q '.[0].databaseId')
gh run download "$run" -n tizen-wgt -D /tmp/fliks-wgt
# → /tmp/fliks-wgt/store/Fliks-2.1.0-store.wgt   the file to upload
# → /tmp/fliks-wgt/Fliks-2.1.0.wgt               unsigned, same as the release asset
```

Artifacts expire after 7 days. Past that, re-run the workflow on the tag
(`gh workflow run tizen-publish.yml --ref v2.1.0`) — or sign locally from the
same staged bundle, see `client/tizen/README.md` §3.

`app-description.pptx` fills Samsung's own `App_Description_template_eng`
(v1.42) — UI structure, usage scenario including log-in, menu descriptions,
key policy, languages. It carries the demo-server credentials testers need,
since the app is useless without a server to pair with.

## lg/ — LG Content Store (Seller Lounge)

| Slot | Requirement |
|---|---|
| Store icon | 400×400 PNG, uploaded in Seller Lounge and auto-resized there |
| Screenshots | 1 primary + up to 5 secondary; LG recommends 960×540 or 1280×720. Taken from the shared TV set (`screenshots/<locale>/tv/`): `store/tools/lg-screenshots.py <outdir>` writes it at 1280×720 |

LG documents that most rejections come from images at the wrong size, so check
each one before submitting. The packaged icon (`client/webos/icon.png`) already
is 400×400 and can be reused as the store icon; `appinfo.json` points both
`icon` and `largeIcon` at it, where webOS docs describe 80×80 and 130×130
in-package icons — worth revisiting only if LG ever flags it.

## android/ — Google Play Console

| Slot | File | Requirement |
|---|---|---|
| App icon | `icon-512x512.png` | 512×512, 32-bit PNG, ≤ 1 MB |
| Feature graphic | `feature-graphic-1024x500.png` | exactly 1024×500, JPG or 24-bit PNG, **no alpha** |
| TV banner | `banner-tv-1280x720.png` | 1280×720, no alpha — mandatory for the Android TV listing |
| Screenshots | `screenshots/<locale>/<device>/` | 2 to 8 per device, 320–3840 px per side, max 2:1 |

Android TV submissions get rejected for a missing full-size banner, so it is not
optional here even though the phone listing does not use it.

## ios/ — App Store Connect

| Slot | File | Requirement |
|---|---|---|
| iPhone 6.3" screenshots (required) | `screenshots/<locale>/iphone/` | exactly 1206×2622 or 1179×2556 (and landscape), 1 to 10 |
| iPad 13" screenshots | `screenshots/<locale>/ipad/` | exactly 2064×2752 or 2752×2064, 1 to 10 |
| Creative asset: Header | `creative-asset-5244x2950.png` | 5244×2950 PNG (universal 16:9), or 3840×1646 |

PNG or JPEG, RGB, **no alpha**, and the pixel dimensions are exact — there is no
tolerance. Apple's spec page: "To submit your app, you must provide screenshots for
the following required display sizes: iPhone: At least one screenshot for iPhone
with Dynamic Island (medium display)", i.e. 1206×2622 or 1179×2556, so `iphone`
is the only iPhone set; Apple scales it down for the other sizes. The API has no
6.3" display type: `iphone` goes to `APP_IPHONE_61`, the 6.1-inch class, which Apple's page lists as
the medium Dynamic Island size. If Apple rejects it the release fails. No icon here: App Store Connect reads the 1024×1024 marketing icon from
the app bundle's asset catalog.

The creative asset is the product page header (iOS 27 and later). Apple's
universal template keeps key art inside a 1402×962 safe area at (1921, 660); the
rest is cropped per device. It is the brand logo, rendered with headless Chrome,
over the tvOS App Store icon's background layer. The Search Results slot stays
empty on purpose: App Store search then shows the screenshots instead.

---

## Regenerating

Both generators are reproducible and take the brand SVGs as their only input:

```bash
store/tools/samsung-icons.sh              # → samsung/icons/
store/tools/android-banner.sh             # → android/banner-tv-1280x720.png
uv run --with python-pptx python store/tools/samsung-app-description.py
```

The TV banner reuses the tvOS App Store icon's background layer, so the two TV
stores share one gradient — replacing it in `appletv/` reflows into the banner.

The description document embeds the shared TV screenshots (`screenshots/en-US/tv/`), so
regenerate it after replacing them.
