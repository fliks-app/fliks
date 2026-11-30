# Spec: client compatibility window (`X-Fliks-Client`)

What a released client may rely on, and when the server may retire a route or a field. Implementation: `crates/server/src/http/client.rs` (the header), `auth/db.rs` (the session column), `.github/scripts/route-retention.sh`, `.github/scripts/field-retention.sh` and `.github/scripts/client-route-gates.sh` (CI checks).

## Rules

1. The support window is the current minor release and the previous one, for every client (web, Android, iOS, desktop, tvOS, webOS, Tizen, macOS): it decides which builds get an update notice and which `SERVER_SINCE` gates a client needs. A sideloaded webOS bundle gets the same window. The wire contract is wider: a released client of the current major keeps working against every server of that major, so a client gates newer routes on `SERVER_SINCE` and a server never takes away what an older client of the major uses.
2. A client sends `X-Fliks-Client: <platform>/<version>` (for example `ios/7.1.0`) on every request. The server keeps the first 64 characters, trimmed, and stores it on the session (`sessions.client`) next to `userAgent`, renewing it on each refresh, so an admin sees which devices run a build that leaves the window. A request without the header stores nothing: an older client, an OPDS, Kobo or kosync reader, a script.
3. The server never branches on this header. What a client can render stays declared by `X-Fliks-Kinds` (`client-kinds.md`) and what a server offers stays discoverable by version (`SERVER_SINCE`).
4. A route or a response field that a released client of the current major calls or reads is never removed, renamed or retyped before the next major release. Removals and type changes (null to a value and back is not one) land only in a major release. `server/wire-breaks.txt` is for that release, or for something no released client ever read (a field born after the last release): a line there needs the `wire-break` label and a check against the released clients. CI guards routes (`route-retention.sh`, operations of the last release's `openapi.json`) and response keys (`field-retention.sh`, key paths and types of the responses the parity scenarios recorded at the last release); a field no scenario records is not guarded, so a PR that touches a response keeps a recording of it. The legacy TMDB detail routes `GET /api/metadata/movie/{tmdbId}`, `/tv/{tmdbId}` and `/tv/{tmdbId}/seasons` were deleted under the earlier window rule, no client of the window calling them.
5. Every `/api` URL a client of `client/src` builds, and that the oldest release of the window does not serve, sits in a file that reads `SERVER_SINCE` (`client-route-gates.sh`, with an allowlist for URLs the script cannot resolve).
6. A series request is a book request on the wire (`requests.md` rule 62): its parent row reads as a book request named after the series, its children are hidden from every list, so a client that knows nothing of series requests shows one row and breaks on none. `follow` and the listing's `requested` are new fields, ignored by an older client.
7. An image field of a response (`posterUrl`, `fanartUrl`, `stillUrl`, `avatarUrl` and the others of `provider-plugins.md` rule 18e) may hold a stamped plugin reference `plugin://<plugin id>/<ref>`; no route or field is added or retyped. A released client hands it to `<img>` as it is and shows its placeholder.

## Retirements waiting for the next major

- `movies` and `series` of `GET /api/system/stats`: the 7.0 and 7.1 apps read them.
- The unbound mint of `POST /api/auth/cast-info` and `POST /api/auth/stream-token` (no `mediaFileId`): goes with the tvOS release that binds its token, in the next major.
- Session tokens in `?token=` on the engine data plane: the same release.
- `failed` of `lastSearch`: always `[]`, the 7.3 apps read it.
- `fieldSources.series` (a copy of `fieldSources.collection` on a book), the `/api/media/:id/series` routes (aliases of `/collection`, answering `{ series }`), the `series` record key (an alias of `collection`) and the `seriesId` filter of `GET /api/media` (an alias of `collection`): released book clients read them.
