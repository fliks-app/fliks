# Spec: device tokens

Scope: the credentials a device that cannot do a host login (an e-reader, an OPDS or sync app) presents: their table, routes, hashing, scope, and how `POST /engine/resolve` accepts them (`engine-glue.md` section F). The OPDS catalogue (plan 4.3) and kosync (4.4) read these rows and are specified with their own routes; so does the Kobo sync (6.1, `kobo.md`). The engine side is `PROTOCOL.md` "Device credentials" (`device-credentials` feature, `credentialSource`).

## Data

1. `device_tokens("id" serial, "userId" -> users ON DELETE CASCADE, name text, kind device_token_kind, "hash" text UNIQUE, "createdAt", "lastUsedAt" NULL)`; `device_token_kind` is the enum `opds | kosync | kobo | subsonic | api | abs`, extended with `ALTER TYPE ... ADD VALUE`. `IDX_device_tokens_userId` serves the cascade and the list.
2. A token is `fkd_` + 64 lowercase hex characters (32 bytes of OS randomness), shown once, in the answer of its creation or renewal. Only a hash is stored, never the token. **Exception: `subsonic`** (rule 15).
3. The hash is `hex(sha256(secret))`, where `secret` is the token for `opds` and `kobo` and the lowercase hex MD5 of the token for `kosync`: a kosync client sends `x-auth-key` = MD5(password), and the password a user types is the token. So the kosync row can be found from `x-auth-key` alone, and a kosync token presented as itself never matches (rule 9).
4. A user holds at most 20 tokens: the 21st creation is `400 device_tokens.error_too_many`.

## Routes

Every route requires a session credential (`remote.md` rule on `SessionAuthed`): a scoped token is `403 session_token_required`, and a device token never manages tokens. Every row is the caller's own: another user's id is `404 device_tokens.error_unknown`.

| Method path | Request | Response | Errors | Side effects |
|---|---|---|---|---|
| `GET /api/device-tokens` | none | `DeviceToken[]`, oldest first | 401, 403 | none |
| `POST /api/device-tokens` | `{ name: string, 1..80 characters after trim, kind, scopes?: string[], expiresAt?: ISO \| null }`, unknown keys 400; `scopes` required for `api` and refused for the other kinds | 201, `DeviceToken` + `token` | 400 validation, 400 `device_tokens.error_too_many`, 400 `device_tokens.error_scope` (rule 18) | INSERT |
| `PATCH /api/device-tokens/:id` | `{ name?, scopes?, expiresAt? }` (`expiresAt: null` clears it); `scopes` and `expiresAt` on `api` rows only | 200, `DeviceToken` | 400 validation or `device_tokens.error_scope`, 404 `device_tokens.error_unknown` | UPDATE, the secret is unchanged |
| `POST /api/device-tokens/:id/renew` | none | 201, `DeviceToken` + `token` | 404 `device_tokens.error_unknown` | UPDATE `hash`, clears `lastUsedAt`; `scopes` and `expiresAt` are kept |
| `DELETE /api/device-tokens/:id` | none | 204 | 404 `device_tokens.error_unknown` | DELETE |

`DeviceToken { id, name, kind, createdAt, lastUsedAt: ISO-8601 with ms | null, scopes: string[] | null (kind `api` only), expiresAt: ISO-8601 with ms | null (kind `api` only) }`; the hash is never serialised.

5. Revoking or renewing takes effect in the database at once. The engine caches answers per credential and the plaintext is not kept, so `POST /v1/revoke { credential }` cannot be used, and `revokeOwner` would end the owner's playback sessions: the 30 s `ttlS` of an allow (rule 8) is the documented bound of a revocation.
6. A token of a disabled user, or of a deleted one (cascade), resolves to nothing.

## Resolving

7. `POST /engine/resolve` tries the credential as a JWT first (unchanged), except when `credentialSource` is `basic`. When no JWT user comes out, it looks for a device token: the secret is the password of a `Basic` credential (`base64(identifier:password)`, the identifier is free and ignored, the password is everything after the first `:`), else (`bearer`, `query`, `path`, `cookie`) the token as for JWTs. An absent `credentialSource` is a denial.
8. An allow for a device token carries `ttlS` 30 (a JWT allow keeps 60; denials keep 60): the engine caches answers per credential, so a short TTL bounds the delay of a revocation.
9. Scope by kind, each kind naming the credential sources it accepts: `opds` accepts `basic` only; `kosync` accepts none (its tokens never open the data plane); `subsonic` accepts none (its token and its salted forms are read by `/rest` only, `opensubsonic.md` rules 7-8); `abs` accepts none (its token is read by `/abs` only, `abs.md` rule 6); the data plane is opened by the stream credential of rule 16, not by the token. `kobo` accepts `path` only (the download links of the device carry the token as `/cred/<token>/api/stream/<id>?download=1`). A source outside the kind's list is a denial, so a token that travelled in a URL (`query`, `path`) or in a cookie never opens an `opds` row, and a Basic or Bearer value never opens a `kobo` one. A device token resolves the file purposes its kind lists, never `live` (it names no owner): `opds` all four of `stream`, `download`, `sprite` and `subtitle`; `kobo` `download` only; the stream credential of `subsonic` and `abs` rows (rule 16) `stream` and `download`. Both open only a file that is the part of an item of an edition of the families the kind lists (`Kind::families`: `text` for `kobo`; `audio` for `abs`; for `opds` the families of `MediaKind::Book` and `MediaKind::Comic`, which the catalogue serves), checked in `engine/resolve.rs` after `Kind::opens`, so an e-reader credential never streams video or audio.
10. The answer then goes through the same checks as a user's: the library ACL (`check_library`) and the file rule (`assert_file_accessible`, `engine-glue.md` rule 41), on every answer, with the token's owner as the caller. A token never reads more than its owner does.
11. A hit stamps `lastUsedAt = now()` at most once a minute (`touch`), the lookup itself writes nothing.
12. A secret that is not shaped like a token (`fkd_` + 64 hex), an unreadable Basic value or an identifier over 255 bytes is a denial with no lookup.
13. There is no failure throttle on the resolver: the engine sends no client address, so a key could only be the client-chosen Basic identifier, which would let anyone lock a reader out; the 256-bit token is the protection. Routes that see the client (OPDS, kosync `/users/auth`) throttle on its network like the login (`auth.md` rule 39).

## The `subsonic` kind

14. A `subsonic` row is the app password of an OpenSubsonic client (`opensubsonic.md`): it is also the `apiKey`. Its `secret` is the token itself, the hash of rule 3 being `hex(sha256(token))` as for `opds`, so `p`, `p=enc:` and `apiKey` are found by hash.
15. **Exception to rule 2.** Token-and-salt authentication (`t = md5(password + s)`) can only be checked against the cleartext password, so a `subsonic` row also stores it, encrypted, in `device_tokens."secret"` (`bytea`, NULL for every kind but `subsonic` and `abs` by `CK_device_tokens_secret`): `nonce (12 bytes) || ChaCha20-Poly1305 ciphertext`, the user id as associated data, the key `sha256("fliks-subsonic-secrets:" + jwt secret)`. Rotating the JWT secret leaves the rows unreadable for `t`; they still verify by hash, and the user renews the password. An `abs` row stores its token the same way, with the key `sha256("fliks-abs-secrets:" + jwt secret)`, only when `POST /abs/login` issued it (rule 16a); rows made on the Devices page keep no secret. The secret is never serialised, logged, or read outside `/rest` authentication and `/abs/login`; renewal replaces it with the hash. A renewal replaces the hash and the secret in one statement.
16. A stream credential for a `subsonic` or `abs` row is a stream token (`auth.md` rule 10) with the claims `dt` (the row id) and `ds` (the first 16 hex digits of its hash) and no session (`opensubsonic.md` rule 31, `abs.md` rule 16). `POST /engine/resolve` accepts it as a JWT with the file bound by `mf`: the row must exist, be of kind `subsonic` or `abs`, belong to `sub` and still carry the hash `ds` names (a renewal ends the credentials issued before it), and the owner be enabled, else a denial; it opens `stream` and `download` and nothing else, and answers with the device `ttlS` of rule 8; the caller's device kind is that of the row, so an `abs` credential stays on the `audio` family of rule 9. Deleting the row ends it within that TTL.

## The `abs` kind

16a. An `abs` row is the credential of an Audiobookshelf app (`abs.md`): the token is the `token` the app keeps and sends as `Authorization: Bearer` or `?token=` on `/abs` only. Format, hash (rule 3, as `opds`), cap (rule 4), list, renew and delete are those of every kind; a renewal ends the app's access and the stream credentials issued before it (rule 16). `POST /abs/login` with the account password also inserts the user's login-issued row, named by the key `device_tokens.abs_default_name`, under the same cap, once (the user row is locked around the lookup and the insert, and the partial unique index `UQ_device_tokens_abs_login` on `("userId") WHERE kind = 'abs' AND secret IS NOT NULL` refuses a second one): it carries a sealed secret (rule 15) that later logins read back (`abs.md` rule 4). A renewal of that row reseals the new token.

## The `api` kind

17. An `api` row is the long-lived key of an external service (a dashboard, Home Assistant, a bot). It always has an owner and acts as that owner (attribution, quotas, library ACL): the key only narrows. Columns `scopes jsonb` (an array, set exactly when the kind is `api`, `CK_device_tokens_scopes`) and `"expiresAt" timestamptz` (NULL is never, `api` rows only). Format, hash (rule 3, as `opds`), cap (rule 4), list, renew and delete are those of every kind.
18. `scopes` are permission strings of the role catalogue (`roles.md` rules 12-13: the core ones and the active plugin grants) plus `manage:all`. A scope outside the catalogue, a scope the creator's permissions do not cover (`Permissions::key_scopes`: `parties.manage` covers `parties.create`, `manage:all` needs an admin or a stored `manage:all`) is 400 `device_tokens.error_scope`; duplicates are dropped. `expiresAt` must be in the future.
19. The effective permissions of a request are the key's scopes intersected with its owner's permissions, at every request (`auth.md` rule 91). A key accepts no `credentialSource` (rule 9): it never opens the engine data plane.
20. The key is accepted only by the routes opened with `ApiAuthed` (`auth.md` rules 88-90), as `Authorization: Bearer` or `X-Api-Key`. Its failures are throttled by client network.
21. An expired row is 401 and still listed (the client shows it as expired). `PATCH` narrows, extends or renames a key without changing its secret; `renew` rotates the secret and keeps scopes and expiry.
22. `GET /api/admin/api-keys` (`SessionAuthed` + `users.manage`) lists every `api` row, `id` order: `[{id, name, scopes, createdAt, lastUsedAt, expiresAt, owner: {id, username}}]`. `DELETE /api/admin/api-keys/:id` revokes one: 204, 404 `device_tokens.error_unknown` for an unknown or non-`api` row.
23. The opened surface (`ApiAuthed`, each keeping the `require` it had; `fliks-server openapi` lists these with the `bearerKey` and `headerKey` security schemes):

| Group | Routes | Requires (role permission) |
|---|---|---|
| Connection test | `GET /api/system/version` | none: any valid key |
| Status | `GET /api/system/health`, `/api/system/checks`, `/api/system/stats`, `/api/system/update` | read `Settings` (`settings.access`) |
| Status | `POST /api/system/checks/run` | manage `Settings` (`settings.access`) |
| Now playing | `GET /api/system/streams`, `/api/system/activity` | read `Settings` (`settings.access`) |
| Library | `GET /api/libraries` | read `Settings` (`settings.access`) |
| Library | `GET /api/media`, `/api/media/{id}`, `/api/media/counts`, `/api/media/counts-by-library`, `/api/media/recently-added`, `/api/media/calendar`, `/api/wanted` | read `Media` (`media.read`) |
| Queue | `GET /api/acquisition/progress` | read `Media` (`media.read`) |
| Queue | `GET /api/acquisition/queue` | grab `Media` (`media.grab`) |
| Queue | `POST /api/acquisition/queue/{id}/pause`, `.../resume`; `DELETE /api/acquisition/queue/{id}` | manage `Queue` (`queue.manage`) |
| Lookup and add | `GET /api/metadata/search/{kind}` | read `Media` (`media.read`) |
| Lookup and add | `GET /api/requests/title-state`, `GET /api/requests/allowance`, `POST /api/requests` | create `FliksRequest` (`requests.create`) |
| Lookup and add | `POST /api/media/import/tmdb` | create `Media` (`media.create`) |
| Requests | `GET /api/requests` | read `FliksRequest` (`requests.create`) |
| Requests | `POST /api/requests/{id}/approve`, `.../decline` | approve, decline `FliksRequest` (`requests.manage`) |
| Commands | `POST /api/media/{id}/refresh`, `.../rescan` | update `Media` (`media.edit`) |
| Commands | `POST /api/media/{id}/grab-best` | grab `Media` (`media.grab`) |
| Commands | `POST /api/imports/library/{libraryId}/orphans/scan` | create `Media` (`media.create`) |
| Commands | `POST /api/system/backup` | manage `all` (`manage:all`, admin owner only) |

24. Not opened: playlists, watchlist and social routes, settings writes, users and roles, restart and restore, plugin routes. A key acts on its owner's own account, so it sees the owner's watch state wherever a route above returns it (`GET /api/media` filters `onlyWatched`, `inProgress` and `requestedByMe`, the `watched` field, the progress in `GET /api/media/{id}`).
