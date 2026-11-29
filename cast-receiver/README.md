# Fliks Cast Receiver

Static HTML/JS shell that runs **on the Chromecast device** itself when a
Fliks user starts casting. Hosted at a single fixed URL (one for the
whole project) and registered once in Google Cast Developer Console.

The receiver is **user-agnostic**: it knows nothing about who you are or
what NAS you run. The Fliks sender app pushes a stream URL via the
standard Cast LOAD message, and the receiver plays whatever it gets.
Your media stays on your NAS — only the receiver shell is centralised.

## Architecture

```
┌─────────────────┐    LOAD message       ┌─────────────────────┐
│ Fliks (sender)  │  ───────────────────▶ │ Chromecast device   │
│ on phone/web    │   stream URL +        │ runs receiver shell │
└─────────────────┘   customData          │ from cast.fliks.…   │
        │                                 └──────────┬──────────┘
        │                                            │ HLS / MP4
        │                                            ▼
        │              same LAN              ┌─────────────────┐
        └──────────────────────────────────▶ │ User's NAS      │
                                             │ (auth via token │
                                             │  in URL)        │
                                             └─────────────────┘
```

## Files

- `index.html` — entry point loaded by the Chromecast.
- `edl.js`: EDL skip/mute policy (port of `client/src/app/core/utils/edl-policy.ts`).
- `cues.js`: skip cue and progress band policy.
- `lyrics.js`: joins the chunked lyrics document and finds the active line and each word's fill (`node --test lyrics.test.js`).
- `mixer.js`: sums 16-bit PCM sources at their gains and frames the mix as uncompressed FLAC in fragmented MP4 for MSE (`node --test mixer.test.js`; its decode test needs ffmpeg).
- `captions.js`: the sender's text track style as CSS for the receiver's own caption layer.
- `receiver.js` — boots CAF SDK, hooks LOAD/IDLE, applies subtitle defaults.
- `receiver.css` — branding, idle splash, `::cue` style.
- `fliks-icon.svg` — splash logo.
- `emoji/` — animated reaction emoji; copied in at deploy, not committed.

No build step. The directory is published as-is to GitHub Pages by
[`.github/workflows/deploy-cast-receiver.yml`](../.github/workflows/deploy-cast-receiver.yml).

## First-time setup (project owner)

1. **Enable GitHub Pages** for this repo:
   `Settings → Pages → Source = "GitHub Actions"`.
2. **Push** anything that touches `cast-receiver/`. The workflow
   publishes to `https://<owner>.github.io/<repo>/` (URL appears in
   the action's `deploy` step output).
3. **Register the receiver** in [Cast Developer Console](https://cast.google.com/publish/):
   - New application → Custom Receiver.
   - Receiver Application URL = the GitHub Pages URL from step 2.
   - Description: `Fliks`.
   - Note the **App ID** Google generates.
4. **Add your test Chromecast** in the console:
   `Cast Receiver Devices → Add` with the device's serial number
   (System → About on the Chromecast). Required for unpublished
   receivers — you can only cast to *your own* registered devices
   until the app is published for everyone.
5. **Wire the App ID into Fliks**:
   - `client/src/environments/environment.ts` →
     `castAppId: '<your_app_id>'`.
   - `client/android/app/src/main/res/values/strings.xml` →
     `<string name="cast_receiver_app_id"><your_app_id></string>`.
   - Both MUST be the same — they cover web and native paths.
6. Rebuild Fliks (`npm run build` for web, `npm run cap:build` for
   Android) and cast from a registered device.

## Publishing for end-users

Once the receiver is stable, in Cast Console submit it for **Publication**.
Google reviews (~hours to days) and once approved, anyone can cast — no
device-side registration needed.

## Local dev

The deploy workflow adds two gitignored folders; recreate them locally with the same step:
`cp -r server/public/emoji cast-receiver/emoji`, and Noto's `NotoColorEmoji.ttf` (CBDT, v2.051)
in `cast-receiver/fonts/` (the Cast OS ships no emoji font and its Chrome can't read COLRv1).

An unpublished app may load its receiver over plain HTTP from your LAN, so no tunnel is needed:

- Serve the folder: `cd cast-receiver && python3 -m http.server 8099 --bind 0.0.0.0`.
- Its Cast Console URL is `http://<your machine's LAN IP>:8099/` (the Chromecast can't load
  `localhost`). Give the machine a fixed address (DHCP reservation): when the IP changes, the
  console URL must be edited again.
- After editing the URL in the console, reboot the Chromecast: it keeps loading the old URL
  otherwise (an error page on the TV, no request in the server log).
- After editing receiver files, disconnect and cast again: a new session reloads the page.
- Debug it with Chrome DevTools at `http://<chromecast IP>:9222`.

## Developing the receiver

Test receiver changes without touching the prod app (`66BF4DAE`):

1. In the Cast Developer Console, create your own **unpublished** Custom Receiver whose URL is your
   local `cast-receiver/` server (see Local dev), and register your Chromecast under it.
2. Put its ID in `.env.local` at the repo root (gitignored; template in `.env.local.example`):
   `FLIKS_CAST_APP_ID=<your_app_id>`.
3. Dev builds pick it up, release builds always use the prod app:
   - Web dev server: `npm run start`, `start:docker` or `watch` in `client/` (they run
     `npm run cast-app-id` first; the dev container reads `.env.local` through `env_file`).
   - Desktop test builds: `npm run build:dev` in `client/`. A direct `ng serve` or `ng build -c development` fails until `npm run cast-app-id` has generated the file.
   - Android: `debug` builds only (`build.gradle` injects it as `cast_receiver_app_id`).
   - iOS: run `npm run cast-app-id` in `client/`, then build the Debug configuration.

An empty or missing value means the prod ID everywhere.

## Release and staging

The deploy workflow publishes the latest release tag at the site root (the prod app) and `main`
under `/staging/`. To try `main` on a real Chromecast before a release, register an unpublished
Custom Receiver whose URL is `https://<owner>.github.io/<repo>/staging/` and use its ID as your
`FLIKS_CAST_APP_ID`. Protocol changes reach released senders only with the release that carries them.

## customData contract

Sender sends, receiver reads:

```ts
{
  title: string,
  subtitle?: string,
  posterUrl?: string,
  mediaId?: number,    // Fliks media row id, for receiver-side actions
  edl?: { start: number; end: number; action: "cut" | "mute" | "commercial" }[],
  edlLabels?: { cut: string; commercial: string },  // notice texts, translated by the sender
  episodeId?: number,  // when applicable
  itemId?: number,     // the music track, whose media is the album
}
```

`textTrackStyle.customData.bottomMargin` (vh, on the LOAD and on EDIT_TRACKS_INFO) lifts the subtitles; missing means 5.

Party floaters, relayed by a sender on `urn:x-cast:media.fliks.app` (the first sender to send
one is followed until it disconnects). `img` is an absolute `http(s)` URL or null; the receiver
prefers its bundled `emoji/<code>.webp`, which the deploy workflow copies from `server/public/emoji`
because a plain-HTTP NAS cannot serve images to the HTTPS receiver. Test from DevTools with
`partyFloat({kind:'party_reaction', emoji:'🔥', username:'a', img:null})`.

```ts
{ kind: 'party_reaction', emoji: string, username: string, img: string | null }
{ kind: 'party_chat', id: number | string, username: string, text: string, sep: string }
{ kind: 'party_on' } // a party is on: the receiver loads its emoji font ahead of the first reaction
```

Lyrics of the playing music track, sent by the same sender (`karaoke.md` rule 28). The document is cut
at 40 000 characters so each message stays under the 64 KiB limit; a lower `seq` than the one held is ignored.
Lyrics show only while their `itemId` plays, and `lyrics_clear` (or the sender leaving) drops them.

```ts
{ kind: 'lyrics', itemId: number, seq: number, part: number, parts: number, data: string }
// the parts of one seq joined parse as { rows: {start?, end?, text, cues?: {start, end, byteStart, byteEnd}[]}[], offset: number, synced: boolean }
{ kind: 'lyrics_clear' }
```

The next music track, queued by the sender about 20 s before the end of the playing one: the receiver
holds it as the one item after the current, preloads it and moves on to it with no IDLE in between.
A new `queue_next` replaces it, `media: null` drops it, and a LOAD starts a new queue without it.
The sender follows the move from the media status, whose `customData.sid` turns to the queued one.

```ts
{ kind: 'queue_next', media: { url: string, contentType: string, title: string, subtitle: string, posterUrl: string, customData: object } | null, crossfadeS?: number }
```

`crossfadeS` (0 to 12, 0 or absent = hard cut) crossfades into the queued track. CAF plays one item at a time,
so the receiver starts the queued URL on a second audio element `crossfadeS` s before the end and fades the
CAF element out against it (equal power). When CAF moves on it seeks to the second element's position and the
two swap over in 400 ms; the media status, and so the sender's advance detection, changes at that move. No fade
when the track is shorter than twice `crossfadeS`, a mix plays, or the device cannot play the queued
`contentType` on a bare element (HLS); a seek, pause, new LOAD or error cancels it. `mixer.js` is not used: it
needs 16-bit PCM sources, which only stems have. The queued item is preloaded `max(15, crossfadeS + 8)` s ahead.

A mix plays several 16-bit PCM sources summed at their gains in the one media element, through MSE: a Cast
device runs one media element at a time and its Web Audio output does not keep real time. The sender declares
the mix, then LOADs `fliks-mix:<id>` (the token-bearing URLs stay out of `customData`). Each `url` takes
`from=<seconds>&to=<seconds>` and answers `audio/L16; rate=<r>; channels=<c>`, all sources alike, exposing
`Content-Range` for the length. The receiver asks for about 2 s at a time: Chrome buffers a whole response
in the page however slowly it is read, which on a Cast device leaves too little memory for the compositor. A `mix` with the same id and URLs changes the gains: the receiver remixes what it buffered
ahead (about 3 s) from just past the playhead, with no reload.

```ts
{ kind: 'mix', id: string, sources: { url: string, gain: number }[] }
```

A music track (a LOAD or queued item whose `customData` has an `itemId`) shows the music view: its
cover, title, artist and progress over its artwork blurred, its lyrics beside it.

Reserved for upcoming features (skip-intro markers, queue auto-next,
watch-next on STOP). Add fields here and parse them in `receiver.js`'s
LOAD interceptor.
