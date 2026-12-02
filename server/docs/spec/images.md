# Spec: images (serving only)

Scope: the `/api/images/*` serving routes: four for stored images, two proxies for provider artwork (section E). They are public, with no auth extractor; a URL carries a key (keyless URLs only during the grace, rule 24) (rule 5a, `image-store.md` "Keys"). 404 bodies and `Cache-Control: no-store` on 4xx/5xx = `bootstrap.md` rule 7.

**Out of scope:** the image store (download, resize, store, delete, the TMDB size map, the `.src.json` sidecars, the `?v=<sha1[0..8]>` cache-busting hash) and every caller that writes images (persons, media import/metadata, requests, live TV logos), see `image-store.md`. Avatar upload/delete is `users.md`. Live TV channel logos are `/api/livetv/channels/:id/logo`, not these routes.

## Routes

6 routes, no guard and no policy: anonymous callers, cookie, Bearer and `scope:'stream'` tokens are all ignored, never 401/403. The routes with more segments are matched first; all are plain `GET`.

| Method path | Auth (extractor + policy) | Request (fields, constraints) | Response (fields, types, nesting) | Errors (status, message/code) | Side effects |
|---|---|---|---|---|---|
| `GET /api/images/:type/:id` | none (public) | path `type` (rule 2), `id` (rule 3); query `size` (rule 4) | 200, the image file bytes (rule 8), `Cache-Control` of rule 8, `X-Image-Size-Served` when downgraded (rule 6) | 404 bare body (rule 9) | none (read-only) |
| `GET /api/images/:type/:id/:variant` | none (public) | as above plus path `variant` (`media`, `request`) or `key` (every other type) (rule 5) | as above | 404 bare body | none |
| `GET /api/images/:type/:id/:variant/:key` | none (public) | `media` and `request` only; path `key` (rule 5a) | as above | 404 bare body | none |
| `GET /api/images/remote/:key/:url` | none (public) | path `key` (rule 5a), `url` the base64url of the provider URL; query `size` (rule 4) | 200, the artwork bytes (rules 21-22) | 404 bare body (rule 20) | an outbound fetch (rule 23) |
| `GET /api/images/remote` | none (public) | query `url` (rule 20), `size` (rule 4) | 200, the artwork bytes (rules 21-22) | 404 bare body (rule 20) | an outbound fetch (rule 23) |

## Rules

### A. Request handling

1. Every stored-image route calls the same `serve(type, id, variant, size)` once the key is checked (rule 5a); the no-variant route passes no `variant`. Unknown query keys (e.g. the client's `?v=<hash>`) are ignored.
2. `type` must be exactly one of `media`, `person`, `episode`, `season`, `request`, `user`, `party`, `branding` (case-sensitive), else 404. `livetv` is deliberately absent (its logos can belong to a restricted group and are served by the live TV controller with an access check).
3. `id`: for `request` it must match `^(movie|series)-(tmdb|tvdb|imdb)-[A-Za-z0-9]{1,64}$` or `^(movie|series)-\d+$` (`\d` is ASCII `[0-9]`, no whitespace tolerated; the string key lands in a filesystem path, so this is the traversal guard), else 404. For `party` it is a canonical integer or a 22-character upload key `^[A-Za-z0-9_-]{22}$`; for every other type it must be a canonical integer (rule 16), else 404.
4. `size` query: one of `thumb`, `medium`, `full` (exact, lower-case); anything else, absent, empty, or repeated (`?size=a&size=b` / `size[]=`: an array, not a string) means `full`.
5. For `media` and `request`, the third segment is the `variant` (a raw string, poster default); well-formed values are `poster`, `fanart`, `fanart-<N>` and `logo` (`logo` selects `.png`, everything else `.jpg`). For `person`, `episode`, `season`, `user`, `party` and `branding` the third segment is the key (rule 5a), no longer an ignored variant: `/api/images/person/5/anything` is 404. A path parameter is percent-decoded, so `..%2F..%2Fusers%2F5` would resolve outside `media/<id>/`: for `media` and `request`, `variant` is validated (rule 15).
5a. Keys (`image-store.md` rules 32-36). A keyed URL is the canonical path plus `/<key>` (`/api/images/media/<id>/<variant>/<key>`, `/api/images/<type>/<id>/<key>`); `media` and `request` have 2 or 3 segments keyless and 4 keyed, every other type 2 keyless and 3 keyed. The key must verify for `<type>/<id>` (the current key, or the previous one until it retires): a wrong key, another entity's key and a key that is not 22 URL-safe characters are the bare 404 of rule 9, checked before the disk is read. A keyless URL (rule 24) is served only during the grace. Query rules (1, 4) are unchanged.

### B. File resolution and fallback

6. Resolution is purely on disk, no database access. Disk path = `getDiskPath(type, id, variant, size)`; the requested size is `size`. If that file does not exist (`existsSync`) and `size !== 'full'`, retry with `size = 'full'` and set `servedSize = 'full'`. Then if the file still does not exist → 404. `X-Image-Size-Served: full` is sent iff `servedSize !== size` (i.e. a `thumb`/`medium` request that fell back). A request for `full` never carries the header; a `thumb` request whose thumb file exists never carries it.
7. Path table (`<dataDir>` = rule 12; `S` = `''` for `full`, `-thumb` / `-medium` otherwise; `ext` = `png` when `variant === 'logo'` else `jpg`). Only `full` is a "canonical" name; the size files may be absent (hence rule 6).

    | `type` | File |
    |---|---|
    | `media` | `<dataDir>/media/<id>/<variant ?? poster><S>.<ext>` |
    | `request` | `<dataDir>/requests/<id>/<variant ?? poster><S>.jpg` (`.jpg` even for `logo`) |
    | `person` | `<dataDir>/persons/<id><S>.jpg` |
    | `episode` | `<dataDir>/episodes/<id><S>.jpg` |
    | `season` | `<dataDir>/seasons/<id><S>.jpg` |
    | `user` | `<dataDir>/users/<id><S>.jpg` (avatars are a single stored file, so any `?size=thumb|medium` falls back to `full` and carries `X-Image-Size-Served: full`) |
    | `party` | `<dataDir>/parties/<id><S>.jpg` (a party cover uploaded before keys), or `<dataDir>/parties/<key><S>.jpg` where `key` is the 22 characters `[A-Za-z0-9_-]` of its URL (`watch-party.md`; single file like an avatar) |

    | `branding` | `<dataDir>/branding/<key><S>.png`, `key` as for a party cover (`settings.md` rule 28; single file) |

    `livetv` also has a branch in `getDiskPath` (`livetv/<id><S>.png`) but is unreachable here (rule 2).
8. Success response: status 200, body = the file bytes, headers `Cache-Control` set by the handler (also on a 304): `no-cache` when the served size differs from the requested one (rule 6, so the sized file replaces the fallback once made), else `public, max-age=31536000, immutable` when the query carries a non-empty `v` (the `?v=<hash>` of `image-store.md` names fixed bytes), else `public, max-age=86400`; plus the standard static-file headers: `Content-Type` from the extension (`image/jpeg` for `.jpg`, `image/png` for `.png`, no `charset`), `Content-Length`, `Last-Modified` (file mtime), a weak `ETag` derived from the mtime in seconds (rule 17), `Accept-Ranges: bytes`; conditional requests (`If-None-Match`, `If-Modified-Since`) answer 304 and `Range` / `If-Range` answer 206/416.
9. 404 body (type, id regex, missing file): `{"message":"Not Found","statusCode":404}` (no `error` key), with the global `Cache-Control: no-store, no-cache, must-revalidate` on every 4xx/5xx (`bootstrap.md` rule 7; it overrides nothing on 200).
10. A path component starting with `.` is never served (404), so a data directory under a dot-directory, or a `variant` like `.x`, never serves; no real deployment relies on it (Docker `/app/data`). A non-ENOENT read error (directory at the path, permission denied) is not otherwise specified: the server answers 404 for a directory and 500 for other IO errors.
11. Image files are written atomically (temp file + rename), so a reader never sees a partial image; the server opens the final path directly (no copy, no caching of bytes).

### C. Data directory (shared with users avatars)

12. `<dataDir>` is the same directory the avatar upload writes to: one resolution for the whole process, `data_dir()` in `server/crates/server/src/paths.rs`, shared by images and avatars so they can never diverge. `intended_data_dir()`: `FLIKS_DATA_DIR` (trimmed, empty = unset), else deprecated `FLIKS_IMAGES_DIR` (logs a warning), else `./images` if it exists (logs a warning), else `./data`; the first candidate in `[intended, <os tmp>/fliks-data]` that passes a write probe (`.probe` file create/remove) is used, probed once at first call (`OnceLock`), with a warning on fallback. Avatars live at `data_dir()/users/<id><suffix>`.
13. Avatars: `users.md` rules 32-33 store `users.avatar = '/api/images/user/<id>?v=<ms>'` and write `<dataDir>/users/<id>.jpg`; the serving route for that URL is `GET /api/images/user/:id` of this spec (rules 3, 6, 7). After `DELETE /users/me/avatar` the file is gone and the route answers 404. `FLIKS_DATA_DIR` is also read by `config.md`.
14. Stored image URLs (in `media`, `persons`, `requests`, `users` columns) are written through `getApiPath`: `/api/images/media/<id>/<variant ?? poster>`, `/api/images/request/<key>/<variant ?? poster>`, `/api/images/person|episode|season|user/<id>` (plus `?v=<hash>`); clients append `&size=` / `?size=` at request time (client `imageUrlWithSize`, `client/src/app/core/pipes/resolve-url.pipe.ts`). The route set above is what these URLs hit. Those are the stored raw forms; every URL emitted in a response is keyed (`image-store.md` rule 35: `/api/images/media/<id>/<variant>/<key>`, `/api/images/<kind>/<id>/<key>`).

### D. Hardening and shared behaviour

15. For `media` and `request`, `variant` must match `^(poster|fanart|fanart-[0-9]+|logo)$`, else 404 (same bare 404 body, rule 9), before any filesystem access; for `person`, `episode`, `season`, `user` it stays accepted and ignored. A `%2F` / `..` variant cannot leave `<dataDir>/media/<id>/`.
16. For every type except `request`, `id` must match `^(0|[1-9][0-9]*)$` (and fit the integer range, else 404); `007`, `0x7`, `7.0`, `+7`, ` 7 ` and `7e0` answer 404 (rule 3 keeps its `request` regex). Clients only emit canonical integers.
17. The weak ETag is derived from the file mtime in seconds, like the other static routes. `Last-Modified`, `Accept-Ranges`, 304 and 206/416 handling as rule 8.
18. Single `data_dir()`: image serving and avatar upload/delete (`users.md` rules 32-33) both call the one shared `data_dir()` (rule 12), so a first-candidate write-probe failure resolves identically for both.

### E. Provider artwork proxy

19. `GET /api/images/remote` serves artwork a provider names that the image store has not stored (search hits, previews, cast lists, add pages): browsers, TVs and Cast devices load every image from the server, never from a provider, so the SPA's `img-src` is `'self' data: blob:`. Clients rewrite an absolute `http(s)` artwork URL to `/api/images/remote?url=<percent-encoded URL>&size=<size>` (client `imageUrlWithSize`, tvOS `ImageURL.build`). Responses emit these artwork URLs already rewritten as the keyed form of rule 19a, so a client no longer builds `?url=` itself.
20. `url` is required, read once (a repeated key is a 404), at most 2048 characters, not a `plugin:` value, stamped or not (`provider-plugins.md` rule 18e; refused before the host list, which could hold a name equal to a plugin id: the route is anonymous and must not make a plugin fetch a reference its caller chose, so such artwork shows once the image store holds it, `image-store.md` rule 31), an `http` or `https` URL whose host is in the `imageHosts` of a registered provider (with its subdomains for a bundled plugin, `provider-plugins.md` rule 9). It is fetched with the image store's guard (`image-store.md`: every hop's host listed, vetted addresses, at most 3 redirects, 15 s, 20 MiB). A URL that fails these checks, an upstream error or bytes that are not a JPEG, PNG, WebP or GIF answer the bare 404 of rule 9.
21. A TMDB URL (`image.tmdb.org/t/p/<s>/<file>`) is fetched at `w342` for `thumb`, `w780` for `medium` and `original` for `full`, and served as fetched. Any other URL is fetched as is; for `thumb` and `medium` an image wider than 342 or 780 px is scaled to that width (a PNG stays a PNG with its alpha, anything else becomes a JPEG), a narrower one is served as fetched, and `full` is always the fetched bytes.
22. 200 headers: `Content-Type` of the served format (`image/jpeg`, `image/png`, `image/webp`, `image/gif`), `Cache-Control: public, max-age=604800`, `X-Content-Type-Options: nosniff`. No `ETag`, no range support.
23. Answers are kept in memory keyed by `(size, url)`, at most 64 MiB in total, the oldest evicted first; concurrent requests for one key share one fetch. Nothing is written to disk: a title that enters the library gets its stored copy from the image store. Fetches run at most 4 at a time, apart from the store's download slots, so a page of results never waits on a library scan.

19a. `GET /api/images/remote/:key/:url` is the keyed form: `url` is the unpadded base64url of the provider URL, `key` is the key of identity `remote/<url>` (`image-store.md` rule 33). A key that does not verify, or a `url` that is not valid base64url UTF-8, is the bare 404; a valid pair is served exactly like rule 19 and keeps every guard of rules 20-23. The keyless `?url=` form is served only during the grace (rule 24).

23a. The write side of artwork has routes of its own (`media-write.md` rules 110-111): candidates, pick, upload and frame capture per level, all through `ImageStore`.

### F. Keys and grace

24. Keyless URLs (a stored-image URL with no key: 2 segments, or 3 for `media` and `request`; `GET /api/images/remote?url=`) are served while `images.keyless_until` is unset or later than `now()`, and are the bare 404 of rule 9 otherwise. The setting is unset on every install: keyless URLs stay served until 8.0 (#3328), and migration `1789000001440` removed the 30-day grace that `1789000001300` wrote, unless an admin had ended it earlier. It ends through `POST /api/settings/image-links/end-keyless` (`settings.md` rule 29), which sets it to `now()`; it is never extended. A wrong key is the bare 404 at all times.
25. Counting: an anonymous keyless hit (no cookie, Bearer, `X-Api-Key` or `?token=` on the request), served or refused, is counted per UTC day, agent and outcome. A keyless hit that carries a credential is served or refused the same way and is not counted; a keyed hit and a wrong key are not counted. `agent` is the `User-Agent` with control characters stripped and cut to 120 characters (`unknown` when absent); a day holds at most 50 distinct agents, every further one counts as `other`. No address and no user is stored.
26. The counts live in memory and a 60 s timer adds them to `image_keyless_hits (day, agent, served, hits, lastAt)` and deletes rows older than 30 days; reading the status flushes first. Each counted hit logs at `debug` (target `fliks::images::keyless`), and one `info` line per agent per hour carries its count.
27. The remote proxy's decode and resize take one permit of their own (`remote_cpu`, 1), apart from the store's, so anonymous proxy traffic runs one decode at a time and never stalls library image work.
28. Keys rotate through `POST /api/settings/image-links/rotate` (`settings.md` rule 30): the new key becomes current, the previous one stays accepted 7 days (or not at all with `revokePrevious`), older rows are deleted. The new key is accepted before its row commits, so a URL SQL issues right after verifies. The keys reload (`Keys::reload`: `image_keys` and `images.keyless_until`) after a rotation, after `end-keyless` and after an unsupervised restore.

## SQL

The serving routes read `image_keys` and `images.keyless_until` once (`Keys::ring()`, `image-store.md` rule 34), then touch no table. The flush timer upserts `image_keyless_hits` (rule 26).

## Events

none.

## Settings keys

`images.keyless_until` (rule 24, protected: `settings.md` rule 9). The only other configuration is the environment (`FLIKS_DATA_DIR`, rule 12, `config.md`).

## Jobs/timers

The 60 s flush of the keyless counts (rule 26), started at boot.

## Vectors/parity

No fixture set: the pure logic is the `id`/`size` parsing, covered by Rust unit tests (`request` id regex, canonical-id cases of rule 16 (`007`, `0x7`, `7.0`, ` 7 ` give 404), `variant` regex cases of rule 15, size parsing with array values, the path table for each type/variant/size).

Parity scenarios (`server/parity/scenarios/images/`; the seed's data dir is `/tmp/fliks-parity/data` with generated 1x1 JPEG/PNG files, never real artwork; steps run `as: anon`, and each success step lists `expect.headers`): `media-poster` (200, `image/jpeg`, `Cache-Control: public, max-age=86400`, no `X-Image-Size-Served`), `media-poster-thumb-present` (no downgrade header), `media-poster-thumb-fallback` (thumb absent: 200 + `X-Image-Size-Served: full` + `Cache-Control: no-cache`), `media-medium-fallback`, `media-fanart`, `media-fanart-n` (`fanart-1`), `media-logo-png` (`image/png`), `person`, `episode`, `season`, `request-ok` (`movie-603`), `request-new-key` (`movie-tmdb-603`), `request-bad-key` (`..%2Fx`, `movie-abc`: 404), `user-avatar` (after an avatar upload on the same stack: 200; `?size=thumb` falls back), `user-avatar-deleted` (404), `bad-type` (`livetv`, `foo`: 404), `missing-id` (404 bare body, `Cache-Control: no-store, no-cache, must-revalidate`), `bad-size` (`?size=huge` serves full, no header), `size-array` (`?size=thumb&size=medium` serves full), `conditional` (second request with `If-None-Match` / `If-Modified-Since`: 304, status only), `range` (206), `anonymous-ok` (no credential: 200), `keyless-refused` (an admin ends the grace, then keyless URLs: 404), `remote-keyed-wrong-key` (404), `variant-traversal` (`variant = ..%2F..%2F<an existing .jpg under the parity data dir>`: 404), `id-noncanonical` (`/media/007/poster`, `/person/0x7`: 404), `person-variant-ignored` (`/person/<id>/zzz`: 404, the third segment is a key). Every success scenario uses the keyed path of its image (keys are deterministic: the seed fixes the pads, `fixtures/image-keys/vectors.json`).

## Open questions

none.
