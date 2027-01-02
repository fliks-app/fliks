# Library optimization: remote workers

A remote worker is the engine binary started with `--worker-url` (or `FLIKS_WORKER_URL`) and `FLIKS_WORKER_TOKEN`. It speaks the same protocol as the local engine (`fliks-engine/PROTOCOL.md`, "Worker protocol"); this page is what the server adds for it.

## Tokens

- Created in Settings > Optimization workers: `POST /api/optimize/workers/tokens` returns the `fkw_` secret once; only its SHA-256 is stored (`worker_tokens`).
- `PATCH /api/optimize/workers/tokens/{id}`: `name`, `enabled`, `pathAccess`, `pathMappings`, and the node fields (`role`, `playbackUrl`, `maxSessions`, `maxTranscodes`, `nodeSettings`, "Playback nodes"). `DELETE` revokes. A disable, a revocation or a patch that changes `pathAccess` or `pathMappings` puts the token's leases back in the queue; a rename keeps them.
- `GET /api/optimize/workers/tokens` lists the tokens (manager scope, never the secret): the stored fields, the node fields and `node: NodeStatus|null` ("Playback nodes", rule N10).
- `WorkerAuth` accepts the local `hostToken` or a live token and is the only guard of `/engine/workers/*` and `/engine/jobs/*`. A job is fenced by `workerId = t<tokenId>:<instance>`, so a token can never touch another token's lease.
- One machine per token. A hello from a new instance of a token makes it the token's instance: the previous one is forgotten, its leases go back to the queue (log `worker token <id>: instance <old> replaced by <new>`), and its hellos answer `409` with code `token_in_use`, so its next lease (`404 unknown worker`) never brings it back. A restarted engine is a new instance and takes the token over at once. The refusal is held in memory while the refused instance keeps asking (`LIVE`); a server restart clears it, and the instance whose hello comes last keeps the token.

## Lease routing

1. Device caps: `deviceMaxJobs` keys are `<scope>/<device>`, `scope` = `local` (the main engine) or `t<tokenId>`, or a bare `<device>` for every worker; the scoped key wins. A cap replaces the device's declared `maxJobs`, which applies when no key is set; it may raise it. A cap of 0 keeps the device out of every job with a `plan.codec` (encodes); it still takes the other jobs (verify, metadata, remux, `separate`) with its declared slots.
2. Hardware first: a job whose plan has a codec and is not `software` goes to a device whose hardware encoders hold the codec. A device leases it in software only when no eligible device encodes that codec in hardware. Eligible: live (`LIVE`), cap not 0, and its worker can be served (`pathAccess: shared`, or `none` from an engine whose `hello.features` holds `relative-input-url`). For a plan with extra subtitles, which only path-reading workers take ("Reaching the library"), only the devices of path-reading workers count.
3. A remote worker that fails a job with class `io` or `access` hands it back: the job is queued again at once, no failure counted, and that instance gets no lease until its next hello or a change of its token's access or mappings. `GET /api/optimize/workers` answers `blocked: true` for it. The local engine's `io` and `access` failures stay final.
4. `GET /api/optimize/workers` rows carry `scope` (the key prefix of rule 1) and `maxJobs`: per device id, the cap a lease applies (rule 1, 0 included).
5. `deviceGpuPlaybackBeforePause` is keyed like `deviceMaxJobs` (rule 1, the scoped key wins) and falls back to `gpuPlaybackBeforePause`. A worker's `hello` answer carries, per device it declared, the resolved reserve in `deviceGpuPlaybackBeforePause` and the job limit in `deviceMaxJobs` (the cap, or the declared `maxJobs` when the cap is 0 or absent).

## Karaoke separation

A heartbeat's `deviceId` (the device a leased job runs on when it is not the leased one, `cpu` for the software work of a GPU lease) is kept in `jobs."runsOn"`, cleared at each lease. A leased job counts against `maxJobs` of `runsOn` when set, else of `deviceId`, up to twice its `maxJobs` leases in all. A `hardware` failure of a plan not yet `software` requeues it at once with `plan.software` set and `result.cpuFallback`, for the `cpu` devices only; on a `software` plan it fails the job. A manual retry (queue page or Activity) of a job with `result.cpuFallback` clears `plan.software`, so the GPU gets it again. `GET /api/optimize/jobs` answers `runsOn` while the job is leased.

A worker's `hello.features` (the engine's, e.g. `karaoke-separate`, `onnx-cuda`) is kept with the instance. A queued `separate` job (`karaoke.md` rule 16) is leased to an eligible token worker, on its `cpu` device (it counts against that device's `maxJobs`), as `{"type": "Separate", ...}` with `modelVersion`, `inputPath` or `inputUrl` and `inputToken`; there is no `stagedPath`. A worker that cannot get the model at that version fails it with the `model` class: the job goes back to the queue after 60 s without counting a failure, and that worker gets no more `separate` job until its next hello.

## Analysis jobs

The three analysis jobs of the engine, a sprite (`GenerateSprite`), a fingerprint (`IntroDetection`) and a subtitle OCR (`SubtitleOcr`), run on a remote worker when one has a free slot, else on the main engine. The task that needs one waits for it either way; `queue/offload.rs` is the only place that chooses.

1. A worker counts when it is live, runs under a token, announces the feature of the job in its hello (`sprite`, `fingerprint`, `subtitle-ocr`), may be leased a job now (not `blocked`, no `needsUpdate`, queue not paused, window open) and its `cpu` device is ready. Its free slots are its `maxJobs` (the declared ones when capped at 0) minus the jobs running there. A job is queued only while the free slots outnumber the analysis jobs already queued, checked one at a time. A busy worker takes none: the jobs run on the main engine as before.
2. The job is an `analysis` worker task (`tasks.md` rule 9b) with `payload.job`, the engine's own job, leased on the `cpu` device to a worker that announces its feature. Two identical requests on an unchanged file share one job, so a task resumed after a server restart finds the one still leased.
3. A sprite the main engine already holds (`GET /v1/sprites/{id}`) is not offered unless it is forced.
4. The task takes its job back, and runs it on the main engine, when no worker leased it within 10 s, when its worker held it that long for a playback, when its worker is lost, or when it failed there. A stopped task takes its job back too: the worker hears `409` at its next heartbeat. An analysis is leased once, never retried on a worker, and no failure is kept in the history.
5. A worker that failed an analysis is offered none for 10 minutes, or until its next hello. It keeps its other jobs. A `busy` or `stale` failure does not count, nor one on the server's side.
6. `result` carries `analysis`, the engine's job result. It is refused when its type is another one or when the file's size or mtime changed since the job was queued (`stale`). A sprite sheet is uploaded with `?name=sprite` ("Stem upload", `shared` workers included) and checked against `outSize` and `outSha256`, then handed to the main engine (`PUT /v1/sprites/{id}`), which serves it.
7. While a worker holds the lease of a `GenerateSprite` or `SubtitleOcr` task, the task leaves its lane slot to the next one.
8. Analysis jobs appear nowhere as jobs: not on the optimization page (only in the load of their worker), its counts or its events, and not in the task views, where the waiting task shows their progress. The global pause does not hold them: their task already runs.

## Reaching the library

The admin sets, per token, how the worker reaches files (the worker never declares it):

| `pathAccess` | Lease | Output |
|---|---|---|
| `shared` | `inputPath` and `stagedPath` translated by `pathMappings` (longest `from` prefix wins); extra subtitle paths in the plan too | written by the worker on the shared folder; commit checks its size like a local output |
| `none` | `inputUrl` = `/api/stream/{file}?download=1`, a path the worker appends to its own worker URL, and `inputToken` | uploaded to the server, see below |

Stems of a `separate` job are uploaded by every worker, `shared` ones included: the stem cache is not under the mappings.

`none` reads from the address the worker already reaches the server at (`FLIKS_WORKER_URL`, a sub-path kept), never from `public_url` or the `Host` of the lease request. Only an engine whose hello advertises `relative-input-url` is leased: an older one is leased nothing, and `GET /api/optimize/workers` answers `needsUpdate: true` for it. Verifications (`verify`), metadata edits and plans with extra subtitles (server paths) read or write by path: they are only leased to path-reading workers.

## Read grant (`inputUrl`)

The lease mints an `fkj_<job>.<attempt>.<file>.<mac>` credential, signed with a key derived from the server secret and bound to (job, attempt, media file); it stays valid across a server restart while the lease does. The main engine's resolver answers it for the `download` purpose of that file only, while the job is leased at that attempt, with `ttlS = min(60, remaining lease)`. The grant is dropped and `POST /v1/revoke { credential }` is sent when the lease ends: a 409, a result, an expiry, a hello that abandons it (swept at that hello), a token change. The queue's 15 s sweep catches the rest.

## Output upload (`PUT /engine/jobs/{id}/output`)

- The server stages beside the source, exactly as for a local worker (`.fliks-opt-<id>-<attempt>.tmp`); the path never leaves the server.
- Chunks of at most `uploadChunkBytes` (8 MiB). `Upload-Offset` must equal the bytes held, else `409` with `{ receivedBytes }`; the worker continues from it. The lease (`X-Fliks-Attempt`, `X-Fliks-Worker-Id`) is fenced like a heartbeat: a mismatch is a `409` without an ack.
- A chunk renews the lease in the fenced statement that checks it. An upload above twice the source size plus 64 MiB is refused with `413`. The file is cut to the bytes counted before each chunk, so a failed write leaves nothing behind.
- One lock per (job, attempt); SHA-256 is computed during reception. After a server restart the first chunk folds the existing file back into the hash.
- `result` compares `outSize` and `outSha256` with what was received; a mismatch is a `network` failure (retried).

## Stem upload (`PUT /engine/jobs/{id}/output?name=<vocals|instrumental|guide|sprite>`)

- Same headers, chunking, offset, `409` and ack rules as above, one independent upload per name; an unknown name is `400`. The fence adds `kind = 'analysis'` for `sprite`, `kind = 'separate'` for the stems and `kind = 'optimize'` when `name` is absent, so a mismatch is `409`. The cap per stem is twice the source size plus 64 MiB, 64 MiB for a sprite.
- Staged at `<cache>/karaoke/.uploads/<job>-<attempt>-<name>.part`; the queue cleanup removes the files whose attempt no longer holds a lease.
- `result` carries `separate` (`model`, `modelVersion`, `provider`, `durationSeconds`, `stems[]` of `{name, size, sha256}`) with `outSize` 0; each stem is checked against its upload, a missing or mismatched one is a `network` failure (retried). A good result is committed by the server under the lease's fence and ends the job `done` (`karaoke.md` rules 13, 16).

## Network and deployment

- A worker outside the LAN must use an `https://` `--worker-url`: the token and every output travel in it.
- Behind nginx, set `client_max_body_size` above 8 MiB (default 1 MiB answers every chunk `413`, a `network` failure).

## Windows and macOS workers

The released engine binary is the worker; no installer change. Set `FLIKS_WORKER_URL` (the server address this machine reaches: a LAN address, or https off the LAN), `FLIKS_WORKER_TOKEN` (the `fkw_` secret) and `FLIKS_TRANSCODE_DIR` (a folder with room for one output per job). With `pathAccess: shared`, add the mappings in the Workers screen.

- Windows: run `fliks-engine.exe` as a service, e.g. NSSM: `nssm install FliksWorker C:\fliks\fliks-engine.exe`, then `nssm set FliksWorker AppEnvironmentExtra FLIKS_WORKER_URL=... FLIKS_WORKER_TOKEN=... FLIKS_TRANSCODE_DIR=D:\fliks-work`. With `pathAccess: shared` on an authenticated SMB share, the service runs as a user that can open it (`nssm set FliksWorker ObjectName`): LocalSystem cannot (os error 1312).
- macOS: a launchd agent in `~/Library/LaunchAgents/app.fliks.worker.plist` with `ProgramArguments` (the binary), `EnvironmentVariables` (the three variables), `RunAtLoad` and `KeepAlive` true; load it with `launchctl bootstrap gui/$UID <plist>`.

## Playback nodes

A node is a worker token with a role: the engine binary started with `FLIKS_WORKER_URL`, `FLIKS_WORKER_TOKEN` and `FLIKS_NODE_LISTEN=<addr>` (or `--node-listen`), which the main engine (the "front") dials to run on-demand playback sessions on it. The engine side (listener, placement, relay, update) is `fliks-engine/docs/spec/nodes.md`; the engine wire is `PROTOCOL.md`. The server never talks to a node: it configures the front (`engine-glue.md` rule 57) and answers the node's hello.

N1. `worker_tokens` gains `role text NOT NULL DEFAULT 'jobs'` (CHECK `jobs|playback|both`), `"playbackUrl" text NULL` (CHECK not null unless `jobs`), `"maxSessions" int NULL` and `"maxTranscodes" int NULL` (CHECK >= 1, null = no cap), `"nodeSettings" jsonb NOT NULL DEFAULT '{}'` (`ffmpegSlots`, `gpuRenderNode`, `openclDevice`, `ortThreads`, `cacheMaxBytes`, `cacheTtlMs`, `optimizePauseRestart`, `jobMinFreeBytes`, all optional: the node's own engine default applies to an absent one; an unknown key or a wrong type is a 400). `playbackUrl` is the URL the front dials, set by the admin, never declared by the node.
N2. PATCH validation, all 400 with a code: `playback_url_required` (role `playback` or `both` without a URL), `playback_url_needs_https` (rule N3), invalid caps or `nodeSettings`.
N3. `playbackUrl` is `https://`, or `http://` only for an IP literal in a loopback, private, link-local or ULA range, or a single-label, `.local`, `.lan` or `.home.arpa` host; anything else is `playback_url_needs_https`. A node off the LAN needs a TLS proxy in front of its listener and an `https` `public_url` for its `none` reads. `playbackUrl` carries no credentials, query or fragment (400). The private-host `http` rule is syntactic (it never resolves the name): use an IP literal or a name you control.
N4. Roles. `jobs` (default): today's worker. `playback`: the hello answer carries `jobs: false` (absent means true), so the node starts no lease loop and says hello every 60 s as its keepalive; the queue never leases to a `playback` token (filtered in the lease query too). `both`: leases and playback. Only `playback` and `both` tokens become `nodes.members` of the front.
N5. Node token. `fkn_` + hex HMAC-SHA256(`node_key`, `"node:" + tokenId`), `node_key = sha256("fliks-playback-nodes:" + jwt_secret)` (the grant-key pattern): stateless, the same across restarts, changed only by a new token row or a new JWT secret. It is returned in `WorkerHelloResponse.nodeToken` for `playback` and `both` tokens and given to the front in `nodes.members[].token`; it authenticates the front to the node only, never node to server, never in an ffmpeg argument.
N6. A PATCH that changes `role`, `playbackUrl` or `enabled`, and a revocation, drops the token's registered instances: the next lease of a `both` node answers `404 unknown worker` and it says hello again, picking up its new role, token or refusal. A `playback` node is never registered (its keepalive is a hello, which always answers): it picks up the change at its next keepalive hello (up to 60 s; the front stops using it at once through the config push), and a disabled or revoked token gets 401 at that hello. A change of the front's engine instance drops every `both` instance the same way, so each hears its new update target within one keepalive; a `playback` node hears it at its next hello.
N7. Hello. `WorkerHello` gains `platform?` (the node's compile target: `linux-x64`, `linux-arm64`, `darwin-arm64`, `windows-x64`) and `pack?: ("tools"|"karaoke")[]` (the parts next to its executable). `WorkerHelloResponse` gains `nodeToken?`, `jobs?`, `update?: {version, sha256, toolsSha256?, karaokeSha256?}` and `updateUnavailable?: "front_version_unpinned"|"no_artefact"`, all additive.
N8. Update offer. The target is the front's `engineVersion`. The server embeds `engine.lock` at build time. To a `playback` or `both` instance whose `engineVersion` differs, the answer carries `update` when the target equals the lock's version and the lock holds a digest for the hello's `platform` and for each part of `pack`; else `updateUnavailable: "front_version_unpinned"` (the front runs another release than this server's lock: no offer, the nodes stay `incompatible` until it runs the pinned one) or `"no_artefact"`. The server sends digests only: the node builds every URL itself and checks both the server's digest and the release's own `.sha256`. A matching version gets neither field.
N9. Per-token fields of the member pushed to the front (`engine-glue.md` rule 57): `id` = `t<tokenId>`, `name`, `url` = `playbackUrl`, `token` (rule N5), `pathAccess`, `pathMappings` (empty for `none`), `maxSessions`, `maxTranscodes`, `settings` = `nodeSettings`. `sourceUrl` of the config is the `public_url` setting.
N10. `node` of a token row is the front's `GET /v1/nodes` entry for `t<tokenId>` without `url` (state `connecting|up|updating|down|unauthorized|incompatible|misconfigured`, `error?`, `engineVersion?`, `instanceId?`, `lastContactMs?`, `update?`, `sessions`, `transcodes`, `maxSessions?`, `maxTranscodes?`, `cacheUsedBytes?`, devices, cpu); `null` for a `jobs` token or while the front is down. `sessions` and `transcodes` are the front's counts, the only ones. `misconfigured`: the member `url` is not http(s) with a host; terminal until the member changes, never placed on. A failed config push: the node stays `connecting` with `error` `config push failed: ...`, is retried at every poll and keeps its placed sessions; only `down` is a node loss.
N11. A state change of a node (`NodeStateChanged` from the front) is sent to managers over SSE as `optimize.node_state {tokenId, state, error?}` (`emit_managers`) and logged (warn on `down`, `unauthorized`, `incompatible`, `misconfigured`).
N12. Deployment. The listener needs a reachable address and port; the front and every node run the exact same engine version (a node follows the front through the update offer: on its own for a binary install, by the image tag in Docker). Docker nodes run the fliks image at the front's tag with command `fliks-engine` and the node variables, and disable the image healthcheck (`--no-healthcheck`, or `healthcheck: {disable: true}` in compose). Self-update needs a service manager that restarts the process after exit code 75. The operator doc is https://docs.fliks.media/administration/optimization-workers.

## Workers list

`GET /api/optimize/workers` rows carry `karaoke`, true when the instance takes `separate` jobs now (`karaoke.md` rule 16). The queue pause and schedule window apply to `separate` jobs like any other. The karaoke kinds `align` and `melody` are never leased to a worker: the server's own karaoke worker (`karaoke.md` rule 13, `workerId` `server:karaoke`) leases them, and `separate` jobs too, with the same lease, heartbeat, fencing and expiry, inside the server.
