# Spec: live TV recordings

Scope: what gets recorded, who may ask, and how the engine is made to match. The engine half (the capture itself, `/v1/live/recordings`, `/v1/live/pipes`) is the engine's `docs/spec/live.md`. Capacity and holds: `livetv-sessions.md`. Code: `livetv/recordings/` (`drive`, `schedule`, `routes`), `fliks_domain::livetv::{recording, recording_plan}`. The import of a finished recording, retention and notifications are a later part of this spec.

## Routes

All take `livetv.read`. Writes need a session token. A user sees and changes what they asked for; `Manage Settings` sees all. Paddings are in minutes, 0 to 240.

| Route | Request | Answer |
|---|---|---|
| `GET /api/livetv/recordings` | without cancelled rows and rows nobody still asks for | `{items: Recording[]}` |
| `POST /api/livetv/recordings` | `{channelId, startsAt, mediaType?: "movie"\|"series", padBefore?, padAfter?}` | 201, or 200 when the airing was already asked for |
| `PATCH /api/livetv/recordings/:id` | `{padBefore?, padAfter?}`; `padBefore` only while scheduled | `Recording` |
| `POST /api/livetv/recordings/:id/stop` | running only | keeps and imports what was recorded |
| `POST /api/livetv/recordings/:id/retry` | failed with files only | `Recording` |
| `DELETE /api/livetv/recordings/:id` | scheduled or running: the caller leaves; finished: the line is hidden; failed: it goes with its files; `importing`: 409 | `{ok: true}` |
| `GET /api/livetv/recording-rules` | | `{items: Rule[]}` |
| `POST /api/livetv/recording-rules` | `{channelId, startsAt, anyChannel?, mediaType?, newOnly?, padBefore?, padAfter?, keepLast?, deleteWatched?}` | 201, or 200 for the caller's same show and channel; `Rule` |
| `PATCH /api/livetv/recording-rules/:id` | `{anyChannel?, mediaType?, newOnly?, padBefore?, padAfter?, keepLast?, deleteWatched?, enabled?}` | `Rule` |
| `DELETE /api/livetv/recording-rules/:id` | | `{ok: true}` |

`Recording` = the row without `stagingDir`, plus `mine`, `ruleId?`, `can: {edit, stop, delete, retry}` and, on an active row, `plan: {status: "ok"|"trimmed"|"conflict", startsAt, endsAt, with: [{id, title?, startsAt, endsAt}]}` (`title` absent for someone else's recording). `Rule` = the row plus `channelName`, `mine` and `upcoming: Recording[]`; a rule whose channel was deleted reads `anyChannel: false`, `channelId: null`, `enabled: false`.

Errors: 404 programme or channel (absent, disabled, denied group); 409 `{code: "livetv_recording_no_library"}` (the target library is unset), `{code: "livetv_recording_restricted"}` (restricted channel, restricted library unset), `{code: "livetv_recording_no_access"}` (the library is closed to the caller). The same for a rule.

`GET /api/livetv/status` carries `recording: {series, movie, restricted, newFlag}`: the first three `ok`, `unset` or `no_access`, `newFlag` true when a guide programme is marked new; channel items carry `restricted`. SSE `livetv.recordings.changed` (no payload) goes to users with `livetv.read`.

## Rules

1. The row is the truth. `drive` is one idempotent pass that lists the engine's recordings first and reads the active rows after; no answer from the engine, no action. One pass at a time; it runs at boot, at each engine resync, on `RecordingChanged`, on a schedule change, and at the next start or end (60 s at most). Skipped under `FLIKS_DISABLE_CRON`.
2. An airing is `(channelId, startsAt)` in the times clients see (guide shift applied). One active row per airing; several requesters join it. Padding of a joined row is the longest asked for and never shrinks.
3. States: `scheduled`, `recording`, `importing`, `done`, `failed`, `cancelled`. Failure reasons: `no_signal` (no part), `missed` (over before it could start), `disk_full`, `channel_gone`, `channel_unavailable`, `no_library`, `restricted`, `no_folder`.
4. A scheduled row whose planned start has come is opened; one the engine already runs is adopted. A `recording` row the engine does not list is opened again while its time lasts, else `importing` with parts or `failed` without. An `ended` snapshot: `shutdown` or `completed` with time left is forgotten and opened again, `disk_full` fails or imports with that reason, anything else imports. Nothing is opened before the holds have followed the engine once, and each pass puts a running recording's hold back on the engine's token. A channel disabled or left without an enabled source stops a running one (`channel_unavailable`) and leaves a scheduled one.
5. The engine's `DELETE` follows the committed state: any recording whose row is not active is stopped. One no row knows is stopped, logged, and its files stay. The directory goes only for `cancelled` and `done` rows.
6. Parts live in `<library default folder>/.fliks-recordings/<id>/`; the server creates it and scans skip it.
7. The end the engine was told follows the plan (`PATCH endsAtMs`); while `retrying`, the upstreams are sent again with fresh capacity vetoes. `atCapacity` is the host's count as it is: the engine decides whether a running feed takes another reader. A `PATCH` answering `recording_ended` with time left opens the next part.
8. **Planner** (`recording_plan`): running rows first (never cut for another), then start, then creation. Recordings of one channel count once. Padding yields before programme time; two channels following each other on a full source leave the release grace between them, taken from the first one's end padding, else from the second one's start. A row in conflict is not opened; the planner runs again when a recording ends.
9. **A recording takes the tuner from a viewer**: at its start, when no source of the channel has a free place and no stream of it is already fed (or the engine leaves it `retrying` with no connection while every upstream is at its limit, on two passes in a row when a running feed could serve it: it is stopped there and opened again), one connection no recording reads is taken, an idle one first, else the most recently opened. The recording's pending hold is inserted first. Every pipe of that connection is deleted with reason `recording`, the release grace passes, then the recording opens. This runs beside the pass so it delays no other start, and no second take picks a pipe already being ended. Each pass closes the holds of the recordings the engine does not list as running.
10. **Guide changes** (after a guide sync, a guide source removal, a channel guide, shift, merge or removal): an active row follows its programme, exact start and title first, then the nearest start within 3 h with the same episode identity, else the same title, never one another row holds; two programmes that both carry an identity match only when equal. All rows move at once, so two may swap. A recording on air follows only a programme overlapping it, and takes only its times. The same episode identity counts only for the same show. A row made only by rules is removed when the guide shows another programme in its slot; an empty or partial guide removes nothing; a row asked for by hand keeps its times.
11. **Show identity**: the series key is the part of a `dd_progid` before the dot, else the normalised title; the episode identity is season and episode, else the `dd_progid` episode, else the subtitle, else the start. A `dd_progid` with no episode part, or only zeros, names no episode.
12. **Rules** are expanded after a guide change and after a rule change, over 30 days, on the owner's visible channels (or one). An episode on disk in a library the owner opens is not recorded again, nor one scheduled or recording on a channel and a library the owner sees, importing or done in a library they see, or left by them; a failed airing is not retried for who asked it, a later one is recorded. `newOnly` also requires the guide's `isNew`. Target unset or closed to the owner: skipped.
13. **Requests**: who asked, by hand or through a rule. Leaving marks the request, so a rule never adds its owner back. The last requester leaving cancels the row and deletes the parts. Stop, padding, Retry and deleting a failed line need the sole requester or an administrator. A row nobody asks for and nobody left is removed while scheduled.
14. **Libraries**: settings `livetv_recording_series_library`, `livetv_recording_movie_library`, `livetv_recording_restricted_library`; a library counts when it has the media type and a default folder. A channel of a restricted group records only into the third. `libraryId` is stored at creation; `restricted` turns true as soon as the channel is and stays.
15. **Access**: `livetv.read`, a visible channel and access to the target library, checked when asking. A requester loses access only when gone or disabled, without `livetv.read`, or denied the group; a sweep runs with `revoke_lost_access` and when a user is disabled, deleted or changes role. Logout and lost library access stop nothing.
16. **Channels that go away**: a merge repoints rules and rows; two rows of one airing keep the recording one, else the target's, and cancel the other. A rule whose channel is deleted is disabled, never "any channel"; its recordings fail with `channel_gone`.
17. Deleting a user or a rule removes their requests on active rows; on finished rows they become a permanent keep.

## Import

18. The drive queues one `LiveTvRecordingImport` task for each `importing` row the engine no longer lists as running (it may still be writing the last part). Every step is safe to repeat.
19. The parts are probed and consecutive ones with the same streams grouped, once (`groups.json`); a part with neither picture nor sound, with a picture of no size, or of no byte, is dropped; one the probe could not read is tried again, and on the last try left behind: the others are imported and the row fails, keeping it. Each group becomes one `.mkv` (engine job `RecordingRemux`); an output already there is taken as is; when there is no room for it (`nospace`), or the engine still refuses it on the last try, its parts are imported as they are; any other failure keeps the parts and is tried again.
20. Each file is linked into the library, longest first; several are several versions of one title. A group's parts go only once its files are linked. The row keeps `mediaId` and the longest `mediaFileId`; it is `done`, and its directory removed, when no part is left unaccounted for. A retry finds a file an earlier attempt linked by its inode and registers that one. Retries spent: `failed`, files kept, Retry runs the import again. No part: `failed`, `no_signal`. A title with no folder of its own takes no file: `failed`, `no_folder` at once, files kept for Retry.
21. The library is the one stored when the recording was asked; a channel restricted meanwhile goes to the restricted library, unset: `failed`, `restricted`. A metadata provider that does not answer, with no hit from another, is tried again; on the last try the title goes in unmatched. The title is identified as a batch library import identifies it, created unmonitored (seasons too) and following no new season. A title another library holds takes the file when a requester reads that library; otherwise, and always for a restricted channel, an unmatched title is made in the target library. Quality from the probe, source `HDTV`; a name already taken gets a number.
22. Episode: the guide's season and episode when the series has it or is unmatched; else the one episode titled like the subtitle; else the one aired that day; else season = year, number `MMDDnn` (`nn` the first free from 01), titled after the subtitle or the date. A refresh keeps it because it holds a file.

## Retention and notices

23. A rule's `keepLast` and `deleteWatched` apply to recorded files only, after each import and in `MediaCleanup`. A file goes when every request for it comes from a rule that lets it go; one asked by hand or kept stays, and so does one with no request. Watched: finished by someone, left unfinished by no one. A cleanup exclusion keeps it. The episode is unmonitored before the delete. Every file of a recording is let go with it, and a file already gone counts for nothing; one an import later overwrote is no longer the recording's. Clearing a finished line only hides it: a hand request becomes a keep, a rule's still counts for that rule. Who left before the import counts for nothing.
24. `livetv.recording_completed` and `livetv.recording_failed` go to the notification connections. A viewer whose connection is taken gets `livetv.session.ended {sessionId, reason: "recording"}`.

## Settings keys

| Key | Default |
|---|---|
| `livetv_recording_series_library`, `_movie_library`, `_restricted_library` | unset |
| `livetv_recording_pad_before`, `livetv_recording_pad_after` | 2, 5 (minutes) |

## Vectors

`livetv/recordings/tests.rs` against a fake engine, and the unit tests of the two domain modules.
