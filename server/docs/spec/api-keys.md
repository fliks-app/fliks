# Spec: API keys

Scope: the system keys of external services (a dashboard, Home Assistant, a bot): their tables, the admin routes that manage them, what a request made with one may do and see. How a key is presented and refused is `auth.md` section M.

## Data

1. `api_keys("id" serial, name text, "hash" text UNIQUE, scopes jsonb, "createdAt", "lastUsedAt" NULL, "expiresAt" NULL)` and `api_key_libraries("apiKeyId" -> api_keys ON DELETE CASCADE, "libraryId" -> libraries ON DELETE CASCADE, PRIMARY KEY both)`. A key belongs to no user: deleting or demoting the admin who made it changes nothing. `scopes` is a JSON array; `"expiresAt"` NULL is never.
2. A key is `fka_` + 64 lowercase hex characters (32 bytes of OS randomness), shown once, in the answer of its creation or renewal. Only `hex(sha256(key))` is stored. The prefix is not `fkd_`: a device token is never a key and a key never a device token.

## Routes

Every route requires a session credential (`SessionAuthed`: a key is 403 `session_token_required`, so a key never manages keys) and an unlimited caller (`isAdmin` or `manage:all`), else 403: a key may carry any scope, `manage:all` included.

| Method path | Request | Response | Errors | Side effects |
|---|---|---|---|---|
| `GET /api/admin/api-keys` | none | `ApiKey[]`, `id` order | 401, 403 | none |
| `POST /api/admin/api-keys` | `{ name: string, 1..80 characters after trim, scopes: string[] (non-empty), libraryIds: number[], expiresAt?: ISO \| null }`, unknown keys 400 | 201, `ApiKey` + `token` | 400 validation, 400 `api_keys.error_scope`, 400 `api_keys.error_library` | INSERT |
| `PATCH /api/admin/api-keys/:id` | `{ name?, scopes?, libraryIds?, expiresAt? }` (`expiresAt: null` clears it) | 200, `ApiKey` | 400 as above, 404 `api_keys.error_unknown` | UPDATE, the secret is unchanged |
| `POST /api/admin/api-keys/:id/renew` | none | 201, `ApiKey` + `token` | 404 `api_keys.error_unknown` | UPDATE `hash`, clears `lastUsedAt`; scopes, libraries and expiry are kept |
| `DELETE /api/admin/api-keys/:id` | none | 204 | 404 `api_keys.error_unknown` | DELETE |

`ApiKey { id, name, scopes: string[], libraryIds: number[] (ascending), createdAt, lastUsedAt: ISO-8601 with ms | null, expiresAt: ISO-8601 with ms | null }`; the hash is never serialised.

3. `scopes` are permission strings of the role catalogue (`roles.md` rules 12-13: the core ones and the active plugin grants) plus `manage:all`; any other is 400 `api_keys.error_scope`. Duplicates are dropped. `libraryIds` must all exist, else 400 `api_keys.error_library`; duplicates are dropped and `[]` is allowed (the key then reads no media). `expiresAt` must be in the future.
4. An expired key is 401 and still listed (the client shows it as expired). A deleted library leaves its keys (the cascade drops the row).

## Requests made with a key

5. A key's permissions are exactly its scopes (`Permissions::for_key`), without the grants every user has (own `User` read and update, `Playlist`); `isAdmin` never applies.
6. A key sees the media of its libraries (`api_key_libraries`) and nothing else, with no age limit or other access policy (`libraries.md` rule 34): `visibility` is `Visibility::in_libs` of those ids. Routes that list libraries list those. `manage:all` reaches no other library. The server-wide status reads are scoped the same way, a session caller is not: `GET /api/system/stats` counts the media of its libraries and the pending requests of its libraries or of none, and `diskSpace` lists only the folders of its libraries; `GET /api/system/streams` lists only the playbacks of a file of its libraries, never a live TV channel; `GET /api/system/activity` lists only the entries whose `subject` names a media of its libraries or that have no `subject` (a dropped parent takes its children along; `total` counts what is listed).
7. A key has no user: no watch state (`watched` false, no progress), `onlyWatched`, `inProgress` and `requestedByMe` match nothing and `excludeWatched` excludes nothing; no per-user quota; the events a user's command would get back (`rescan.*`, `acquisition.grab-best`) go to nobody; a media it imports has no `addedBy`; a search hit has no `requestStatus` of its own (`othersRequestStatus` still shows the in-flight requests of every user); a row of `GET /api/requests` embeds its `media` (`requests.md` rule 8) only when that media is in one of its libraries, else `media` is null.
8. A key accepts no `credentialSource` of `POST /engine/resolve`: it never opens the engine data plane.
9. The opened surface (`ApiAuthed`, each keeping the `require` it had; `fliks-server openapi` lists these with the `bearerKey` and `headerKey` security schemes):

| Group | Routes | Requires (scope) |
|---|---|---|
| Connection test | `GET /api/system/version` | none: any valid key |
| Status | `GET /api/system/health`, `/api/system/checks`, `/api/system/stats`, `/api/system/update` | read `Settings` (`settings.access`) |
| Status | `POST /api/system/checks/run` | manage `Settings` (`settings.access`) |
| Status | `GET /api/system/metrics` | manage `all` (`manage:all`) |
| Now playing | `GET /api/system/streams`, `/api/system/activity` | read `Settings` (`settings.access`) |
| Library | `GET /api/libraries` | read `Settings` (`settings.access`) |
| Library | `GET /api/media`, `/api/media/{id}`, `/api/media/counts`, `/api/media/counts-by-library`, `/api/media/recently-added`, `/api/media/calendar`, `/api/wanted` | read `Media` (`media.read`) |
| Queue | `GET /api/acquisition/progress` | read `Media` (`media.read`) |
| Queue | `GET /api/acquisition/queue` | grab `Media` (`media.grab`) |
| Queue | `POST /api/acquisition/queue/{id}/pause`, `.../resume`; `DELETE /api/acquisition/queue/{id}` | manage `Queue` (`queue.manage`) |
| Lookup and add | `GET /api/metadata/search/{kind}` | read `Media` (`media.read`) |
| Lookup and add | `POST /api/media/import/tmdb` | create `Media` (`media.create`) |
| Requests | `GET /api/requests` | manage `FliksRequest` (`requests.manage`): every request of the key's libraries or of none, `manage:all` included; without it 403 |
| Commands | `POST /api/media/{id}/refresh`, `.../rescan` | update `Media` (`media.edit`) |
| Commands | `POST /api/media/{id}/grab-best` | grab `Media` (`media.grab`); with `replaceQueueId` also manage `Queue` (`queue.manage`) |
| Commands | `POST /api/imports/library/{libraryId}/orphans/scan` | create `Media` (`media.create`) |
| Commands | `POST /api/system/backup` | manage `all` (`manage:all`) |

10. Not opened: creating a request, its title state and allowance, approving or declining one (a request has a requester and an approver, a key is neither); playlists, watchlist and social routes; settings writes; users and roles; restart and restore; plugin routes.
