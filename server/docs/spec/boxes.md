# Spec: boxes (Fliks TV boxes: state, reports, the administrators' page)

A box is a session whose client (`X-Fliks-Client`) is `fliks-tv/<version>`. It signs in only by pairing (`auth.md` rules 57b to 57d). Sessions of one box (several accounts) share `sessions."deviceId"`; a session paired before that column exists stands alone.

## Routes

| Route | Auth | Request | Response | Errors |
|---|---|---|---|---|
| `PUT /api/devices/boxes/health` | `SessionAuthed`, a box session, for itself only | `Health` (rule 1) | 204 | 400; 403 not a box |
| `POST /api/devices/reports` | same | `{text: string}` | 201 | 400; 403 not a box; 429 `Too many reports, try again later` |
| `GET /api/devices/boxes` | administrator (`isAdmin` or `manage:all`) | none | 200 `Box[]` | 401; 403 |

## Rules

1. `Health`: every field optional; a field the server does not know is ignored and not kept (a newer box, older server), a known field out of range is 400. `update`: `ok|available|returned`; `updateReason`: at most 200 characters, a short code (`app`, `storage`, `network`, `source`, `server`) that the web translates, anything else shown as a neutral sentence; `power`: `true` = weak power supply seen; `card`: `ok|worn|readonly`; `diskFull`: bool; `remoteBattery`: 0 to 100. The last one replaces the previous one (`sessions."boxHealth"`) and refreshes `lastSeenAt`.
2. Report: `text` 1 to 65536 bytes, no NUL. One per session per 60 s. The last 5 per session are kept (`box_reports`): the device id is the sender's to choose, so no account can push out another's. The text is untrusted and shown as plain text.
3. `Box = {id: string, name: string|null, account: string, clientVersion: string, lastSeenAt: ISO, health: Health|null, reports: [{createdAt: ISO, account: string, text: string}]}`: live sessions of enabled accounts, one entry per box, most recently seen first; `account` is the one whose state is shown, else the most recently seen. Nothing about what is played.
4. Reports and state hang on the sessions: a revoked session or a removed account takes its box off the page, and its reports go with the session row.
