# Spec: image store (download, resize, cache sidecar)

This is the **write side** of the images: serving `GET /api/images/*` is `images.md` (its rules 7, 12-14 define the path layout and the shared `data_dir()` used here). Callers: the image routes and the automatic image (`media-write.md` rules 110-111), persons (`persons.md`), the media import/refresh code (media spec), request art (`requests.md`), live TV logos (`livetv-sources.md`).

## Routes

No public route. The store is an in-process Rust module (`images::store`) with this API:

| Function | Args | Returns |
|---|---|---|
| `ImageStore::download_and_store` | `url: &str` (a URL, or a stamped plugin reference: rule 31), `t: &Target` (`Target::media(id, variant)`, `Target::request(kind, tmdb_id, variant)`, `person`, `episode`, `season`, `livetv`) | `Option<String>`: `/api/images/...?v=<hash>` or `None` |
| `ImageStore::store_from_disk` | `abs: &Path`, `t: &Target` | same |
| `ImageStore::store_bytes` | `bytes: Vec<u8>`, `t: &Target` | same; source key `bytes@<hash>` |
| `ImageStore::has_image` | `t: &Target` | `bool` (full file exists) |
| `Target::api_path` / `Target::file` (`disk_path`) | `root`, `size` | `String` / `PathBuf` |

`ImageType` = `media | person | episode | season | request | user | livetv`; `Variant` = `poster | fanart | fanart-<N≥1> | logo`; `ImageSize` = `thumb | medium | full`. The store has no image-deletion or avatar function: avatars are `users.md` rules 32-33.

## Rules

### A. Entry, de-duplication, concurrency

1. `download_and_store` and `store_from_disk` return `None` (never an error) when the work failed: unreachable or non-2xx URL, oversize, not an image, unreadable local file, full-size write failure. Partial success (full written, a resized variant failed) is a success. Every failure logs one `warn` (rule 23).
2. In-flight de-duplication per `<kind>/<id>/<variant or 'default'>` (shared by both entry points): a second call for the same key while one is running with the same source joins it and returns its result; with a different source it waits for the first call, then runs its own. Two overlapping stores of one target therefore never interleave writes, and the entry is removed when the call settles.
3. The cache check (rule 10) runs **before** the concurrency gate, so cache hits are never queued. Misses take one slot of a process-wide FIFO semaphore of **3** (download + decode check + resize + writes); decode, resize and encode are further gated by one CPU permit (rule 24).

### B. Source download

4. `GET <url>` with a total 15 s timeout (`reqwest`), response capped at **20 MiB** (`MAX_DOWNLOAD_BYTES`: counted on the received bytes while streaming; an early reject on `Content-Length` > cap is fine; exceeding it fails the download), non-2xx fails. Redirects are followed by the store, one hop at a time, at most **3** (`MAX_REDIRECTS`; a fourth fails the download); every hop, the first included, goes through the outbound guard (rule 26). The scheme must be `http` or `https` on every hop (anything else, `data:` included, fails like a download error; no caller passes another scheme: live TV filters `^https?://`, providers send `https`; a stamped plugin reference is not downloaded but resolved by rule 31).
5. TMDB URLs: when the URL matches `^https?://image\.tmdb\.org/`, the size segment of `/t/p/<size>/<file>` is replaced by the type's `full` token before fetching (`original`; `h632` for `person`, about 421 px wide so its `medium` is a re-encode at that size (rule 9), and `w500` for `season`, which covers its `medium`), so `full` is never smaller than that even when the stored URL was `w45`; a TMDB-host URL not of the `/t/p/<size>/<path>` shape, and every other host (TVDB, live TV logos, arbitrary), is fetched as is. The cache key (rule 10) is the **URL as passed in**, not the rewritten one. The rewrite is keyed on the host `image.tmdb.org`, wherever the URL comes from.
6. Decodability: after the download the bytes must be a decodable image header (header parse only: a truncated file passes); otherwise `None` and nothing is written. Format and dimensions come from a header-level format guess with the `image` crate, decoders enabled for JPEG, PNG, WebP and GIF; SVG, AVIF, HEIF, TIFF are rejected (rule 25).

### C. Size pipeline

7. Per-type widths (`TMDB_SIZE_MAP`; `full` = the downloaded bytes (rule 5), never resized):

    | Key (`sizeMapKey`) | thumb | medium | full |
    |---|---|---|---|
    | `media/poster`, `request/poster` | w185 | w500 | original |
    | `media/fanart`, `request/fanart` (and `fanart-<N>`, which maps to `fanart`) | w300 | w780 | original |
    | `media/logo` | w185 | w500 | original |
    | `person` | w45 | w500 | h632 |
    | `episode` | w300 | w780 | original |
    | `season` | w185 | w500 | w500 |
    | any other key (`livetv`, `user`, `request/logo`) | (none) | (none) | original |

    `sizeMapKey`: `media`/`request` → `<type>/<variant or poster>` with `fanart-<N>` folded to `fanart`; every other type → the type.
8. Targets = the entries other than `full` whose token is `w<px>`; width = `<px>`. A type with no target stores only the full file.
9. Resize: width fixed, aspect ratio kept (height rounded), except for a landscape `media/poster`, `request/poster` or `season` source, sized to the height of a 2:3 card of the table width (thumb 278 px, medium 750 px) since the card crops it with `object-cover`; **no enlargement** (a source narrower than the target is re-encoded at its own size), Lanczos3, ICC/EXIF stripped, no EXIF auto-orientation, CMYK JPEGs are decoded to RGB by the decoder, an embedded ICC profile is not applied (the `image` crate has no colour management and TMDB/TVDB artwork is sRGB); alpha is flattened onto **black** for JPEG output; the source is decoded once for all its variants, each scaled from the next larger one (`thumb` from `medium`, its height still rounded from the source aspect), and refused over 40 000 000 pixels (its resizes fail, the full file is kept), with `image::Limits::max_alloc` at 320 MB. Output format by variant: `logo` → PNG (default compression), everything else → **JPEG quality 90** (baseline, 4:2:0). Output bytes are not stable across encoders, so parity compares dimensions and format, never bytes. Each target is written to `<disk_path(kind, id, variant, size)>` atomically; targets run concurrently; a failed target is `warn`ed and skipped (full is already saved).

### D. Writes, sidecar, cache hit

10. Cache hit (`readCacheHit`), all of: sidecar `<full path minus extension>.src.json` exists and parses as `{url: string, hash: string}`; `meta.url` equals the source key exactly (the URL passed in; for `store_from_disk` `file://<absPath>@<mtimeMs>`); the full file exists; every target file (rule 8) exists. Result `<api_path>?v=<hash>` and no network or CPU work. Any read, parse or access error is a miss. The cache never compares bytes, `ETag` or remote freshness: an upstream image replaced at the same URL is not re-fetched.
11. Store order: `mkdir -p` the directory (`<dataDir>/media/<id>/`, `requests/<key>/`, `persons/`, `episodes/`, `seasons/`, `livetv/`), write the **full file with the downloaded bytes unchanged** (not re-encoded: a PNG or WebP source is stored under the `.jpg` name, served with the extension's content type per `images.md` rule 8; `.png` only for `media` with `variant === 'logo'` and for every `livetv` file, rule 18), then the resized targets (rule 9), then the sidecar last. Full write or mkdir failure → `None`.
12. Atomic writes: every file (full, variants, sidecar) goes through one `write_atomic(dest, bytes)`: temp file `<dir>/.fliks-tmp-<uuid>` in the destination's directory, copy the destination's mode (`& 0o7777`) when it exists, rename over it (retried up to 5 attempts 100 ms apart on `EBUSY`, plus `EPERM`/`EACCES` on Windows), temp removed on failure. Same helper as the file-transfer and companion code (media spec; `ATOMIC_TEMP_PREFIX` is also the prefix `file-transfer` ignores while scanning). Readers (`images.md` rule 11) never see partial files.
13. Hash: `sha1(downloaded bytes)` hex, first 8 characters (the original bytes, also for `store_from_disk`), stored in the sidecar and appended as `?v=<hash>` to the returned API path, so the URL changes exactly when the content does. Sidecar content `{"url":<source key>,"hash":"<8 hex>"}` (compact JSON, written after every other file).
14. Return value `<api_path>?v=<hash>` with `api_path` per `getApiPath`: `media` → `/api/images/media/<id>/<variant|poster>`, `request` → `/api/images/request/<key>/<variant|poster>`, `person|episode|season|user` → `/api/images/<type>/<id>`, `livetv` → `/api/livetv/channels/<id>/logo` (served by live TV, not `images.md`; `?v=` appended as for the others). The returned and stored value is always raw; emission keys it (rule 35).
15. A failure of the sidecar write (after the files are saved) returns `None` and logs.
16. Stale variants: each target is removed before the new full file is written, so a failed resize leaves the variant absent and `images.md` rule 6 falls back to `full`; the cache hit (rule 10, existence only) therefore never trusts a variant of the previous image.

### E. Local artwork

17. `store_from_disk(abs_path, …)`: `stat` (failure → `None`, warn); source key `file://<abs_path>@<mtimeMs>` (`mtimeMs` printed as a JS number, e.g. `1760000000123.456`; a mismatch only costs one re-store); cache check (rule 10) with that key; then gate, `readFile`, decodability (rule 6), store (rules 9-13). The path is never written to: sibling artwork stays read-only. The module does no path confinement: callers pass only paths the library scan or NFO reader found under a library root (media spec), never request input.

### F. Layout, callers, safety

18. Path layout is `images.md` rule 7 extended with `livetv`: `<dataDir>/livetv/<id><S>.png`; `S` = `''` | `-thumb` | `-medium`; `ext` `png` iff `variant === 'logo'` (`media`), `request` is always `.jpg`; sidecar = full path with the extension replaced by `.src.json` (`media/<id>/poster.src.json`, `persons/<id>.src.json`, `requests/<key>/fanart.src.json`). One `images::paths` module serves both the serving routes and the store; `<dataDir>` is the shared `data_dir()` (`images.md` rules 12, 18), resolved once.
19. Callers, all in-process: persons avatar (`person`, `persons.md` rule 12), media import/refresh (`media` poster, fanart, logo, `fanart-1..5`; `season` poster; `episode` still; person avatars of cast, 8 at a time), `store_from_disk` for sibling artwork, request art (`request`, key `<mediaType>-<provider>-<externalId>`, `hasImage` first so a repeat request downloads only a missing variant). The live TV logo cache (`livetv::logos`, 4 workers, `livetv-sources.md` rules 42 and 44) calls `download_and_store(url, Target::livetv(id))` (rule 20).
20. Live TV logos: after a source sync, `livetv::logos::cache_source` takes the enabled channels of the source whose `logoPath` is still a provider URL (`^https?://`) and caches each (4 at a time) with `download_and_store`; a cached logo sets `logoPath = /api/livetv/channels/<id>/logo`; a failed download keeps the provider URL, retried at the next sync. The file is read from `<dataDir>/livetv/<id><S>.png` by the live TV logo route.
21. Removal: the store deletes nothing; a media delete removes its own files, those of its seasons and episodes, and those of the persons it leaves unreferenced (`media-write.md` rule 67a, rule 27).
22. Data safety: the store only writes under `<dataDir>` (computed from numeric ids or the validated `request` key, never from an external string); `request` keys must match `^(movie|series)-(tmdb|tvdb|imdb)-[A-Za-z0-9]{1,64}$` (kind and provider from `MediaKind::NAMES` and `ExternalProvider::ALL`), or `^book-x([0-9a-f]{2}){1,84}-[A-Za-z0-9]{1,64}$` for a plugin namespace (`x` plus the hex of the namespace, which holds `:` and `.`) or `^(movie|series)-[0-9]+$` (art stored under the TMDB id alone: readable, never written) and `variant` `^(poster|fanart|fanart-[0-9]+|logo)$` before reaching the path builder (the Rust API takes typed values: `IdKey::Request` is only constructible from a validated pair). A request whose id is not `^[A-Za-z0-9]{1,64}$` (`imdb` ids are free text) gets no art. Tests run on a temp `FLIKS_DATA_DIR`.
23. Logging: warn lines carry the failure reason and the URL **without userinfo and query string** (live TV logo URLs can embed credentials or tokens).
24. Rule 3's 3 network slots overlap downloads; one CPU permit gates decode, resize and encode in `spawn_blocking`, so at most one image is processed on the CPU at a time.
25. Formats (rule 6) are JPEG, PNG, WebP and GIF; SVG, AVIF, HEIF and TIFF are rejected and the image is skipped (TMDB and TVDB serve JPEG and PNG, sibling artwork is user-supplied). No `avif` decoder (needs a native dav1d build).
26. SSRF (rule 4): each hop is resolved once by `net::guard::vet` (`plugins.md` "Outbound HTTP guard"), every address of the answer is vetted by `fliks_domain::net::classify`, and the connection is pinned to those addresses (an IP literal is vetted as is; the clients come from `guard::client_builder`, which ignores `HTTP(S)_PROXY`/`ALL_PROXY`). Refused for every caller: the `Refused` class (reserved, link-local, unspecified, multicast, documentation, 6to4, Teredo, so `169.254.169.254`), loopback (`127.0.0.0/8`, `::1`, also embedded in an IPv4-mapped, IPv4-compatible or NAT64 `64:ff9b::/96`, `64:ff9b:1::/48` address: `fliks_domain::net::is_loopback_or_metadata`) and the metadata services `100.100.100.200` and `fd00:ec2::254`. A private address (`10/8`, `172.16/12`, `192.168/16`, `100.64/10`, `fc00::/7`) is refused too, except for a live TV logo (rule 20): home-lab servers hold them. The failure is a rule 1 failure whose warn names the reason, never the URL (rule 23). The test seam is `Net` (`ImageStore::with_net`, `Net::route` in a test or `parity` build); a request that `FLIKS_PLUGIN_UPSTREAM_OVERRIDE` rewrites (`parity` build, `provider-plugins.md` rule 59) skips the host list and the loopback refusal. A stamped plugin reference is never dialled, so it has no address to vet (rule 31).
27. Orphan files (rule 21): `<dataDir>/media/<id>` and the per-id files of the seasons, episodes and persons of a deleted media go with its cleanup (`media-write.md` rule 67a); files no deleted row names (an older leftover) stay; request art is shared by key and never deleted.
28. Rules 2, 15 and 16 together: an in-flight store with a different source waits then reruns, a sidecar failure returns `None`, stale variants are removed before a re-store.
30. Automatic images (`media-write.md` rule 111): `store_from_disk` takes a media's sidecar art (`media/<id>/poster|fanart|logo`), then `store_bytes` takes the embedded picture of a file or a captured frame for an empty slot, `media/<id>/poster|fanart`, `seasons/<id>`, `episodes/<id>`; a `logo` upload is a PNG (`upload::read_logo`). The columns hold the returned `/api/images/...?v=<hash>` path, like every other writer. The columns stay raw; every emission of them is keyed (rule 35).
29. Host list: every caller but live TV downloads only from the hosts of `provider.imageHosts` of every registered provider plugin (`provider-plugins.md` rule 32; a name matches itself, and also its subdomains for a bundled plugin only, so Open Library covers that redirect to `ia*.us.archive.org` stay covered by `archive.org`; a third-party plugin's names match exactly; replaced when the plugin registers again and dropped when it is unregistered or revoked). The list holds on every hop, so a redirect to another host fails the download. A live TV logo has no list: its host is whatever the admin's playlist or guide names. A stamped plugin reference is held to no list (rule 31).
31. Plugin references (`provider-plugins.md` rule 18e). A stamped reference `plugin://<plugin id>/<ref>` is never dialled: `download_and_store` resolves it through the source its plugin registered together with its `imageHosts` (one entry per plugin, replaced when the plugin registers again and dropped with its hosts when it is unregistered or revoked, rule 29), which calls the plugin's `fetch-image` with the exact `<ref>`. It takes the same slot (rule 3), the same 15 s timeout and 20 MiB cap (rule 4, checked on the returned bytes), the same decode check (rule 6) and the same size pipeline and writes (rules 7 to 16), and the stamped reference is its source key (rule 10), so a stored reference is not fetched again. Rules 5 and 26 have nothing to act on: no address, no redirect, no host list. An unknown or unregistered plugin, a plugin without the `imageBytes` capability, an unstamped `plugin:` value and a failed or oversized answer are rule 1 failures, like a host off the list. Callers pass a reference as they pass a URL, except for a live TV logo (rule 20), which never resolves one: its address comes from a playlist, not from a plugin record. The artwork picker's preview fetches one through the same source without storing it (`media-write.md` rule 110); the artwork proxy never does (`images.md` rule 20).

### G. Keys

32. Every image URL the server hands out carries an unguessable, stable, non-expiring key: the first 16 bytes of HMAC-SHA256 under a server secret over the image identity, base64url without padding (22 characters `[A-Za-z0-9_-]`). Identity is the entity, never the variant: `media/<id>`, `request/<key>`, `person/<id>`, `episode/<id>`, `season/<id>`, `user/<id>`, `party/<id or upload key>`, `branding/<upload key>`, `remote/<absolute provider url>`, `abs/<edition id>`. One key per entity: poster, fanart, logo and sizes share it. Comparison is constant-time on the decoded bytes. URL shapes: `images.md` rule 5a.
33. A provider URL leaves the server as `/api/images/remote/<key>/<base64url of the URL>` (relative; clients append `?size=`).
34. The secret lives in `image_keys (purpose, generation, ipad, opad, "createdAt", "retiresAt")`, `purpose` `image` (image URLs) or `abs` (audiobook item ids, never touched by an image rotation). A 32-byte random key zero-padded to 64 bytes and XORed with `0x36` / `0x5c` is stored as its two pads, its only representation: the HMAC is `sha256(opad || sha256(ipad || identity))`, in Rust and in SQL alike (no extension). Per purpose the highest generation is current; `image` keeps at most one previous row, accepted while `"retiresAt" > now()`. The migration seeds generation 1 of both purposes from `gen_random_uuid()`; `Keys::seed` after the migrations inserts a generation 1 for a purpose with no row at all (a re-baselined dev database), never beside a later generation. The secret is never in a response, a log or a settings listing, and is not derived from the JWT secret, so it survives a volatile conf dir and travels with a restore.
35. Keys are added at emission, never stored: every image column (`media` `posterUrl` / `fanartUrl` / `logoUrl` / `additionalFanartUrls`, `item_groups."posterUrl"`, `items."stillUrl"`, `persons."avatarUrl"`, `requests` `posterUrl` / `fanartUrl`, `users.avatar`, `editions."coverUrl"`, `playlists."coverImageUrl"`) holds a canonical path or a provider URL, and a CHECK `NOT image_is_keyed(col)` (`NOT image_any_keyed(col)` for the array) refuses a keyed value. A rotation therefore changes one row, not the data.
36. One builder, two faces over one secret. SQL: `image_url(text)` and `image_urls(text[])` (`STABLE`, `PARALLEL SAFE`, `SECURITY INVOKER`; `image_url` holds no sub-select, so it is inlined, and reads the secret through `image_key(identity)`); Rust: `images::keys::Ring::wrap` / `url`, reached through `AppState.image_keys.ring()`. Both key a canonical `/api/images/<kind>/...` value, turn an `http(s)` value into the keyed remote form, return a keyed value unchanged and anything else (NULL, `/api/livetv/...`, a non-canonical string, a keyless `/api/images/remote?url=`) unchanged. `Target` has constructors for every stored kind (`media`, `request`, `person`, `episode`, `season`, `user`, `party`, `branding`, `livetv`). The request span redacts the key segment of `/api/images/` paths.
37. Audiobook item ids: `Ring::abs_id(edition)` is `<edition>-<key of abs/<edition>>` with the `abs` purpose, `Ring::abs_edition` splits on the first `-`, accepts a canonical positive-or-zero integer and verifies the key (constant time); a bare or wrongly keyed id gives `None`.

#### Guards

38. Debug and parity builds only (`cfg(any(debug_assertions, feature = "parity"))`, never release): a response layer fails a JSON or XML body that holds a keyless image URL (a canonical `/api/images/<kind>/<id>` path or a keyless `/api/images/remote?url=`) or an absolute URL on a registered `imageHosts` host, with a 500 whose log line names the route and the field or element, never the value. `GET /api/system/logs` is exempt (a log line may quote any URL).
39. The same scan runs on every serialised hub SSE event and every push plaintext, which never pass the response layer. A source test fails on any `/api/images/` literal in `S/**/*.rs` outside `S/images/` and test modules.

## SQL

The store never touches the database; callers persist the returned path (`persons."avatarUrl"`, `media."posterUrl"`, …). Keys (section G): table `image_keys`, functions `image_key`, `image_url`, `image_urls`, `image_is_keyed`, `image_any_keyed`, and the CHECKs of rule 35.

## Events

none.

## Settings keys

none. Configuration is environment only: `FLIKS_DATA_DIR` (`config.md`).

## Jobs/timers

none. All work is caller-driven (import, refresh, first person view, request creation, live TV sync).

## Vectors/parity

Keys: `fixtures/image-keys/vectors.json` (fixed pads, inputs, expected URLs, abs ids) is replayed by a Rust unit test (`images/keys.rs`) and by a database test (`tests/it/image_keys.rs`) against `image_url()`; a change of the key format rewrites it with a reference HMAC and both must still pass. Parity seeds overwrite the generated pads with the vectors' (`parity/seed/build.sh`).

No fixture set (output bytes are not comparable between encoders). Rust unit tests in `crates/server/src/images/store.rs` run on generated images (built at test time with the `image` crate: gradient JPEG 1200x1800, RGBA PNG with transparency, 1x1, narrower-than-target, truncated JPEG, non-image bytes, a 21 MiB body, a WebP and a GIF): cold download and resize; repeat call with the same URL skips download and resize; changed URL re-downloads; a missing sized variant re-downloads; undecodable bytes return `None`; two concurrent calls for one target serialise; an in-flight store with another URL waits then stores its own; `store_from_disk` writes the full image, variants and sidecar, is a cache hit on an unchanged file and returns `None` for an unreadable or undecodable path; size table per key (rule 7, `fanart-3` shares the fanart widths); `logo` is PNG and others JPEG q90 without enlargement; a thumb scaled from the medium keeps the source aspect (600x605 gives 185x187); a landscape poster fills the card height (1920x1080 gives 494x278 and 1334x750, a fanart stays 300 wide); WebP and GIF accepted, SVG rejected; TMDB URL rewrite and non-TMDB passthrough (rule 5); 20 MiB cap and redirect limit 3; refused classes (loopback, link-local and metadata, unspecified, multicast, a name that resolves to one, a redirect to one), a private address refused for artwork and accepted for a live TV logo, a host off the list, a plugin's `imageHosts` entry and its subdomains (rule 29); a stamped reference stored through a fake source, and refused for an unknown or forgotten plugin, an unstamped value, bytes over 20 MiB and undecodable bytes (rule 31); a failed resize leaves no stale variant (rule 16); `has_image` checks the full file.

External HTTP is always mocked (loopback server; `server/parity/external/img/` serves the artwork fixture, `FLIKS_PLUGIN_UPSTREAM_OVERRIDE` routes `image.tmdb.org` and `artworks.thetvdb.com` to the mock). There is no HTTP surface, so parity runs through flows that call the store: `server/parity/scenarios/persons/detail-refresh-tmdb.json` (the avatar is stored as `persons/<id>.jpg` with its `-thumb.jpg`, no `-medium`, and a `persons/<id>.src.json` sidecar; the returned `avatarUrl` `?v=` equals the sidecar hash) and `detail-avatar-null.json` (404 image: nothing written).

## Open questions

None.
