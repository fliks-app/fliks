# Spec: e-mail devices and "Send to…"

Scope: mailing the file of a book edition to an e-reader (Kindle, PocketBook or any address): the admin's mail account (SMTP or Gmail), the per-user devices, the send and its limits (`books-audiobooks` plan 3.9, item 2). Mail goes through `lettre`; the engine is not involved. Reading files follows `engine-glue.md` rule 41 and `libraries.md` rules 30-36.

## SMTP settings

Plain `app_settings` keys written through `PUT /api/settings` (`settings.md`), admin only (`manage:all`, a `settings.access` role is 403): whoever holds the mail server reads the password reset links. Used for books and for password resets (`auth.md` rule 103).

1. Keys: `smtp_host`, `smtp_port` (default by security: starttls 587, tls 465, none 25), `smtp_security` (`starttls` default, `tls` implicit TLS, `none`), `smtp_username`, `smtp_password` (secret: `settings.md` rule 16, listed in `secretsSet`, never returned), `smtp_from` (an address, optionally with a name), `smtp_max_attachment_mb` (1 to 50, default 50: Amazon's own limit, a mail holds 3-4 times the file in memory, so one is built at a time).
2. Mail is enabled once `smtp_host` and a parsable `smtp_from` are set, or a Gmail account is connected (rule 16); until then `GET /api/email-devices` answers `enabled: false` and a send is `400 send_to_device.error_not_configured`.
3. A write that cannot hold is `400`: a port outside 1-65535, a security outside the three values, a sender or host that is not an address or contains a control character, a size outside 1-50. A blank value unsets the key.
4. TLS: `starttls` requires the upgrade (a server that does not offer it is an error, never a plain fallback), `tls` connects encrypted, and both verify the certificate against the bundled Mozilla roots. `none` is plain text and refuses a username: credentials never travel in clear. Connect times out after 30 s and a whole mail after 60 s plus 1 s per 256 KiB (`send_to_device` job `timeout`). The `EHLO` name is the domain of `smtp_from`. A host the admin names is accepted as given (admin only, like notification endpoints).

## Gmail account

16. One sender: a connected Gmail account when there is one, else SMTP, whose settings stay. Every mail (books, resets, test) goes through `email::sender`. An account Google refused (rule 20) does not fall back to SMTP: mail is then off. The four account routes need `manage:all` and a session credential.
17. Storage: `mail_account_address`, and `mail_account_token`, the refresh token sealed with a key derived from the JWT secret (secret: `settings.md` rule 17). Both are protected keys. An address without a readable token is `disconnected`. The access token stays in memory.
18. Google app: `FLIKS_GOOGLE_CLIENT_ID` and `FLIKS_GOOGLE_CLIENT_SECRET`, read at compile time. A build without them answers `googleAvailable: false` and `connect` is 409.
19. Sign-in: `connect` takes the web origin of the admin's page (`http` or `https`, exactly as a browser writes it, else 400) and answers Google's URL: scopes `openid email gmail.send`, PKCE S256, `redirect_uri` `https://fliks.media/oauth/google`, and a `state` (base64url JSON `{ id, origin }`). That static page shows the origin, then hands `{ state, code }` to it with `postMessage`; opened without an opener it shows the code to paste. `finish` takes them once, within 10 minutes, from the admin who started, whose newer sign-in cancels the older one: else `400 settings.email.google_expired`. A refused code is `400 settings.email.google_failed`. Google lets the admin leave the send box unticked and still answers a token: `400 settings.email.google_scope`. Nothing is stored before these checks.
20. Sending: the message of rule 14 as is to the Gmail API (`From`: the server's name and the connected address), 18 MB per attachment, same time budget as rule 4. The access token is refreshed when it expires or once when the API answers 401; one lock covers refreshes and account changes, so two mails share a refresh. A replaced refresh token is stored before the mail leaves. `invalid_grant`, or `unauthorized_client` (a token of another build's Google app), deletes the stored token: the account is `disconnected` (health check `mail_disconnected`, `system.md` rule 45). Any other failure keeps it. Codes as in rule 12: `rejected`, `connection`, `timeout`, `not_configured`.
21. The daily prune refreshes the token once: Google ends a sign-in left unused for 6 months.
22. `DELETE` forgets both keys, then revokes the token at Google (best effort), and mail goes back to SMTP.

## Devices

4a. Permission: creating or updating a device and sending need the role permission `books.email` (`Create EmailDevice`; admins and `manage:all` hold it, a migration grants it only to roles that hold every core permission). A send also needs `read:media`. Listing and deleting are open to the owner, so a role that lost it can still clean up; `GET /api/email-devices` carries `canSend`. Kind `other` (any address) also needs `manage Settings`, checked on creation, update and every send, else `403 email_devices.error_kind_forbidden`.
4b. The address domain must fit the kind, case-insensitively: `kindle` is `kindle.com` or `free.kindle.com`, `pocketbook` is `pbsync.com`; else `400 email_devices.error_domain`. Without this a role could mail any address.

5. `email_devices("id", "userId" -> users ON DELETE CASCADE, name, kind, address, formats text[], "createdAt", "updatedAt")`, `UNIQUE("userId", name)`. `kind` is `kindle | pocketbook | other`. `formats` is a non-empty set of distinct values among `epub pdf mobi azw3 fb2 cbz`: what the device accepts. Absent on creation it defaults to `epub, pdf`.
6. A user holds at most 10 devices (`400 email_devices.error_too_many`, serialised on the user row). A name is unique per user (`409 email_devices.error_name_taken`, also under a race).
7. `address` is one bare address (`Name <a@b>`, a space or a control character is `400`), at most 254 characters, stored as parsed. Every row is the caller's own: another user's id is `404 email_devices.error_unknown`. Session credentials only: a scoped token is `403 session_token_required`.

| Method path | Request | Response | Errors |
|---|---|---|---|
| `GET /api/email-devices` | none | `{ enabled, canSend, maxBytes \| null, devices: EmailDevice[] }`, oldest first | 401, 403 |
| `POST /api/email-devices` | `{ name (1..80), kind, address, formats? }` | 201 `EmailDevice` | 400, 409 |
| `PUT /api/email-devices/:id` | same, whole replacement | 200 `EmailDevice` | 400, 404, 409 |
| `DELETE /api/email-devices/:id` | none | 204 | 404 |
| `POST /api/email-devices/:id/send` | `{ fileId }` | 202 `BookSend` | 400, 404, 413, 429 |
| `GET /api/book-sends` | none | the caller's 20 latest `BookSend`, newest first | 401, 403 |
| `POST /api/email/test` | `{ to }` (admin) | 200 `{ ok, message }` | 400, 403 |
| `GET /api/email/account` | none (admin) | 200 `{ googleAvailable, address \| null, disconnected }` | 403 |
| `POST /api/email/account/connect` | `{ origin }` (admin) | 200 `{ url, state }` | 400, 403, 409 |
| `POST /api/email/account/finish` | `{ state, code }` (admin) | 200 as `GET` | 400, 403 |
| `DELETE /api/email/account` | none (admin) | 204 | 403 |

`EmailDevice { id, name, kind, address, formats, createdAt }`. `BookSend { id, deviceName, fileName, bytes, status, error \| null, createdAt, updatedAt }`.

## Send

8. The file is read as a download is: `resolve_file` with the caller, so a file outside the caller's libraries, or linked by an edition they cannot read, is `404 MediaFile #<id> not found`.
9. The extension must be one of the device's `formats`, else `400 send_to_device.error_format`. A file larger than `smtp_max_attachment_mb` (18 MB with a Gmail account) is `413 send_to_device.error_too_big`, before anything is queued; the attachment is the file as stored (an EPUB is sent unchanged, nothing is converted).
10. Limits per user, checked under the user row lock (the device is read under it too): 20 sends per hour and 3 unfinished ones (a send whose task is active), else `429 send_to_device.error_rate_limited`. A send is a `BookSend` task (`tasks.md`): lane `email` with one slot, so one mail is built at a time, dedupe `send:<sendId>`, band `user`, origin `manual` with the user, exempt under the global pause, restart `fail`.
11. `book_sends("id", "userId" -> users CASCADE, "deviceId" -> email_devices SET NULL, "deviceName", "fileId" -> media_files SET NULL, "fileName", bytes, status, error, "createdAt", "updatedAt")` is the audit and the status of the asynchronous job. The row is the send log: its stored `status` is only ever `sent` or `failed`, written by the task; a read reports `queued` or `sending` from the active `BookSend` task (queued or paused, running) and `failed` with `interrupted` when an unfinished row has no active task. The device address is not copied (the task reads it from the device). Each queued send is logged (`user`, `device`, `file`, `send`).
12. The job rereads the settings, reads at most the limit plus one byte of the file, encodes it off the async workers and mails it. `error` is a code, never a server answer or host: `rejected` (the SMTP server refused or deferred), `connection` (no connection or TLS), `timeout` (the budget of rule 4 ran out), `not_configured`, `file_unreadable`, `too_big`, `internal`. The detail is logged. A restart fails the task of a running send and the row reads `failed` with `interrupted` (the mail may have left); there is no boot sweep.
13. `POST /api/email/test` mails a fixed message to `to`; unlike a user's send, a failure answers `{ ok: false, message }` with the server's own error text (control characters removed, 300 characters at most). `200` both ways.
14. Headers: the mail has one `From` (`smtp_from`) and one `To` (the device address, parsed). The subject and the attachment name come from the file's relative path: directories, quotes and backslashes removed, control characters turned into spaces, 150 characters at most (the stem is cut, a short extension kept), so a name can never open a header line.
15. No notification event is emitted: the notification vocabulary is fixed (`notifications.md` rule 2) and a send is answered to its own user through `GET /api/book-sends`.
