# Spec: tasks

Auth, CASL and error-body rules are in `auth.md` (cited as "auth rule N"). Plan: `plans/unified-activity.plan.md` (decisions cited as D1 to D20); this spec is the state after batch UAC.

Scope: the `tasks` and `task_deps` tables, the `task_control` row, the executors and kinds registry (`crates/server/src/tasks/`), the dispatcher, duplicates, stop, pause, priorities, retention, boot recovery, the restore gate, `/api/tasks*`, the compatibility projections of `/api/commands*` and `/api/system/activity`, and the health check that reads tasks. Not here: the job bodies (`scheduler.md`), the activity registry that legacy producers still write (`events-hub.md`), the optimize queue and its worker protocol (`optimize.md`, `library-optimize-workers.md`), downloads and plugin jobs (out of scope of the plan).

## What each batch brings

UAC ships what this spec states. Later batches move writers onto the same model without changing a rule below; where a rule says "UAx" it is not shipped yet.

| Batch | Moves onto tasks | Touches this spec |
|---|---|---|
| UAC (this) | the `commands` table; `Backup` (both paths) and `RefreshPluginSources` end to end; external kinds | everything below |
| UAM | engine and media kinds, `exec/engine.rs`, the session-open scan as `playback` | `exec/engine.rs`, kinds files, engine adoption in rule 33 |
| UAQ | worker kinds (`jobs` becomes `tasks` + `worker_jobs`), `OptimizeBatch`, the optimize projections | `exec/worker.rs`, rule 19 positions |
| UAS | the scheduler family, schedules and on-demand routes, `scheduler.<name>.enabled`, `plugins::Claims`, the restore confirm flow | routes marked UAS, rule 44 |
| UAI | the import family (D17), `Enrich`, `Settle`, follow-ups as children | kinds, rule 12 `join` for imports |
| UAD | domain queues (merges, sends, subtitles, lyrics) | kinds only |
| UAX | deletes the registry and the accelerators, projections read tasks only | rules 41, 42 |

## Routes

All `Read Settings` unless stated (auth rule 25: `settings.access` or `manage:all`, so `Read Settings` and `Manage Settings` are the same policy here). 401 without a credential, 403 without the policy. A body is `AppError` (`{error, message, statusCode}`).

| Method path | Policy | Request | Response | Errors | Side effects |
|---|---|---|---|---|---|
| `GET /api/tasks` | Read Settings | query `view=live\|flat\|history` (default `live`), `category?`, `state?`, `origin?`, `q?`, `mediaId?`, `scheduled?` (`true` shows successful scheduled roots in history), `page?`, `limit?` | 200 `{data: TaskRow[], total, counts, paused}` (rules 36, 37) | 400 on a malformed number or an unknown `view`, `state` or `origin` | none |
| `GET /api/tasks/{id}` | Read Settings | none | 200 `TaskRow` plus `ancestors: number[]` (root first, empty for a root) | 404 `Task #<id> not found` | none |
| `GET /api/tasks/{id}/children` | Read Settings | `page?`, `limit?` | 200 `{data: TaskRow[], total}`, the direct children in the order of rule 35 | 404 | none |
| `GET /api/tasks/summary` | Read Settings | `since?` (ISO timestamp, default the epoch) | 200 `{playbacks, downloadsAwaitingImport, failuresSince, paused}` (rule 38) | 400 on a malformed `since` | none |
| `POST /api/tasks/{id}/stop` | Manage Settings | none | 204 | 404; 409 with the reason key when `can.stop` is false | rule 21 |
| `POST /api/tasks/{id}/pause`, `/resume` | Manage Settings | none | 204 | 404; 409 | rule 27 |
| `POST /api/tasks/{id}/prioritize` | Manage Settings | none | 204 | 404; 409 | rule 19 |
| `POST /api/tasks/{id}/retry` | Manage Settings | none | 204 | 404; 409 | rule 24 |
| `POST /api/tasks/{id}/interrupt` | Manage Settings | none | 204 | 404; 409 | rule 31 |
| `POST /api/tasks/pause` | Manage Settings | body `{until?: ISO timestamp}` | 200 `{active: true, until}` | 400 on a past `until` | rule 30 |
| `POST /api/tasks/resume` | Manage Settings | none | 200 `{active: false, until: null}` | none | rule 30 |
| `DELETE /api/tasks/history` | Manage Settings | none | 200 `{deleted}` | none | deletes the terminal roots (rule 34) |
| `GET /api/tasks/schedules`, `GET /api/tasks/on-demand`, `POST /api/tasks/schedules/{name}/run`, `POST /api/tasks/on-demand/{name}/run`, `PUT /api/tasks/schedules/{name}` | | | | | UAS, not shipped: `/api/commands/schedulers` and `POST /api/commands` stay the only way to list and run a job |
| `GET /api/system/restore/preflight`, `confirmStop` on `POST /api/system/restore` | | | | | UAS, not shipped: rule 44 |

`GET /api/tasks/summary` is declared before `/{id}`: `summary`, `pause`, `resume` and `history` are never ids.

## Rules

### A. Model

1. One durable table, `tasks` (`1789000001310_unified-tasks.sql`), is the queue and the history of every unit of background work in scope (D1). It replaces `commands`, which the migration drops after moving its rows (rule 40). A forgotten reader of `commands` fails loudly.
2. A row: `id bigserial`, `parentId`, `rootId` (a root holds its own id, so a root is a row whose `parentId` is null), `kind`, `lane`, `dedupeKey`, `payload jsonb` (typed per kind), `mediaId`, `mediaFileId` (both `ON DELETE SET NULL`), `subject` and `label` (display snapshots), `state`, `phase`, `priority`, `position`, `notBefore`, `attempt`, `rerunRequested`, `exempt`, `recoveries`, `retriedBy`, `engineJobId`, `originKind`, `originUserId`, `originRef`, `stoppedBy`, `error`, `result`, the four timestamps. `task_deps (taskId, dependsOn, edge)` holds `after` and `requires` edges (D7). `task_control` is one row, `pausedSince` and `pausedUntil` (rule 30). Every FK has a non-partial index led by its column.
3. `state` is `queued`, `running`, `paused`, `done`, `failed`, `cancelled` or `skipped`. A task is active in the first three. `phase` is a kind-defined step; a root's `phase` is `body` while its own body runs and `children` once the body enqueued everything (D3).
4. Tree (D3). A bulk job is a root whose body enqueues one child per item, in chunks, then ends its own run; the root completes when its body ended and no descendant is active. The body is idempotent: on resume it skips every item that already has a child under the root, whatever that child's state. A bulk body computes its total before enqueuing and stores it in `result.counts.total`.
5. Origin (D4). `originKind` is `scheduled`, `manual`, `download`, `library`, `playback`, `boot` or `system`; `originUserId` and `originRef` complete it; children inherit their root's. The legacy `trigger` maps `manual` to `manual`, `scheduled` to `scheduled`, everything else to `system`, and back to `auto` in the projection (rule 41).
6. Progress (D19). A leaf's progress lives in memory and is merged into API rows; only state and `phase` transitions are written. Progress and state changes reach clients through one coalesced `task.changed` ping (250 ms, `events-hub.md`). A requeued task restarts at 0.

### B. Kinds and executors

7. Every kind is declared once in `tasks/kinds/<family>.rs` (D5): executor, lane and limit, dedupe key, default priority per parent, pausable, stoppable by phase with a reason and a stop note, interruptible, exemption under the global pause (`never`, `when-manual`, `always`) and whether it is inherited, duplicate policy per entry point, payload merge on join, failure policy, restart policy, main phase, category, label key, unit, legacy names, activity id pattern and legacy producers. A kind unknown to the registry reads as external with category `other`.
8. Executors: `server` (an async body; a task running several engine jobs is `server` and owns them), `engine` (exactly one engine job, UAM), `worker` (leased, wire unchanged, UAQ). UAC ships the executor trait, the gate hook and `exec/server.rs`.
9. UAC kinds that run through the dispatcher: `Backup` (lane `backup`, 1, dedupe `backup`, band `user`, not pausable, stoppable, restart `fail`) and `RefreshPluginSources` (own lane, 1, dedupe its name, band `normal`, restart `resume`). Their bodies are the ones of `scheduler.md` rules 22 and 30.
10. External kinds: a kind whose writers have not moved yet. Its rows are written by the legacy code through `jobs/audit.rs`, never dispatched, every `can.*` false (`stopReason` `tasks.stop.external` while active), and failed at boot as `jobs::sweep` does (rule 32). In UAC every name `scheduler.md` rule 3 lists, except `Backup` and `RefreshPluginSources`, is external: `RefreshMetadata`, `RefreshMissingMetadata`, `UpdatePlugins`, `MediaCleanup`, `FollowRefresh`, `PodcastRefresh`, `SubtitleSearch`, `SubtitleUpgrade`, `AcquisitionSweep`, the live TV jobs, `RescanAll`, `RescanMissingFiles`, `RescanStaleProbes`, `FillMissingImages`, `RatingsBackfill`, `GenerateSprites`, `GenerateMissingSprites`, `DetectMarkers`, `DetectMissingMarkers`, `ImportWatchHistory`, `ImportSeerrRequests`, `OrphanImport`.
10c. `IntroDetection` (UAM, `tasks/kinds/media/markers.rs`, category `library`, server, lane and dedupe `markers:<seasonId>` so a series' seasons run together, band `user` (manual), `programme` (import), `normal` (bulk), exempt when `manual`, interruptible, stoppable, route duplicate refused with 400 `Detection already running for season #<id>`, restart `resume`, activity id and type `IntroDetection:<seasonId>`). It runs the intro and outro passes of `markers.md` and owns its engine fingerprint jobs. A season of a bulk job (`DetectMarkers`, `DetectMissingMarkers`) is a root of origin `system` with `originRef {bulk: true}`: not listed in `/api/commands` and no `command.*` events. A root without children reports its own progress counter in `/api/system/activity`.
10a. Per-media user actions (UAM, `kinds/media/metadata.rs`, category `library`, server, band `user`, `WhenManual`, route duplicates refused with 409 `errors.already_running`, no lane limit beyond the dedupe key): `Identify` (`identify:<mediaId>`), `RefreshMediaMetadata` (`refresh-metadata:<mediaId>`, activity type `RefreshMetadata`), `RefreshEpisodeMetadata` (`refresh-episode:<episodeId>`), `MediaMove` (`move:<mediaId>`, not stoppable, restart `rollback`: the boot sweep of `media_moves` undoes it). Their `/api/system/activity` entries keep the legacy type and id.

10b. Media kinds (UAM, `tasks/kinds/media/rescan.rs`). `Rescan` (`server`, lane `rescan:<mediaId>` or `rescan` inside a bulk root, 1, dedupe `rescan:<mediaId>`, band `user` for the route and `normal` in a bulk root, exempt when `manual`, route duplicate refused with 409 `errors.already_running`, restart `resume`) runs the per-media rescan of `media-write.md` rule 59. `Analyze` (`server`, lane `analyze:<mediaId>`, dedupe `analyze:<mediaId>`, a duplicate joins and the payload options are or-ed, exempt when `manual`) crops inline, then enqueues under itself one `SubtitleExtract` and one `GenerateSprite` (`force`, band `user`) per file; its `result.counts.total` is the number of children it created, the progress of the root. `SubtitleExtract` (`engine`, dedupe `subtitle-extract:<fileId>`, join, `force` true, band `user`). The legacy activity entries keep their ids: `Rescan:<mediaId>`, `Analyze:<mediaId>` with children `SubtitleExtract:<fileId>` and `GenerateSprite:<fileId>`.
10d. Stream kinds (UAM, `tasks/kinds/media/stream.rs`, category `library`): `GenerateSprite` and `SourceScan` (`engine`, lane `engine`, 2; dedupe `sprite:<fileId>` and `scan:<fileId>`; 3 tries with waits of 10 s and 60 s; interruptible; the request fn derives the engine priority from the row's band, rule 20; the done hook returns `SpriteMeta` or `SourceScan` as the task `result`, and `SourceScan` also stores the scan; a joined `GenerateSprite` keeps `force`, a joined `SourceScan` keeps its first payload; `GenerateSprite` is exempt under the pause when `manual`) and `Reprobe` (`server`, own lane, 1; dedupe `reprobe:<fileId>`; interruptible; deviation from the plan table: a probe is an engine call, not a background job, so no engine executor). `GenerateSprite` keeps the legacy activity id `GenerateSprite:<fileId>`. Producers: `stream::sprite_file`, `stream::scan_file`, `scan::schedule`, `spawn_scan`, `spawn_stale_reprobe` and the two backfills, which enqueue one task per tick.
11. Categories (closed list for the list `counts`): `maintenance` (`Backup`, `RefreshPluginSources`, `UpdatePlugins`, `MediaCleanup`, `FollowRefresh`, `PodcastRefresh`), `library` (rescans, sprites, markers, `RefreshMetadata`, `RefreshMissingMetadata`, `FillMissingImages`, `RatingsBackfill`), `import` (`OrphanImport`, `ImportWatchHistory`, `ImportSeerrRequests`), `subtitles`, `acquisition`, `livetv`, `other`.

### C. Dispatcher

12. One dispatcher per process, reading `(lane, priority DESC, position, id) WHERE state = 'queued'`. It picks a queued task of a dispatchable kind when: `notBefore` has passed, every `after` predecessor ended, every `requires` predecessor succeeded, its lane has a free slot (the kind's limit), its root is not paused (rule 27), the global pause lets it start (rule 30), the restore gate is open (rule 43), and no earlier task of the lane in its band waits for the same slot. It sets `running` and `startedAt` in one statement that also checks the state, so two dispatchers never start one row. SQL-side changes (a row inserted by a migration or a trigger) are picked up by a 60 s sweep; a producer wakes the dispatcher directly.
13. `after` starts the dependent when the predecessor ended whatever its outcome; `requires` skips it with the predecessor's reason when it failed or was stopped (D7). A skipped task is `skipped`.
14. Ending: the body's result sets `done`, or `failed` with `error {key, params?}`; `result`, `endedAt` and the end event are written in one statement; the dedupe key is released before the end event (the unique index covers active rows only). A root ends `done` when its own body succeeded even if children failed (its `result.counts.failed` records them); it ends `failed` only when its own body fails (D13).
15. Wait reasons (the closed list of D18, in this order, the first that applies): parent paused, global pause, restore gate (`tasks.wait.restore`), retry at a time (`attempt > 0` and `notBefore` in the future, with `retryAt`), after `<task>`, lane full (`tasks.wait.lane_full`). UAM adds the engine reasons, UAQ the optimize ones. A queued task with none of them has no `waitReason`.

### D. Duplicates (D6)

16. Entry points of a scheduled job: the tick ignores an active task of the same key; `POST /api/commands` and the run routes answer 409 `Command "<name>" is already running` when the task is queued or running (`scheduler.md` rule 19); `POST /api/system/backup` joins the active `Backup` task and stays synchronous (rule 44).
17. A request for a queued task joins it: the caller gets its id, priority becomes the higher, `notBefore` the later when the kind re-arms, `after` edges are added, payloads merge through the kind's hook. An exempt requester marks the joined task and its queued descendants exempt. For a running task the kind decides: `join` (await it), `rerun` (set `rerunRequested`; at its end the dispatcher enqueues a fresh task with the same key, payload and parent, or as its own root when the parent ended), `ignore`, `refuse` (the route keeps its 409 or 400). Inside a bulk root an item active elsewhere is a `skipped` child. The unique index on `dedupeKey` for active rows is the last word: a lost race answers as the policy says.

### E. Stop, pause, priority, retry, interrupt

18. `can` on a row (D18, D7): `stop` is true for an active task of a dispatchable kind whose kind and phase allow it; `pause` for a running or queued root of a pausable kind with queued descendants (rule 27); `resume` for a paused root; `prioritize` for a queued task that has another queued or running task ahead of it in its own lane; `retry` for a failed task (rule 24); `interrupt` for a running, interruptible, non-exempt task while the global pause is active. An external kind has every flag false. `stopReason` `{key}` is present when `stop` is false and the task is active.
19. Priority bands (D10): `urgent 3`, `user 2`, `programme 1`, `normal 0`, `background -1`, `verify -10`. `position` orders a lane inside a band. Prioritize sets the band `user` and a `position` below the lane's lowest queued position; it is refused (409 `tasks.error.cannot_prioritize`) for a task not queued behind another in its own lane. The legacy ordered-list prioritize writes consecutive positions (UAQ).
20. Engine priority mapping (D10, UAM): `urgent`, `user` to `High`; `programme`, `normal` to `Normal`; `background`, `verify` to `Low`.
21. Stop (D7): cancels the queued descendants at once and signals the running ones (cancellation token; for engine jobs `DELETE` under the last-waiter rule; for worker jobs the heartbeat `cancel`); `stoppedBy` records the user. A task with `stoppedBy` that ends is `cancelled`. Stopping a root writes one history row with its summary (rule 33 retention applies to the rest). A stop of a task that already ended answers 409.
22. Stopping a running task of a kind whose body cannot be signalled (a `Backup` past its dump) is refused with the kind's `stopReason`; the stop note (`stopNote`) names what stays and what comes back by itself.
23. A global stop of the process (shutdown) does not set `stoppedBy`: the row stays `running` and boot recovery decides (rule 32).
24. Retry (D13), three cases: a failed child of an active root is requeued in place (`attempt + 1`, `error` cleared); a failed child of an ended root, or a failed history root, creates a new root (origin `manual`, `originRef.retryOf = <old id>`) and the old row gets `retriedBy`; a failed external kind cannot be retried. 409 `tasks.error.cannot_retry` otherwise.
25. `POST /api/tasks/{id}/stop` answers 204 once the task is cancelled (queued) or signalled (running); the row reaches `cancelled` when the body returns.
26. Stopping a paused root cancels its queued descendants like any stop; a stopped task is never resumed.
27. Pause (D8): per kind, roots with queued descendants only. A paused root (`state = 'paused'`) keeps its running descendants to the end and the dispatcher skips its queued ones (join on `rootId`) unless they are `exempt`. Resume puts the root back to `queued` when its `phase` is `body` (the idempotent body continues), else to `running`. `held` on a row is true for a queued task whose root is paused or whose start the global pause prevents.
28. A task whose kind is not pausable answers 409 `tasks.error.not_pausable` to `pause`.
29. `retry` on a root that ended `done` with failures is refused: its failed children are retried one by one (rule 24).
30. Global pause (D9). `POST /api/tasks/pause {until?}` sets `task_control.pausedSince = now()` and `pausedUntil`; `resume` clears both. While active nothing starts unless the task is `exempt`; pausable roots behave as paused; everything else is held, light work included; running tasks finish. A scheduled tick during the pause enqueues its root once (the dispatcher holds it). `exempt` is per task: a root gets it from its kind's exemption attribute and origin (`playback` roots; `manual` unit actions of kinds declared `when-manual`; `Backup`, scheduled or manual, which keeps its real next run; the import of a finished download, UAI), a child copies its parent's at insertion unless the parent's kind declares its exemption not inherited, and a join marks a task and its queued descendants (rule 17). When the pause ends (by hand, or at `pausedUntil` through a timer that emits `task.changed`, or at boot when its end passed while the server was down) the held `scheduled` roots start 30 s apart in their enqueue order by setting their `notBefore`. A pause older than a day is a needs-attention entry of the health checks (`Activité en pause depuis N jours`). The optimize queue pause stays its own durable gate (UAQ).
31. Interrupt (D9, D5): `POST /api/tasks/{id}/interrupt` stops a running, non-exempt task of an interruptible kind while the global pause is active and requeues it (`attempt` unchanged, progress back to 0); the requeue is independent of the kind's restart rule. No UAC kind is interruptible: the hook is tested on a test kind and the real kinds come with UAM and UAQ.

### F. Retention, boot recovery, restore

32. Boot (D12), after the migrations and before the dispatcher starts: a `running` row with `stoppedBy` ends `cancelled`; a `running` row of an external kind ends `failed` with `{"key": "system.command_interrupted"}`; another `running` `server` row follows its kind's restart rule: `resume` (requeue; a root goes back to `queued`), `fail` (`system.command_interrupted`), `rollback` (the kind's rollback, then failed). `engine` rows stay `running` until the first engine adoption (UAM); worker rows are left to their lease (UAQ). Recovery increments `recoveries` on each row it requeues; a task's body resets it to 0 when it ends or enqueues a child, and a root whose `phase` is `children` is not counted; a row reaching 2 fails with `tasks.error.crash_loop` instead of resuming. A `queued` row stays queued. Warn `Recovered <n> task(s) at startup`.
33. Under `FLIKS_DISABLE_CRON=1` (exactly `1`, the parity target) the boot recovery and every scheduled producer are skipped and the dispatcher runs, so a manual trigger of a dispatchable kind completes as before; seeded `queued` rows carry a `notBefore` far in the future and seeded `running` rows stay as recorded. External kinds are never dispatched, so a seeded row of one never changes.
34. Retention (D13) applies to roots. History keeps every root whose origin is `manual`, `playback`, `scheduled`, `boot`, `download` or `library`, whatever its outcome; a `system` root stays only when it failed; internal kinds are deleted when they end. When a root ends its `done` and `skipped` descendants, and those cancelled by stopping the root, are deleted and counted in `result.counts`; `failed` ones and those stopped one by one stay and are re-attached to the root before their done ancestor goes. Tasks a legacy producer writes keep `all` until the next major, so `/api/commands` shows them as before. The 03:00 maintenance tick prunes terminal rows older than 30 days (`createdAt < now() - interval '720 hours'`) and no longer runs `post_import::recover` (UAI). `DELETE /api/tasks/history` deletes every terminal root with its descendants and answers `{deleted}` (the roots); active rows stay.

### G. Reading

35. Order (D18). Roots: state `running`, `paused`, `queued`; inside a state `playback` roots first, then the most recent `startedAt` (falling back to `createdAt`), then the highest id. Children of a card: `failed`, `running`, `paused`, `queued`, then `createdAt` ascending, then id. The flat view uses the root order over all rows with `failed` first.
36. `GET /api/tasks` views. `live`: the active roots, each with its first 5 children nested in `children` (never deeper). `flat`: every active task of any depth plus the failed descendants of active roots, one level, `children` omitted. `history`: the terminal roots kept by rule 34, newest `endedAt` first, then id; successful `scheduled` roots are hidden unless `scheduled=true` (their failures, and partial failures, always show). `category` filters roots by their kind's category or an active descendant's; `state`, `origin` filter the rows; `q` is a case-insensitive substring of the subject title; `mediaId` keeps tasks of that media. `page` and `limit` as `scheduler.md` rule 20 (default 25, maximum 100); `total` counts the matching rows before the page.
37. Envelope. `counts` maps a category to the number of roots of the view before the `category`, `state`, `origin` and `q` filters (categories with no root are absent). `paused` is `{active, since, until, exempt, finishing}`: `since` and `until` are ISO timestamps or `null`; `exempt` lists the label keys of the exemption classes (`tasks.exempt.playback`, `tasks.exempt.manual_unit`, `tasks.exempt.backup`, `tasks.exempt.download_import`) while active, else `[]`; `finishing` is the running `TaskRow`s while active, else `[]`.
38. `GET /api/tasks/summary`: `playbacks` = active playback sessions, `downloadsAwaitingImport` = finished downloads whose import has not started, `failuresSince` = roots that ended `failed`, or `done` with `result.counts.failed > 0`, after `since` (cancelled ones never count), `paused` = `{active, since, until}`.
39. Visibility (D16): an API key with a library scope sees only tasks whose `mediaId` is visible to it, and never a `subject` it cannot see; `task.changed` goes to settings readers.

#### `TaskRow`

Keys are written in this order; an absent optional key is omitted, never `null`. Dates are ISO-8601 with ms and `Z`.

- Always: `id`, `kind`, `category`, `label {key, params?}` (`tasks.kind.<kind>`), `state`, `held`, `priority` (the band integer), `rootId`, `exempt`, `attempt`, `failedDescendants`, `activeDescendants`, `childCount` (direct children), `createdAt`, `can {stop, pause, resume, prioritize, retry, interrupt, stopReason?}`.
- When set: `subject` (the stored snapshot, `events-hub.md` rule 42 shape), `phase`, `progress {current, total, unit?}` (an active root whose `result.counts.total` is set: `current` is `counts.done` plus the finished descendants still present; a leaf's progress is in memory), `step`, `waitReason {key, params?}`, `retryAt`, `lastError`, `origin {kind, userId?, userName?, device?, ref?}` (roots only; `device` is `originRef.device`, `ref` the rest of `originRef`), `parentId` (children), `children` (live roots and the detail of a root), `executor {kind, name, device?}` (engine and worker runs only), `startedAt`, `endedAt`, `error {key, params?}`, `summary {key, params?}` (`result.summary` of an ended root), `stoppedBy {userId, userName}`, `retriedBy`, `retryOf`, `stopNote {key, params?}`.

### H. Compatibility projections (D15)

40. The migration moves each `commands` row into `tasks` with the same id: `kind` and `lane` = `name`, `rootId` = `id`, `position` = `id`, `payload` = the legacy body without `error`, `error {key}` from `body.error`, `originKind` by rule 5, an active row (`queued`, `running`) becomes `failed` with `system.command_interrupted` (whatever stopped the server), `completed` becomes `done`. The sequence continues after the highest id. It disables `set_updated_at` around the move.
41. `/api/commands` and its row `{id, createdAt, updatedAt, name, status, startedOn, endedOn, trigger, body}` are computed from tasks whose `kind` is a legacy name (`scheduler.md` rule 3 and the live TV, history and marker names), one id space for rows written before and after:

    | tasks | `/api/commands` row | `/api/system/activity` entry |
    |---|---|---|
    | `queued` | `queued` | `pending` |
    | `running`, `paused` | `running` | `running` |
    | `done`, `skipped` | `completed` | removed |
    | `failed` | `failed`, `body.error` = `error.key` | removed |
    | `cancelled` | `failed`, `body.error = "system.command_interrupted"` | removed |

    `name` = `kind`, `startedOn` = `startedAt`, `endedOn` = `endedAt`, `trigger` by rule 5, `body` = `payload` merged with `error` when set, `null` when both are empty. A kind projects only the rows today's code writes (its legacy producers). `DELETE /api/commands/history` deletes the terminal tasks of legacy names. Both projections live in `jobs/audit.rs` and `events/activity.rs` and are listed in `compatibility.md` under "Retirements waiting for the next major".
42. `GET /api/system/activity` is the registry plus tasks. A task is an entry `{id, type, subject?, status, current?, total?, parentId?}`: `type` = `kind`; `id` = `kind` for a root, `IntroDetection:<payload.seasonId>` for a marker child, `<kind>:<id>` for any other child (the kind's legacy id pattern, UAM and later batches register theirs); `subject` the stored snapshot; `current` and `total` from the task's progress; `parentId` the parent's entry id when the parent is active. When the registry already holds the id (a legacy producer still writing it) the registry entry wins: nothing shows twice. Ordering and paging follow `events-hub.md` rules 43 and 44 with tasks after registry entries inside a status group, by id. A failed, cancelled, done or skipped task is not listed. `?source=registry` lists the registry alone (the parity runner's idle probe, rule 33 seeds never settle).
43. Restore gate (D11). `restore::Gate` is two-way: a restore is refused while `plugins::Claims` or a plugin import holds, and while the gate is closed the dispatcher starts nothing and waiting tasks read `waitReason = tasks.wait.restore`. In the restored database the `Backup` row that produced the dump ends `done`, the other `running` `server` and `engine` rows end `failed` with `tasks.error.interrupted_by_restore` (the legacy projection reads `system.command_interrupted`), `queued` and `paused` rows stay and resume, rows of external kinds fail as at boot, and the global pause is cleared.
44. Until UAS, a restore is refused with today's 409 `A command is running` while any task of an external kind is active, or a `server` task that cannot be stopped runs; the `confirmStop` flow and `GET /api/system/restore/preflight` are not shipped. `POST /api/system/backup` runs a `Backup` task with `payload.prune = false`, awaits it and answers today's 201 body (read by `client/src/app/features/system/backups/backups.ts`), so the gate sees it; the scheduled and manual `Backup` of `POST /api/commands` prune as before.
45. Health check (`health/mod.rs`): a core scheduled job alerts when the last ended root of its name is `failed`, never `cancelled`, never a partial failure (`done` with failures). The pause entry of rule 30 is the only other task input.

## SQL

- Last ended root per name (health): `SELECT DISTINCT ON (kind) kind, state FROM tasks WHERE id = "rootId" AND state IN ('done','failed') ORDER BY kind, "endedAt" DESC NULLS LAST, id DESC`.
- Dispatch pick: `SELECT id FROM tasks WHERE state = 'queued' AND lane = $1 AND "notBefore" <= now() ORDER BY priority DESC, position, id LIMIT 1 FOR UPDATE SKIP LOCKED`, joined on `rootId` against paused roots and on `task_deps` for the edges.
- Commands projection list: `SELECT ... FROM tasks WHERE kind = ANY($legacy) ORDER BY "createdAt" DESC, id DESC OFFSET $1 LIMIT $2`.

## Events

`task.changed {}` to settings readers and `Manage Library` holders, coalesced (250 ms), also at the end of a pause (`events-hub.md`). The legacy events (`command.started`, `command.completed`, `task.progress`, `activity.changed`) are emitted for every legacy producer as before.

## Settings keys

None in UAC. Environment: `FLIKS_DISABLE_CRON` (rule 33). UAS adds `scheduler.<name>.enabled`.

## Vectors/parity

Unit tests (scratch database): dispatcher order with bands and positions, `after` and `requires`, a duplicate joins, reruns, is ignored or refused per kind, stop against finish, pause against dispatch, the global pause with every exemption class and its inheritance and exemption on join, retention by origin and re-attachment, boot recovery with the crash-loop cap, the restore gate both ways, the migration of `commands` on a seeded copy, the FK index test.

Parity: group `tasks` (`parity/scenarios/tasks/`, seed `tasks`): `list-live`, `list-flat`, `list-history`, `detail`, `children`, `summary`, `not-found`, `forbidden`, `requires-auth`, `activity`. Group `commands` (seed `commands`, rows now on `tasks` with the same ids): its `expect`s are the oracle of rule 41 and never change.

A scenario that seeds active tasks leaves `GET /api/system/activity` non-empty: the runner's idle wait must not count tasks (`parity/README.md`).

## Open questions

- `Backup` `stopNote` and the phase after which it cannot be stopped (UAC decides with the body).
