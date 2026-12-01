# Spec: events hub (SSE) and activity registry

Scope: the hub, its two routes, the event catalogue and the domain bus. The remote routes (`/api/remote/*`, grants, `canControl`) and presence are spec'd in `remote.md`; here only the hub half of them (target registry, attribution, household hook) is stated.

## Routes

| Method path | Auth (extractor + policy) | Request (fields, constraints) | Response (fields, types, nesting) | Errors (status, message/code) | Side effects |
|---|---|---|---|---|---|
| `GET /api/system/events` | `SessionAuthed`; policy: any authenticated user | `device?`, `ff?`, `tvPlatform?`, `name?`, `lang?` (raw strings, no validation) | `text/event-stream`, status 200, stays open | 401 no/invalid credential or disabled user (rule 1); 403 `session_token_required` (rule 2) | registers the connection, evicts superseded same-`targetId` connections, sends `remote.targets_changed` to the user when `device` is given, then `sse.connected` (rule 9) |
| `POST /api/system/events/ticket` | `SessionAuthed` | none | 201 `{ticket: string, expiresIn: 30}` | 401; 403 `session_token_required` | stores the ticket in memory (rule 1a) |
| `POST /api/system/events/keepalive` | `SessionAuthed` | body `{ connectionId: string }`, no unknown property | 204, no body | 401; 403 `session_token_required`; 404 `events.error_unknown_connection` (unknown connection or another account's) | refreshes the connection's keepalive (rule 31a) |
| `GET /api/system/activity` | `Authed`; policy `ability.can(Action.Read, 'Settings')` | `page?`, `limit?` (raw strings) | `{ data: ActivityRow[]; total: number; dropped: number }` | 401; 403 without `read:Settings` | none |

## Rules

### `GET /api/system/events`: connection

1. Auth runs once at connect (JWT extractor order cookie `fliks_access`, then `Bearer`, then `?token=`; `EventSource` cannot send headers so web uses the cookie, native clients `?token=`). The user must exist and be `enabled` (loaded with its role), else 401. A token expiring or a user being disabled later does not close the stream by itself; only rules 28-30 do.
2. A token with any `scope` claim (only `'stream'` is minted, for both stream and Cast tokens) is rejected: 403 `{"statusCode":403,"message":"session_token_required","error":"Forbidden"}`. No cookie/Bearer/token or invalid: 401 (`auth.md` rule 14 body).
1a. Ticket: `?ticket=` replaces the credential of rule 1. `POST /api/system/events/ticket` mints a 24-byte random value bound to the caller, valid 30 s and once; the connect removes it whatever follows. An unknown, used or expired ticket is 401 (even with a valid token alongside), and the ticket's user must still be `enabled`. The ticket also carries the minting session: it is 401 when that session is revoked. Without `ticket`, rules 1-2 apply unchanged, so released native clients (`?token=`) keep working; tickets live in process memory.
3. Query params, all optional, copied into the connection identity: `device` -> `targetId`, `ff` -> `formFactor`, `tvPlatform`, `name` -> `deviceName`, `lang` -> `lang` (rule 52); `userAgent` = request `User-Agent` header. Absent is stored as `null` ; an empty `device=` is stored as `""`, which is falsy, so it behaves like absent for the eviction/announce/listing branches.
4. `targetId` is `deviceId#tabNonce` (stable across reconnects, unique per screen). A client with no `device` never becomes a remote target (never listed, never announces).
5. Response headers: `Content-Type: text/event-stream`, `Connection: keep-alive`, `Cache-Control: private, no-cache, no-store, must-revalidate, max-age=0, no-transform`, `Pragma: no-cache`, `Expire: 0` (sic, not `Expires`), `X-Accel-Buffering: no`; status 200; headers flushed immediately. The socket gets keep-alive and no-delay and the idle timeout is disabled.
6. First bytes on the wire are a single blank line `\n`, before any event.
7. Wire format of every message: `event: <type>\n` only when the message has a `type` (only `ping` does), then `id: <n>\n`, then one `data: <line>\n` per line of the payload, then a blank line. `<n>` is a per-connection counter starting at **1** and incremented for every message written, pings included (e.g. `id: 1\ndata: {"a":1}\n\nevent: ping\nid: 2\ndata: 30000\n\n`). No `retry:` line.
8. All events except `ping` are unnamed messages (no `event:` line); `data:` is the JSON of the event: absent fields omitted, `null` kept. Key order is the order at the emitter.
9. On connect, in this order: (a) a fresh `connectionId` = `randomUUID` (v4) is minted; (b) if `targetId` is set, every existing connection of the same user with the same `targetId` is evicted (rule 22); (c) the connection is registered; (d) if `targetId` is set, `remote.targets_changed` is `emit_to_user(userId)` (so the new stream itself is not yet subscribed and does not receive it; the user's other streams and household viewers do); (e) first message to this client: `sse.connected`, followed (when `targetId` is set) by the live owner's `remote.state` for that connection only (`session.md` rule 20); the snapshot is read after (c) and emitted under the account-session lock (`session.md` rule 20); (f) subscription to the live bus.
10. `sse.connected` payload: `{"type":"sse.connected","connectionId":"<uuid>"}`, delivered only to that connection, never through the bus. The client binds `connectionId` to its live playback sessions (`sseConnectionId`).
11. Ping: every 30 000 ms (first one 30 s after connect, per connection, not aligned) the connection receives the named message `{type:'ping', data:'30000'}`; wire: `event: ping\nid: <n>\ndata: 30000\n\n`. `data` is the interval in ms as a string; the client uses any bytes to reset its idle timeout. The ping carries data on purpose (an empty buffer would be dropped).
12. Delivery filter per event: deliver if the envelope has no audience and no connection list (broadcast); or its `connectionIds` contains this connection id; or its `audience` contains this user id. Otherwise skip.
13. A connection receives only events emitted after step (f); there is no `Last-Event-ID` handling and no history.
14. No replay on connect: a client that connects later reads `GET /api/acquisition/progress` (`plugins.md` rule 65) for the downloads in flight, then follows `download.progress` for changes.

### Notifications

49. SSE event `notification` (user push, `push.md`): `{"type":"notification","id","ts","ttl","cat","title","body","url","image"?,"actions"?,"badge","tag"?}`: the plaintext of `push.md` rule 17 minus `v` and `user`; `id` is 16 random bytes base64url, `ts` unix seconds, `ttl` seconds, `cat` the category, `title` and `body` rendered, `url` an in-app path, `image` a server path, `actions` `[{id, title, kind: 'open'|'call', url?, token?}]` (two at most), `badge` the recipient's `attention` count, `tag` the replace key. Audience: `emit_to_users(recipients)`, one payload per recipient (the badge differs), each connection rendered in its own language (rule 52). No household hook.
50. The `notification` event is a plain emit: the notification hook (rule 51) is not invoked for it, so it cannot loop. A connection that was closed or is not yet registered misses it (no replay); the system push paths of `push.md` cover the closed app.
51. Notification hook: `register_notification_hook(fn)` is registered once at boot by the push module, like the household fan-out (rule 19). `emit_to_user` and `emit_to_users` call it with `(event, audience)` for the types `party.invited`, `party.starting`, `social.follow_request`, `social.follow_accepted`, `social.content_recommended` and `pairing.requested`, sent to users, and ignore every other type (`social.followed` included). It spawns `push::notify` and never blocks or fails the emit. A broadcast (`emit`), a connection-addressed event and `notification` itself never reach it. The catalogue (recipients, text, actions) is `push.md` rules 32 to 37.
52. `lang` (optional query parameter of `GET /api/system/events`, beside `ff`, `tvPlatform` and `name`): the language the connection's `notification` events are rendered in. The value is normalised to its base language when it is one of `en fr de es it pt`, else `en`; a connection without `lang` gets English. It is stored on the connection identity and never changes for the life of the connection.

### Teardown

15. When the client closes or the hub completes the stream: the ping timer is cleared, the bus subscription removed, the connection deleted; if the connection had a `targetId` (read before deleting; an evicted connection has no entry, so it reads none), `remote.targets_changed` is `emit_to_user(userId)`.
16. Completing the stream ends the HTTP response, which is how a drop becomes visible to the client (it reconnects).
   - 15a. A connection queues at most 1024 frames for its stream (a suspended TV or a stalled proxy would otherwise grow it without bound). The emit that finds the queue full closes the connection like a teardown (stream ends after the queued frames, `remote.targets_changed` announced when it was a target, household hook included); the client reconnects and rereads `GET /api/acquisition/progress`.

### Audiences and emit API

17. `emit(event)`: broadcast to every open connection of every user, regardless of role.
17a. `emit_scoped(scope, event)` is the broadcast of frames that name library content: `metadata.started|refreshed|failed`, `markers.season.completed` (`Media(id)`) and `command.started|completed` and the import started|completed|failed frames (`Settings`, `emit_admin`, so they stay in order with the task frames) and `task.progress` through `emit_task` (`Media(subject.mediaId)` when the subject names a media, else `Settings`). A resolver registered at boot (`events::scoped::init`) reduces the connected users per frame: `Media(id)` to the users whose `Visibility` allows that media (library grants and age limit, `libraries.md` rule 34; a missing media admits nobody), `Settings` to the users with `read:Settings` (the audience of `GET /api/system/activity`). Frames queue in emit order and are resolved by one worker, so a sync caller never awaits and frames never overtake each other; the result goes through `emit_to_users`. The queue holds 4096 frames (`SCOPED_QUEUE_MAX`): a frame emitted into a full queue is dropped with a warning. The worker takes every queued frame at once and keeps only the last `task.progress` of each command and scope, every other frame in its place. A recipient's settings permission and `Visibility` are cached for 5 s per user; a library, library access, user or role write calls `invalidate_scopes()` after its commit and clears the cache. With no resolver or a failed lookup the frame is dropped. `queue.updated` and the other payloads that name no content stay `emit`.
18. `emit_to_user(userId, event)`: connections owned by that user. When the event type is `remote.state`, `remote.ack`, `remote.targets_changed` or `remote.stopped`, the registered household fan-out hook is also called with `(event, ownerId)`.
19. `register_household_fan_out(fn)` is registered once by the remote service; its behaviour (grantees of the device or owner plus all enabled admins, minus the owner, via `emit_to_users`; 30 s grant cache; `remote.state` and `remote.stopped` scoped to the device id of `targetId`, the part before `#`) belongs to `remote.md`. Because it calls `emit_to_users`, which never invokes the hook, it cannot loop.
20. `emit_to_users(userIds, event)`: connections of those users; an empty list delivers to nobody (an empty array is a non-null audience). No hook.
21. `emit_to_connection(connectionId, event)` returns a boolean. Polled target (key `polled:<targetId>`): pushed to its queue, `true`; if the queue already holds 20 (`POLLED_QUEUE_MAX`) the event is dropped with a warning and `false`. SSE connection unknown: warning, `false`. Otherwise delivered to exactly that connection only. A caller must not fall back to `emit_to_user` for `remote.command` (it would command every device of the user).
   - 21a. `emit_raw(type, payload, audience)` for plugin events only (`type` starts with `plugin.`; every core event is an `SseEvent`): wire event is `{"type":"plugin.<id>.<type>","payload":<payload>}`; `audience: null` broadcasts, else a user-id list.
22. Superseded-connection eviction: on connect with a `targetId`, every other connection of the same `userId` and same `targetId` is deleted from the registry and its stream is closed by the server. It stops being a target, receives no teardown announce and is skipped by `drop_connections_for_*`. Rationale: a killed webview or dropped mobile network sends no FIN. Two tabs of one device have different `targetId` and coexist; connections without `targetId` are never evicted; the same `targetId` under another user is not evicted.
23. Each `emit*` goes through one `dispatch`: the envelope is delivered to the audience, then published on the bus. Nothing is cached.
24. Backend-internal `subscribe` receives every SSE event envelope's event regardless of audience (including events addressed to one connection through the bus; not polled-queue events and not `sse.connected`/`ping`).

### Connection drops (security)

28. `drop_connections_for_user(userId)`: complete the observable of every SSE connection of the user (teardown of rule 15 runs, announcing `remote.targets_changed` per connection that had a target), delete every polled target of the user; if any polled target was dropped, emit `remote.targets_changed` to the user. Log line `Dropped N SSE connection(s) and M polled target(s) for user U` when either count > 0. Evicted connections are already closed (rule 22).
29. Callers: user update when `roleChanging || enabledChanging` (`roleChanging` = `roleId` differs, `enabledChanging` = `enabled` differs; so re-enabling also drops). Not called on `isAdmin` change, library-access change or user deletion, which only revoke the user's engine sessions, nor on a password change (users.md rule 17 drops the user's connections on its own). Logout calls rule 30's target-scoped drop.
28a. Each SSE connection opened with a session token or ticket records that session. `drop_connections_for_session(sessionId)` completes every connection recorded under it (teardown of rule 15 announces per connection that had a target) and touches no other session or polled target. Called on refresh reuse, logout with a refresh token and `DELETE /auth/sessions/:id`.
30. `drop_connections_for_target(userId, targetId)`: same but scoped to the caller's own device; completes SSE connections matching both, deletes `polled:<targetId>` if owned by the user and returns the commands that target had not drained (`release_polled_target`, `remote.md` rule 21b, hands them, those still within their parked lifetime, to the device's newest live web stream, else its newest silent one, else parks them per user and device (lookup and parking under one lock; a second release adds to them, only a logout or a drop clears them): the device's next web stream, a connection with a non-party `targetId` of that `deviceId`, gets them right after its `sse.connected`, once each; each lives until its own `expiresAt` for a command, 10 s from the release for any other event; expired ones are dropped with a warning, and swept on every release and every connect; a drop for the user or for that target clears them); nothing found: warning `Logout target scope: no connection for user U target T` and return; polled drop emits `remote.targets_changed`. Called from logout with `payload.sub` of the verified access token (cookie, else Bearer) and the body field `targetId`; no `targetId` in the body: warning, nothing dropped; an invalid/expired access token: nothing dropped.

### Target registry (hub half of remote control)

31. `list_for_user(userId)` / `list_all`: every SSE connection with a non-null `targetId` that is not silent (rule 31a) plus every non-expired polled target, except the web SSE connections (not `#party` streams) of a device that has a polled `<deviceId>#native` target of the same account (its native face speaks for it), each as `{connectionId,...identity}`, sorted by `since` descending (newest first). The scan itself expires polled targets whose last poll is older than 30 000 ms (`POLLED_TARGET_TTL_MS`): deleted, log `Polled target T stopped polling`, and `remote.targets_changed` emitted to the target's owner. Expiry is lazy (only when a list runs).
31a. Keepalive. `POST /api/system/events/keepalive` records the time on the connection it names (the id from `sse.connected`), which must belong to the caller. A connection that has sent at least one keepalive and has not sent one for `SSE_SILENCE` (120 000 ms) is silent: not listed, so not resolved or commanded either (a frozen WebView still holds a healthy socket that acknowledges pings, so only the client can say it is reading). A connection that never sent one is never silent (older clients). The connection stays open; the first listing that finds it silent emits `remote.targets_changed` to its owner once, and a keepalive from a silent one lists it again and emits it again. Clients send one every 30 s while their stream is connected.
32. `register_polled_target(userId, identity)`: refuses a missing `targetId` (warning, no-op). Key `polled:<targetId>`. Re-registration keeps `since` and `queue`, refreshes `lastPoll` and identity; first registration, and a re-registration that changes the declared `actions`, emits `remote.targets_changed` to the user. The key doubles as the connection id. The route derives `targetId = <deviceId>#native` server-side.
33. `drain_commands(userId, targetId)`: unknown target or other owner: `null` (route answers 404 `remote.error_device_offline`); else refresh `lastPoll` (no TTL check), return and clear the queue (each command at most once).
34. `resolve_target(userId, targetId)`: among `list_for_user(userId)`, the newest matching row's `connectionId`; with no match, the other half of the device (`deviceIdOf`): the polled `#native` target for a web id, the newest web stream for a `#native` id; else `null`; more than one match logs a warning. Scoping to the user is the authorization.
35. `identity_for(user, connectionId)`: the identity (so `targetId`) of the SSE connection, else of the polled target, that `user` owns; `null` for another user's connection, an unknown id or no input. `has_connection(id)` is `true` only for SSE connections (not polled).
36. Attribution: `claim_attribution(targetId, userId, mediaFileId)` stores one claim per target (overwrites). `take_attribution(targetId, mediaFileId)`: null target or no claim: `null`; the claim is deleted on any read; older than 60 000 ms (`ATTRIBUTION_TTL_MS`): `null`; file mismatch: `null`; else the claimant's user id. Claimed by `remote.command` `load` with a `mediaFileId` (after delivery); taken by playback-info, which re-claims it (fresh timestamp) when the engine open fails.

### Domain bus (backend to backend)

37. `emit_domain(event)` publishes to the domain channel (`subscribe_domain`), which carries domain events only, so a burst of SSE frames never lags it; a subscriber registers a handler. In-process, at-most-once, no persistence, no replay, no retry; a receiver that lags runs its `on_lag` reconcile (`events::listen`) or, where this spec says so, loses the events; a handler that fails is caught and logged `Domain event handler threw on "<type>": <message>`, never reaching the emitter.
38. Domain event payloads (12 types) are in the Events section. The plugin contract's webhook event list equals the domain event types; adding a domain event requires adding it to the plugin webhook event names too.
39. `settings.changed` exists only as a domain event (emitted after the in-process consumers ran); there is no `settings.changed` SSE event.

### `GET /api/system/activity` and the registry

Since UAC the route answers the registry plus the active tasks (`tasks.md` rule 42): a task is an entry of the same shape, an id the registry already holds is listed once (the registry entry wins), and rules 40 to 45 describe the merged list. UAX deletes the registry and leaves tasks only. `task.changed` is the new ping; `activity.changed` stays beside it for released clients.

40. Query: `page` default 1, `limit` default 25; each is parsed with JS `parseInt(x, 10)` semantics and accepted only when finite and `> 0`, else the default (so `page=0`, `page=-3`, `page=abc`, `limit=0` fall back; `limit=1e3` parses as 1; no upper bound on `limit`).
41. Response `{ data, total, dropped }`: `total` = number of top-level rows (a parent and its children count as one), `dropped` = lifetime count of registrations rejected at capacity.
42. Entry shape (JSON order as listed): `id: string`, `type: string`, `subject?: MediaProgressSubject`, `status: 'running'|'pending'`, `current?: number`, `total?: number`, `parentId?: string`; absent fields are omitted from JSON. A top-level row additionally has `children?: ActivityEntry[]` (omitted when empty), children never nest further (a row whose parent is itself a child is in neither list nor `total`). `subject` = `{title: string, mediaId?, mediaType?: string, seasonNumber?, episodeNumber?, episodeTitle?, episodeId?, quality?}`; `quality` is the `media_files.quality` of the file a per-file row works on (`HDTV-1080p`), omitted when empty, so two versions of one episode read differently.
43. Order: running before pending; inside a status group, ascending insertion sequence `seq`; applied to top-level rows and, separately, to each parent's children. `seq` is assigned on first insert and kept across upserts of the same id (pending to running does not reorder).
44. A child whose `parentId` is absent from the registry is listed as a top-level row. Pagination slices the ordered top-level list `[(page-1)*limit, +limit)`; a page past the end returns `data: []` with the real `total`.
45. `upsert_pending(id, type, subject?, parentId?)` stores `{id, type, subject, status:'pending'}` (a re-upsert of a running id returns it to pending and drops `current/total`); `upsert_running(id, type, subject?, current?, total?, parentId?)` stores status running. `parentId` is sticky: the new `parentId` when given, else the existing one.
46. `has(id)` is a synchronous registry lookup used to refuse duplicate work (`409 errors.already_running`); `claim` registers the work atomically with that check; `remove(id)` deletes and schedules a broadcast only if the id existed.
47. Capacity: 20 000 entries (`MAX_ENTRIES`). A new id at capacity is not stored: `dropped++`, one warning `Activity registry at capacity (20000): "<id>" (and further registrations) will not appear until the registry drains`, never again; an existing id still updates.
48. Change ping: every mutation arms a 250 ms timer if none is armed; when it fires one `{type:'activity.changed'}` goes out through `emit_admin` (the settings readers, rule 17a). Mutations inside the window coalesce into that one ping; the next mutation after it fires arms a new timer (no trailing re-arm). The ping has no payload; clients refetch the route.

## SQL

The hub and registry are in-memory: no SQL. Audience resolution for media-scoped events (`viewersForMedia`, `recipientsForMedia`, `adminIds`) is:

1. `viewersForMedia(mediaId)`: `mediaId` null returns `adminIds` (query 3). Else
   ```sql
   SELECT "libraryId" FROM media WHERE id = $1; -- media.library.id, null when no library
   SELECT u.*, r.permissions FROM users u LEFT JOIN roles r ON r.id = u."roleId" WHERE u.enabled = true;
   SELECT "userId" FROM library_user_access WHERE "libraryId" = $libraryId; -- only when libraryId is not null
   ```
   Result: enabled users who have every library (`isAdmin` or role permissions contain `manage:all`), plus (when `libraryId` is not null) users granted in `library_user_access`; when `libraryId` is null only the every-library users. Ids only.
2. `recipientsForMedia(mediaId)`: `SELECT DISTINCT "userId" FROM requests WHERE "mediaId" = $1;` non-empty returns those ids (any request status, disabled users included); empty or `mediaId` null returns `adminIds`.
3. `adminIds`: `SELECT id FROM users WHERE "isAdmin" = true AND enabled = true;` (note: `isAdmin` column only; a role with `manage:all` is not an admin here, unlike the every-library test).

## Events

### Wire events (`SseEvent`, 54 named types + `ping` + `plugin.<id>.<type>`)

Audience legend: B = broadcast to every connection; U(x) = connections of user x (+household hook for the three `remote.*` types); Us(list) = connections of those users; C = one connection. Payload types are TypeScript-style; `?` = may be absent on the wire.

| # | Event | Audience | Payload |
|---|---|---|---|
| 1 | `sse.connected` | C (direct, not via bus) | `{connectionId: string}` |
| 2 | `ping` (named `event: ping`) | per connection | data = `"30000"` (not JSON) |
| 3 | `task.progress` | B | `{command: string, current: number, total: number, message: string, subject?: MediaProgressSubject}` |
| 4 | `subtitle.synced` | B Us(viewersForMedia) | `{subtitleId: number, language: string, mediaId?: number, automatic?: boolean}` |
| 5 | `subtitle.downloaded` | B Us(viewersForMedia) | `{mediaId: number, title: string, language: string, provider: string, subtitleId?: number, reason?: string ('translation'), automatic?: boolean}` |
| 6 | `subtitle.failed` | B Us(viewersForMedia) | `{mediaId: number, title: string, language: string, error: string, reason?: string ('translation'|'rate_limit'), scope?: string ('daily'|'per-minute'), automatic?: boolean}` |
| 7 | `subtitle.list_changed` | B Us(viewersForMedia) | `{mediaId: number}` |
| 8 | `subtitle.translation_progress` | B Us(viewersForMedia) | `{subtitleId: number, mediaId: number, progress: number (0-100)}` |
| 9 | `import.complete` | Us(viewersForMedia) | `{mediaId: number, title: string, seasonNumber?: number, episodeNumber?: number}` |
| 10 | `import.failed` | Us(recipientsForMedia) | `{mediaId: number, title: string, error: string}` |
| 11 | `download.progress` | Us(viewersForMedia); skipped when empty or when the media row is missing | `{mediaId: number, mediaType: 'movie'|'series', downloads: {ref: string, seasonNumber?: number, episodeNumber?: number, itemIds?: number[], progress: number (0-1), dlspeed: number, eta: number, size: number|null, state: DownloadProgressState (incl. `searching`, `plugins.md` rule 79)}[]}` |
| 12 | `stalled.removed` | Us(recipientsForMedia) | `{title: string}` |
| 13 | `queue.updated` | B | `{}` |
| 14 | `activity.changed` | settings readers (debounced 250 ms) | `{}` |
| 15 | `command.started` | B | `{name: string}` |
| 16 | `command.completed` | B | `{name: string, status: string ('completed'|'failed')}` |
| 17 | `rescan.started` | U(requesting admin) | `{mediaId: number, title: string}`; emitted before the `has` check, so a 409 duplicate still announces it |
| 18 | `rescan.completed` | U(requesting admin) | `{mediaId, title, added: number, removed: number, updated: number, subtitleRemovedMissing?: number, subtitleRemovedDuplicates?: number}` |
| 19 | `rescan.failed` | U(requesting admin) | `{mediaId: number, title: string, error: string}` |
| 19a | `media.move.completed` | U(requesting admin) | `{mediaId: number, title: string, files: number, leftover: number}` |
| 19b | `media.move.failed` | U(requesting admin) | `{mediaId: number, title: string, error: string}` |
| 19c | `orphan_import.completed` | U(requesting user) | `{created: number, linked: number, failed: number}`, once a relink batch ends (`ingest.md` rule 73) |
| 20 | `media.files.delete_failed` | U(requesting admin) | `{mediaId: number, title: string}` |
| 21 | `player.command` | C (the session's `sseConnectionId` when still connected), else U(session owner) | `{sessionId: string, mediaFileId: number, userId: number, action: 'pause'|'play'|'stop'|'message', message?: string}` |
| 22 | `markers.season.completed` | B | `{mediaId: number, seasonId: number, seasonNumber: number, introsDetected: number}` |
| 23 | `metadata.started` | B | `{mediaId: number, title: string}` |
| 24 | `metadata.refreshed` | B | `{mediaId: number, title: string, manual: boolean}` |
| 25 | `metadata.failed` | B | `{mediaId: number, title: string, error: string}` |
| 26 | `watch-history.import.started` | B | `{serverId: number, serverName: string}` |
| 27 | `watch-history.import.completed` | B | `{serverId, serverName, users: number, usersCreated: number, imported: number, skipped: number, errors: string[], errorCount: number}` (the first 50 failure messages and the total) |
| 28 | `watch-history.import.failed` | B | `{serverId: number, serverName: string, error: string}` (`error: ''` on audit-row failure) |
| 29 | `seerr.import.started` | B | `{}` |
| 30 | `seerr.import.completed` | B | `{users: number, usersCreated: number, imported: number, updated: number, skipped: number, errors: string[], errorCount: number}` (the first 50 failure messages and the total) |
| 31 | `seerr.import.failed` | B | `{error: string}` (`''` on audit-row failure) |
| 32 | `pairing.requested` | U(hinted user, none without `userId`) | `{userId: number, pairingId: string, deviceName: string, deviceId: string, legacyClient: boolean}` |
| 33 | `remote.command` | C (or polled-target queue) | `{cmdId: string, expiresAt: number (epoch ms, now+10 000), byTargetId: string|null, action: RemoteCommandAction, mediaId?: number, mediaType?: 'movie'|'series', mediaFileId?: number, episodeId?: number, positionSeconds?: number, level?: number, muted?: boolean, trackId?: string, subtitleId?: string|null}`; also carries whatever other validated request fields; JSON key order is the request's fields first, then `type`, `cmdId`, `expiresAt` (`byTargetId` keeps its request position when sent) |
| 34 | `remote.state` | U(owner) + household hook (grantees of the device, admins) | `{targetId: string} & RemoteStatePayload`: `sessionId: string, mediaId: number|null, mediaFileId: number, episodeId: number|null (TS-optional, always sent), mediaTitle: string|null, mediaType?: string (the media's kind, absent until known), episodeLabel: string|null, posterUrl: string|null, fanartUrl: string|null, positionSeconds: number, durationSeconds: number, state: 'playing'|'paused'|'buffering', volume: number|null, muted: boolean|null, playbackRate?: number (the player's speed, 1 by default), stemMode?: 'original'|'guide'|'instrumental'|null, vocalLevel?: number|null, pitch?: number|null, stemsAvailable?: boolean|null, karaokeStage?: boolean|null, karaokeHold?: boolean|null, canShiftKey?: boolean|null (karaoke, `remote.md` rule 35b; absent until reported), queue?: {itemIds: number[], index: number, shuffle: boolean, repeat: 'off'|'all'|'one'} (only on a beat that carries one, `heartbeat.md` rule 25), supportsVolume: boolean, subtitleId: string|null, quality: string|null, qualities: {id: string, label: string, lowBandwidth?: boolean}[]|null, autoplayBlocked: boolean, hasNext: boolean, audioTrackIndex: number|null, subtitleTrackIndex: number|null, lastCmdId: string|null, lastCmdRefused: string|null`; sent every heartbeat, ~10 s per playing session |
| 34a | `remote.ack` | U(owner) + household hook (device-scoped) | `{targetId: string, cmdId: string, refused: string|null}` (`remote.md` rule 21e) |
| 35 | `remote.targets_changed` | U(owner) + household hook | `{}` |
| 36 | `remote.stopped` | U(owner) + household hook (device-scoped) | `{targetId: string, sessionId: string}` |
| 36a | `session.changed` | U(account), no household hook | `{epoch: number|null, itemId: number|null, state: string|null, ownerTargetId: string|null}` (`session.md` rule 15) |
| 36c | `likes.changed` | U(account), no household hook | `{mediaId: number, seasonId?: number, itemId?: number, liked: boolean}` (`social.md` rule 60) |
| 36b | `session.superseded` | C (the previous owner's connection, or its polled queue) | `{sessionId: string, byDeviceName: string|null, epoch: number}` (`session.md` rule 15) |
| 36d | `stream.reload` | C (the connection playing `sessionId`, else every connection of its user: clients filter on the sid) | `{sessionId: string}`: the engine fell back from hardware encoding and the session's playlists now name another init, or the session ended with `node_lost` (its playback node is gone, `presence.md` rule 28, emitted before the presence stop); the player reloads at its position |
| 37 | `social.followed` / `social.follow_request` | U(target user) | `{userId: number, username: string, avatar: string|null}` |
| 38 | `social.follow_accepted` | U(requester) | `{userId, username, avatar: string|null}` |
| 39 | `social.content_recommended` | U(recipient) | `{userId, username, avatar: string|null, mediaTitle: string}` |
| 39a | `notification` | Us(recipients), one payload each | `{id: string, ts: number, ttl: number, cat: string, title: string, body: string, url: string, image?: string, actions?: {id, title, kind: 'open'|'call', url?, token?}[], badge: number, tag?: string}` (rule 49, `push.md`) |
| 40 | `plugin.<pluginId>.<type>` (raw, outside the union) | B, or Us(`[userId]`), or Us(recipientsForMedia) | `{payload: unknown}` (plus `type`) |
| 40a | `acquisition.sources` (a typed `SseEvent` whose fields sit under `payload`) | B | `{payload: {pluginId: string}}` (plus `type`): the sources of an acquisition provider changed, or a provider with a release picker turned ready or stopped being ready (`plugins.md` rules 63, 71) |
| 40b | `acquisition.queue` (a typed `SseEvent` whose fields sit under `payload`) | Us(enabled users holding `media.grab`, admins and `manage:all` included) | `{payload: {pluginId: string, rows: AcquisitionRow[]|null}}` (plus `type`): a provider's `queue.set` changed a row of the acquisition queue; `rows` the changed wire rows (`plugins.md` rule 73) when nothing joined or left the open list and at most 100 changed, else null (`plugins.md` rule 75) |
| 40c | `acquisition.grab-best` (a typed `SseEvent` whose fields sit under `payload`) | Us(the caller) | `{payload: {scope: {mediaId: number, family: string, groupId: number|null, itemId: number|null}, outcome: 'grabbed'|'none'|'skipped'|'busy'|'error'|'timeout', detail: string}}` (plus `type`): the outcome of `POST /api/media/:id/grab-best` (`plugins.md` rule 68) |
| 41 | `party.state` | C (each member of the party) | `{partyId: number, rev: number, state: 'idle'|'waiting'|'paused'|'playing', item: PartyItem, anchor: {position: number, serverTimeMs: number}, whenMs: number|null, by: {userId, username}|null, action: string|null}` (`watch-party.md`) |
| 42 | `party.members` | C (members) | `{partyId, rev, members: PartyMember[]}` |
| 43 | `party.settings` | C (members) | `{partyId, rev, name: string, policy: 'everyone'|'host_only'}` |
| 44 | `party.message` | C (members) | `{partyId, message: PartyMessage}` |
| 45 | `party.reaction` | C (members) | `{partyId, userId, username, emoji: string}` |
| 46 | `party.closed` | C (members) | `{partyId, reason: 'host_ended'|'expired'|'kicked'}` |
| 47 | `party.invited` | Us(invitees) | `{partyId, name, scheduledAt: string|null, host: {userId, username}, item: PartyItem|null}` |
| 48 | `party.starting` | Us(invitees) | `{partyId, name}` |
| 49 | `party.updated` | Us(owner + invitees) | `{partyId}` |
| 50 | `party.signal` | C (one member: the target) | `{partyId, from: {userId, deviceId}, kind: 'offer'|'answer'|'ice'|'bye', data: object}` (`watch-party.md`, Voice) |
| 51 | `party.programme` | C (members) | `{partyId, rev, item: PartyItem|null}` (`watch-party.md`) |
| 52 | `party.proposals` | Us(owner + guests), one payload each | `{partyId, proposals: {id, item: PartyItem, proposedBy, upvoterIds, downvoterIds}[]}` (`watch-party.md`, Proposals) |
| 53a | `task.changed` | settings readers and `Manage Library` holders (`Settings` scope plus the library permission), debounced 250 ms, also when a global pause ends | `{}` (`tasks.md`; clients refetch `/api/tasks`) |
| 53 | `pairing.cancelled` | U(hinted user, none without `userId`) | `{userId: number, pairingId: string}` |
| 40c | `request.changed` | Us(the requester, the request's watchers, every user who can manage requests) | `{requestId: number, status: string, kind: 'add'|'delete'}` (`requests.md` rule 54): a request was created or changed status; a hint to refetch, the status read after the write |

Row 37 is two wire types and row 2 (`ping`) and row 40 are not in the `SseEvent` union, so the table lists 54 of the 71 `SseEvent` types (`subtitle.sync_failed` has no row; the union writes the three `social.followed|follow_request|follow_accepted` as one member at); the round-trip test holds one sample of each of the 71. All `*.started/completed/failed/progress` rows are fire-and-forget; none is retried.

`RemoteCommandAction` = `'load'|'play'|'pause'|'playpause'|'stop'|'seek'|'volume'|'mute'|'next'|'prev'|'shuffle'|'repeat'|'queue'|'enqueue'|'audio'|'subtitle'|'quality'|'browse'`; all absolute except `playpause`, `next` and `prev`.

### Domain events (`DomainEvent`, 12 types, in-process only)

| Event | Payload |
|---|---|
| `media.imported` | `{mediaId: number, externalIds: ExternalId[], mediaType: string, libraryId: number|null, addedByUserId: number|null}` |
| `media.monitored.changed` | `{mediaId: number, monitored: boolean}` (also fired when a season write, a refresh or a rescan flips the derived flag of a series) |
| `media.season.monitored.changed` | `{mediaId: number, seasonNumber: number, monitored: boolean}` |
| `media.removed` | `{mediaId: number, externalIds: ExternalId[], mediaType: string}` |
| `media.files.imported` | `{mediaId: number, family: 'video'|'audio'|'text'|'image', seasonNumber?: number, episodeNumber?: number, episodes?: {seasonNumber: number, episodeNumber: number}[], source: 'download'|'disk'}` |
| `media.acquisition.requested` | `{mediaIds: number[], reason: string}` (starts the core's acquisition sweep of those media, `plugins.md` rule 66; `reason` `media-added` after a direct add) |
| `acquisition.grabbed` | `{mediaId: number, family: 'video'|'audio'|'text'|'image', seasonNumber?: number, episodeNumber?: number}` |
| `acquisition.imported` | `{mediaId: number, family: 'video'|'audio'|'text'|'image', seasonNumber?: number, episodeNumber?: number}` (a provider reported the import, `plugins.md` rule 33; the request lifecycle reads it) |
| `request.created` | `{requestId: number, mediaType: string, externalIds: ExternalId[], userId: number|null, kind: string, seasons: number[]|null}` |
| `request.approved` | `{requestId: number, mediaId: number|null, mediaType: string, externalIds: ExternalId[], seasons: number[]|null, approvedByUserId: number|null}` |
| `library.scan.completed` | `{libraryId: number, added: number, updated: number}` |
| `settings.changed` | `{key: string}` |

`ExternalId` = `{provider: string, value: string}`, the open provider set of `external-ids.md`. `externalIds` names the work by every id it has: for `media.imported` and `media.removed` all the rows of the media's `media_external_ids` (ordered by provider; `[]` for a media with none, such as one created from the disk or by hand without ids), for `request.created` and `request.approved` the one entry `(provider, externalId)` of the request. A kind with no TMDB id, such as a book, is named by its own providers (`isbn`, `asin`) with no change to the shape. `media.files.imported` and `acquisition.grabbed` carry the `family` of the files or the want (`video` is the only one served); their `seasonNumber` and `episodeNumber` are the units of a video media. The events carry no `tmdbId`: a consumer reads the entry whose `provider` is `tmdb`, and a plugin webhook or process consumer that read `tmdbId` must be updated (a breaking change of the Fliks 6.0.0 release, with pluginApi 3).

### In-process subscribers

Two in-process feeds: the all-frames bus (`subscribe`, audience-blind, every SSE frame; tests only) and the domain channel (`subscribe_domain`, `emit_domain` only). Every subscriber below sees every event of its type, at-most-once, and reads the domain channel. A subscriber that lags runs its reconcile through `events::listen`, the loop `presence/feed.rs` shares.

| Subscriber | Event types consumed | Effect | On lag |
|---|---|---|---|
| request lifecycle | `acquisition.imported` | recompute of open requests for the media | the reconcile of `requests.md` rule 43 |
| request lifecycle | `acquisition.grabbed` | APPROVED to PROCESSING for the media and season | the same reconcile |
| new-episode notifier (`push.md` rule 35) | `media.files.imported` | groups imports of a series for 5 minutes, then `push::notify` | lossy by contract: no marker says which import was lost |
| plugin webhook dispatcher | all 12 domain types (filtered by each plugin's declared webhooks) | HTTP webhook delivery | the full acquisition sweep of `plugins.md` rule 66, in place of a lost `media.acquisition.requested`; the delivery itself is lossy by contract |
| plugin process dispatcher | all 12 | NDJSON event to every ready `process` plugin | the same sweep; the push itself is lossy by contract, the lost count goes to each receiving plugin's `eventDropCount` (`plugins.md` rule 46) |

The notification hook of rule 51 is a hub-level hook (like the household fan-out), not a bus subscriber. Not subscribers: media-server dispatch and notification dispatch are direct calls at the emitting sites, and the settings change consumers are the direct calls of `settings.md` rule 11, not the bus.

## Settings keys

none (the hub reads no setting; `engine_*`/`streaming_*` keys are in `engine-glue.md`).

## Jobs/timers

| Timer | Interval | Behaviour |
|---|---|---|
| Ping | 30 000 ms per connection | rule 11 |
| Activity broadcast debounce | 250 ms | rule 48 |
| Polled-target expiry | none (swept on list), TTL 30 000 ms | rule 31 |
| Attribution TTL | checked on take, 60 000 ms | rule 36 |
| Polled queue bound | 20 events | rule 21 |
| SSE connection queue bound | 1024 frames | rule 15a |

## Vectors/parity

No fixture set. The Rust unit tests in `server/crates/server/src/events/` (hub, activity registry) cover the remote target registry, the activity registry, the audience filter, the wire format (rule 7 byte-exact incl. the `id:` counter and the leading blank line) and the 30 s ping with a paused clock.

Parity scenarios (`tasks/activity` covers the tasks half of the list): `server/parity/scenarios/events/` (16 files: keepalive unknown connection and unauthenticated, SSE handshake and auth variants, `remote.targets_changed` and `pairing.requested` delivery, superseded-connection close, activity list, pagination and 403).

## Open questions

None.

