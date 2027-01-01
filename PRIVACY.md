# Privacy Policy

_Last updated: 1 January 2027_

Fliks is an open-source self-hosted media server. This document
describes which data is collected, by whom, and how it is used in the
context of the Fliks application (web, Android, iOS, Android TV,
Apple TV) and the Fliks Chromecast receiver.

## In a nutshell

- **Fliks (the publisher of the software) operates no central server**
  receiving your data. Every user hosts their own Fliks instance on
  their own hardware. The one exception is the optional push relay,
  disabled by default, described in [Push notifications](#push-notifications).
- The mobile / web app talks **to your Fliks server**, and to the few
  services listed in [Third-party services](#third-party-services) for
  casting, notifications, trailers, voice chat and app updates. It does
  not communicate with any third party for analytics, advertising,
  tracking, or profiling purposes.
- The only data Fliks ever processes is the data you record yourself
  on your own instance (media library, user accounts, watch history).

## Data stored locally on the device

The Fliks application (web and mobile) stores the following data
locally, on the user's device only:

- **Authentication tokens** (JWT) used to keep you signed in to your
  Fliks server after first login, one session per account and per
  server so you can switch profiles without signing in again. On Apple TV
  they live in the system keychain; on iPhone and iPad they live in the
  app's private preferences, inside the app sandbox;
- **Push notification keys** (iPhone and iPad, Android): when you turn
  notifications on, a key pair made for that sign-in, so that notifications
  can be decrypted on the device. On iPhone and iPad it is kept in the
  keychain, shared with the app's notification extension and not synced to
  other devices; on Android it is wrapped by the Android Keystore;
- **Playback preferences** (preferred audio language, subtitle
  language, subtitle size / colour, etc.);
- **Playback cache** (pre-fetched HLS segments, sprite sheets for the
  seek-bar preview) — automatically purged on app shutdown or
  expiration;
- **Home page cache** (titles and artwork addresses of the rows last
  received from your server) so the app can show its previous state
  while it refreshes;
- **Server configuration** (the URL of the Fliks server you use,
  picked by you on first connection).

This data never leaves your device. Uninstalling the application
removes it entirely.

## Data processed by your Fliks server

When you install your own Fliks instance, the server stores the
following on **your infrastructure** and under your **exclusive
control**:

- User accounts (username, hashed password, role, avatar);
- Media catalogue imported from your sources (TMDB, Radarr, Sonarr,
  etc.);
- Watch history, playback progress, intro / outro markers;
- Downloaded subtitles;
- Playback quality reports: how each playback went (stalls, errors,
  throughput, buffer, dropped frames, decoder, and what the server did
  to the stream), stored with the user, a random id drawn for each
  viewing, the media title, the device (the user agent of the app or
  browser that started the playback, which can name the device model,
  and the system name) and the app version. No IP address and no media
  content. They are deleted 30 days after the playback was last seen
  by default; an administrator can change that, or turn the collection
  off;
- Application preferences.

Playback quality reports are sent by the apps to your own Fliks server
only. The Chromecast receiver hands its measurements to the app that
started the cast, which forwards them to your server. They are read
by your server's administrators and go to no third party.

Fliks (the publisher) **has no access to any of this data**: it lives
on your server, behind your network, and is never transmitted to any
third party by the application itself.

As the operator of your instance, you are the **data controller**
under GDPR with respect to the users you grant access to. This
includes the duty to inform, the rights of access and rectification,
and the security of the server.

## Third-party services

### App side (mobile / web)

The application itself communicates with a small, fixed set of
third-party services bundled into the software:

| Service | Purpose | Data involved |
|---|---|---|
| **Google Cast SDK** (web, Android, iOS — absent from the Apple TV app and the F-Droid build) | Streaming to Chromecast. In a Chromium browser, Google's Cast script loads when the web app starts | Reference of the media to play, duration, position. No user data. Loading the script gives Google your IP address and browser |
| **YouTube** (only when you play a trailer) | Playing the trailer, in the app or in YouTube | Your IP address, your device or browser, and the trailer played — collected by Google under its own privacy policy. YouTube may set cookies |
| **STUN server** (only when you join voice chat in a watch party; Google's by default, your administrator can set another) | Connecting the participants' devices to each other | Your IP address. The other participants' devices also see it, as the voice goes directly between you, or through the relay your administrator set |
| **GitHub** (desktop app, and the Android app downloaded from GitHub; absent from the store and F-Droid builds) | Checking for a new version of the app and downloading it | Your IP address |
| **The Movie Database** (only with a Fliks server older than 7.2.0) | Showing artwork your server does not have yet | Your IP address and the image requested |
| **Apple Push Notification service, Firebase Cloud Messaging** (iPhone, iPad, Android, absent from the F-Droid build; only when you turn notifications on and your administrator enabled the Fliks Relay) | Delivering mobile notifications | The encrypted notification and the device's push token. See [Push notifications](#push-notifications) |
| **Google Play crash reports (Android)** | Diagnosing app crashes | Stack trace, Android version, device model — collected by Google if you opted in when installing from the Play Store. Disable from Android settings |

The application **does not use** Google Analytics, Firebase Analytics,
the Facebook SDK, Sentry, or any other advertising / behavioural
tracking tool.

### Server side (your Fliks instance)

Your Fliks server may query third-party services depending on the
features you enable (metadata providers, release indexers, subtitle
providers, external media servers, etc.). This list **is not
exhaustive** and evolves with the software releases; representative
examples:

- **Metadata providers**: The Movie Database (TMDB), The TVDB, etc.
  → identifiers of the media your server requests, to fetch titles,
  posters, summaries.
- **Torznab indexers** (Jackett, public or private trackers you
  configure) → search terms used to find releases.
- **Subtitle providers** (OpenSubtitles, Subscene, etc.) → media
  identifiers / file hashes.
- **External media servers** (Emby, Jellyfin, Plex) if you link your
  instance to one of them to synchronise watch history.

- **Watch-history sync plugins** (optional, one per service you link
  yourself on the *Connected accounts* page of your account) → for the
  titles you complete, the external identifiers of the title (TMDB,
  TVDB, IMDb), the season and episode numbers and the time you watched
  it, sent to that service, and the same data read back from it. Only
  the plugin you link receives it, only for your own account, and
  nothing is sent until you connect it; *Disconnect* stops it at once
  and removes your consent. What the service keeps is governed by its
  own privacy policy. The plugin keeps the account's access token in its
  own tables on your server: *Disconnect* asks it to forget the token, but
  uninstalling the plugin without deleting its data, or deleting your
  user, leaves that token in place until an administrator removes the
  plugin's data.

These calls leave **your server directly**, under your configuration
and your responsibility. None of them are routed through any server
operated by the publisher of Fliks.

## Push notifications

Fliks can notify you of request decisions, watch party invitations, follow
requests, new episodes, sign-in requests from another device and messages from
plugins an administrator installed. There are four ways to receive them. Each
user turns each one on per device, and can mute each category (applied to all
their devices).

| Where | How it is delivered | Goes through a service of the publisher |
|---|---|---|
| In the app (web, desktop, Apple TV, Android TV, Tizen, webOS) | A message on screen over your server's live connection | No |
| Browser (Web Push) | Your server sends the notification, encrypted, to the push service of your browser vendor | No |
| Desktop app | Your server's live connection, shown by the operating system while the app runs in the background (an option you turn on) | No |
| iPhone, iPad, Android | Your server sends the notification, encrypted for the device, to the Fliks Relay, which hands it to Apple (APNs) or Google (FCM) | **Yes, only if your administrator enabled the Fliks Relay connection** |

### The Fliks Relay (optional)

The Fliks Relay is a small service the publisher of Fliks runs for mobile
notifications. It is **disabled by default**: nothing is sent to it until the
administrator of your server turns on the *Fliks Relay* connection in the
notification settings. A server owner can also point the server at their own
relay with the `FLIKS_PUSH_RELAY_URL` deployment variable; the apps published
in the stores only talk to the official relay.

**What your server sends it.** When the connection is enabled, the server
makes a key pair of its own, keeps it in a private file on the server, and
registers the public key with the relay. Each notification is then sent
already encrypted for the target device (RFC 8291, the standard also used by
Web Push), with a small routing envelope.

**What the relay stores:**

| Data | Why | Kept |
|---|---|---|
| The public key of each server | Check the signature of each request | Until the server unregisters, or 180 days without a request |
| For each subscribed device: server key, subscription id, platform (iOS or Android), the platform push token | Deliver a push | Until the app or the server deletes it, or 60 days unused |
| A hash of the key of a server blocked for abuse | Keep it from registering again | Until the operator unblocks it |
| Anonymous daily counters: servers, subscriptions per platform, notifications sent, delivered, refused by a limit, failed, tokens that expired | Run and protect the service | Global totals 2 years; per server 90 days, under an opaque id the relay cannot tie back to a key |

**What the relay does not store:** the content of notifications, which it
cannot read; a history of notifications; IP addresses; server names, versions
or addresses; user names or account ids. Its logs carry a key prefix, never a
token or a payload. A reverse proxy placed in front of the relay by its
operator is outside that list and may keep its own access logs.

**What Apple and Google see.** Apple (APNs) or Google (FCM) receive the
encrypted notification and the device's push token, as for every app that uses
their push services, and can tell when a notification is delivered to which
device. They cannot read the content. On Android the app starts Firebase Cloud
Messaging only when you turn notifications on, and ships no Firebase analytics.
On iPhone and iPad, if the notification cannot be decrypted, the system shows
a generic text that names no content.

**Stopping it and deleting the data.**

- Turn a device off, or sign out: the app deletes that device's token at the
  relay itself, even if your server is unreachable (it retries at the next
  launch).
- The administrator disables the *Fliks Relay* connection: the server deletes
  all its subscriptions and unregisters its key at the relay (retried until the
  relay answers). That removes the per-server counters; the global totals keep
  no identity and stay.
- A session revoked, a password changed or a user disabled: the server deletes
  that session's subscription at the relay.
- Whatever is left expires on the retentions above.

Web Push and desktop notifications never touch the relay and are not counted
by it.

### What your server keeps

Your server stores, for each device that receives system notifications, the
public key and the secret used to encrypt for it, the platform, the language,
and for browsers the address of the browser's push service. It also keeps which
categories each user muted. It deletes them when the session ends.

## Connected mail account (Gmail)

Fliks can send its e-mails (password reset links, books sent to an
e-reader, test messages) from a Gmail account. This is **optional and off
by default**: it starts only when an administrator of your Fliks server
chooses Google in the mail settings and accepts Google's consent screen.

**What Fliks accesses.** Two things only:

| Permission | What it gives | Why |
|---|---|---|
| `openid`, `email` | The address of the connected account | Show which account is connected, and use it as the sender |
| `gmail.send` | Sending e-mail from that account | Send the messages listed above |

Fliks **cannot read, search, change or delete** the e-mails, contacts or
any other data of the account: it never asks for those permissions.

**How it is used.** Only to send the messages your server's users and
administrators ask for. Never for advertising, profiling, resale, or
training artificial intelligence models.

**Where it is stored.** Your Fliks server keeps the account's address and
the authorisation Google gave it (a token, encrypted) in its own database,
on your infrastructure. The publisher of Fliks never receives them, nor
the e-mails sent.

**Who it is shared with.** Nobody. Your server talks to Google directly.
The sign-in passes through a page of this website,
`https://fliks.media/oauth/google`, which hands Google's single-use code
to your server and keeps nothing. That code is useless without a key that
only your server holds. The website is hosted by GitHub, which may log the
visit as for any page (address of the page, IP address, browser).

**Stopping it and deleting the data.** *Disconnect*, in the mail settings,
deletes the address and the token from your server and revokes the access
at Google. You can also remove Fliks from
[your Google account](https://myaccount.google.com/connections) at any
time. Messages already sent stay in the account's *Sent* folder.

Fliks's use and transfer to any other app of information received from
Google APIs will adhere to the [Google API Services User Data
Policy](https://developers.google.com/terms/api-services-user-data-policy),
including the Limited Use requirements.

## Android permissions requested

- **Storage**: to cache video segments currently being played and
  files downloaded for offline viewing (if you opt in).
- **Network access**: to talk to your Fliks server.
- **Local network** (Android 17 and above): to reach a Fliks server on
  your network and detect Cast devices nearby.
- **Notifications**: to notify you of completed downloads and of the
  notifications described in [Push notifications](#push-notifications)
  (optional, can be denied).
- **Microphone**: for voice chat in watch parties, asked when you join
  it (optional, can be denied). Your voice goes to the other people in
  the party and is not recorded.
- **Bluetooth**: to find and set up a Fliks device nearby, from its
  setup screen only.
- **Location** (Android 11 and below): Android requires it there to scan
  for Bluetooth devices. Your position is never read.
- **Installing apps** (Android app downloaded from GitHub only): to
  install its own updates.
- **TV programme data** (Android TV): to show your Fliks rows on the TV
  home screen.

The application **does not request** access to your contacts, SMS,
camera, or calendar.

## Cookies / advertising trackers

No advertising or tracking cookies. In the web app, your own server sets a
sign-in cookie, and the YouTube player may set its own while you watch a
trailer. Fliks itself has no advertising pixels, no behavioural trackers
and no ads.

## Your rights

Since Fliks's publisher holds no personal data about you, GDPR rights
(access, rectification, erasure, objection, portability) must be
exercised against the **operator of the Fliks instance you use** —
typically yourself, or the administrator of the server you have an
account on.

## Changes

This policy may be updated to reflect software evolution. The last
update date sits at the top of the document. The full history is
available via [the file's history on
GitHub](https://github.com/fliks-app/fliks/commits/main/PRIVACY.md).

## Contact

For any question about this privacy policy or how the software
operates, open an [issue on
GitHub](https://github.com/fliks-app/fliks/issues).
