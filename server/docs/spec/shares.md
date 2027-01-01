# Spec: shares

Scope: a user shares titles with members or through a public link; the recipient watches, listens or reads them, read only. Share access is its own kind of caller: never a user, never a wider library visibility.

## Data

1. `shares` (`ownerId`, `name` 1..120 or null, `message` at most 500, `token` unique, `passwordHash`, `stamp`, `expiresAt`, `maxViewers` 1..20 default 2, `opens`, `lastOpenedAt`, `createdAt`). A link share has a `token` (`images::paths::new_token`, stored in clear so the owner can copy it again); a member share has none and no password.
2. `share_targets` (`shareId`, `mediaId`, `groupId`, `itemId`): at most one of `groupId` and `itemId`; `(groupId, mediaId)` and `(itemId, mediaId)` are composite foreign keys, so a target never names another media's group or item. A book merge moves the targets with the items; a whole-media target follows the surviving work.
3. `share_members` (`shareId`, `userId`, `dismissedAt`).
4. Everything cascades from its share, its user and its media. A new password or link changes `stamp`.

## What a share contains

5. SQL `share_covers(share, item)` is the one definition: a target of the item's media with no `groupId` and no `itemId` (the whole title), with the item's `groupId` (a season, episodes added later included), or with the item itself (an episode, a track, an edition, an issue). A whole book covers its ebook and its audiobook.
6. A file is covered when a covered item holds it as a part (`item_parts`). A file of a shared media that no item plays is not covered, and neither is a file a track only borrows from another album (`music.md` rule 52).
7. A subtitle is covered when it is bound to a covered file, or has no file and a target covers the whole media.

## Whether a share is open

8. `access::share::load(share, stamp, member)` is the only place that decides it, at every request. All of these must hold, read live:
   - the share exists, `stamp` is current, `expiresAt` is absent or in the future;
   - the owner is enabled, may read media, and may still share this way (`sharePublic` for a link, `shareMembers` for a member share);
   - a link share is opened without a member, a member share by a member of it;
   - for a member share: the member is enabled, may read media, their session is live, and neither side has `shareDisabled`;
   - at least one target is on a media the owner can see (library and age limit) and the member's own age limit allows.
9. An item is granted only when it is covered, the owner can see its media, and the member's age limit admits it. The member's libraries do not count.

## Tokens

10. HS256, the server's secret: `{share, stamp, guest, member?, sid?, mf?, scope?: 'stream'|'cast', exp}`, no `sub`, so every route that takes a user refuses it. `member` and `sid` (the member's session) come together. `guest` is 32 random hex characters, new at each open.
11. Life: 12 h, 4 h for a Cast token, never past the share's `expiresAt`.
12. A share token is read from `Authorization: Bearer`, or from `?token=` when it is bound to a file (`mf`). A cookie never carries one.
13. On a route that accepts a share, a request with a share token is decided by it alone: invalid, expired or ended is 401, never a fallback to the account cookie. Without one, the account order of `auth.md` runs unchanged. A token too damaged to read as a share token counts as none.
14. A file-bound token is accepted only by the routes that check the file; every other route answers 401.

## Rights

15. `shareMembers` and `sharePublic` are access-policy flags (`roles.md` rules 17-21): the user's own value, else the role's, else no. Admins (`isAdmin` or `manage:all`) always have both. A role stores yes or no; a user yes, no or `null` ("as the role"). They are part of `limits`, `effectiveLimits`, `inheritedLimits` and their sources.
16. The signed-in user's payload (`SafeUser`) carries `canShareMembers` and `canSharePublic`.
17. Taking a right away closes the user's shares of that kind at once; giving it back reopens them.
18. `shares.manage` (role permission) lets its holder list and delete everyone's shares, not edit them.
19. Settings: `shares.link_password_required` (`true`/`false`, default `false`), `shares.link_max_days` (1..3650, empty for none), written by an admin only. Checked when a link is created; an edit checks what it sends (a `password`, an `expiresAt`) and a new link the expiry.

## Types

```ts
type Target = { mediaId: number; groupId?: number; itemId?: number };   // at most one of groupId, itemId
type UserRef = { id: number; username: string; avatar: string | null };

interface Share {
  id: number;
  kind: 'link' | 'members';
  name: string; // the typed one, else the first title this viewer sees; '' when none is left
  message: string | null;
  targets: (Target & { title: string; subtitle: string | null; posterUrl: string | null; type: MediaType; available: boolean })[];
  members: UserRef[];               // [] for a link
  url: string | null;               // link only, owner only: <public base>/share#<token>
  hasPassword: boolean;
  expiresAt: string | null;
  maxViewers: number;
  opens: number;
  lastOpenedAt: string | null;
  createdAt: string;
  state: 'active' | 'expired' | 'suspended';   // suspended: right, account, every title or every member lost
  owner?: UserRef;                  // only with ?all=true
}
```

JSON in camelCase, dates ISO 8601 in UTC, the `expiresAt` of a token in epoch milliseconds.

## Managing shares (session)

| Route | Request | Answer | Errors |
|---|---|---|---|
| `GET /api/shares` | `?all=true` needs `shares.manage` | `{ items: Share[], options: { linkPasswordRequired, linkMaxDays: number \| null, linkBaseUrl, linkBaseLocal } }` | 403 |
| `POST /api/shares` | `{ kind, name?, message?, targets: Target[] (1..200), memberIds? (1..50), password? (8 characters to 72 bytes), expiresAt?, maxViewers? }` | 201 `Share` | 400 (`share_nothing_to_play` `{ targets }`, the ones a share cannot play), 403 `share_not_allowed`, 404 title or user not found |
| `PATCH /api/shares/{id}` | any of `name, message, targets, memberIds, password` (null removes), `expiresAt, maxViewers` | `Share` | 400, 403, 404 |
| `POST /api/shares/{id}/renew-link` | none | `Share` with a new `url` | 404 |
| `DELETE /api/shares/{id}` | owner or `shares.manage` | 204 | 404 |

20. Unknown fields are refused. `password` is for links, `memberIds` for members. Someone else's share is 404. `url` is null under `?all=true`. An API key is refused (403). A `name` is stored only when sent; else the answer takes the first title that viewer sees. An edit checks only the members and targets it adds, keeps the targets in the order sent, and takes `name: null` to go back to no name. A user owns 200 shares at most (400 `share.too_many` `{ max }`).
21. A user shares only what they can see. The right is checked at creation and edit. An ebook the reader cannot open (MOBI, AZW3) and podcasts cannot be shared: a target with nothing a share can play is `share_nothing_to_play`. A listed target is `available` while the owner sees it and it has something to play.
22. The reach of a member share is that of `GET /api/social/connectable`.

`shares.manage` reads the titles and members of every share, including libraries and ages closed to the reader; `message` and `url` are null under `?all=true`. Turning sharing off closes shares without deleting them (follows and recommendations are deleted): they come back with it.

## Members (session)

| Route | Answer | Errors |
|---|---|---|
| `GET /api/shares/received` | `{ id, name, message, from: UserRef, createdAt, expiresAt, targets: (Target & { title, subtitle, posterUrl, type, inLibrary, liked })[] }[]` | |
| `POST /api/shares/{id}/open` | as `POST /api/share/open` | 404 |
| `POST /api/shares/{id}/dismiss` | 204 | 404 |

23. A viewer sees a target under the owner's view, their own age limit and something to play: `received`, `open`, the notice and the name of an unnamed share all follow that. Only shares open to the member now are received, with the targets they may see; one with none is left out. `inLibrary`: the member can already see the title, so the client opens its normal page. `liked`: the member likes that title, season or episode.

## Opening and content

| Route | Caller | Request | Answer | Errors |
|---|---|---|---|---|
| `POST /api/share/open` | anyone | `{ token, password? }` | `{ token, expiresAt, share: { name, message, expiresAt, from? }, features }` | 404, 401 `share_password_required` / `share_password_wrong`, 429 with `Retry-After` |
| `GET /api/share/content` | share | | `{ share, titles: Title[] }` | 401 |
| `GET /api/share/content?mediaId=` | share | | `{ share, titles: [Title] }`, complete | 401, 404 |
| `POST /api/share/stream-token` | share | `{ mediaFileId }` | 201 `{ streamToken, expiresAt }` | 401, 404 |
| `POST /api/share/cast-info` | share | `{ mediaFileId }` | 201 `{ token, streamBaseUrl }` | 401, 404 |
| `PUT /api/share/sessions/{sid}/beat` | share | `{ positionSeconds?, state?: 'playing'\|'paused'\|'buffering' }` | `{ sessionLost?: true }` | 401, 403 not your session |

24. `open`: an unknown, expired, suspended or deleted link gives the same 404 body, without bcrypt. Unknown and closed links count per client network (60 per 15 minutes), then 429.
25. A link with a password: no password is 401 `share_password_required`; a wrong one, or one over 72 bytes, is 401 `share_password_wrong`. Attempts are counted before bcrypt runs: 5 per network and share, 50 per share across networks, per 15 minutes; a success gives them back. So anyone holding a link can lock its password for a while (accepted): a new link is the way out.
26. A success counts in `opens` and `lastOpenedAt`. `features` is the signed-in user's list (what the engine can do), so a signed-out player knows it too. `from` is set for a member share only: a link visitor never sees who shared.
27. `content` has its own response, never the media detail body.

```ts
interface Title {                   // names follow the client's Media
  id: number; type: MediaType; title: string; year: number | null; overview: string | null; runtime: number | null;
  posterUrl: string | null; fanartUrl: string | null; logoUrl: string | null;
  artist?: string; authors?: string[];
  metadata?: { originalLanguage: string | null };   // with mediaId only
  seasons?: { id; seasonNumber; posterUrl; overview; episodes: { id; episodeNumber; endEpisodeNumber; title; overview; airDate; runtime; stillUrl; hasFile }[] }[];
  tracks?: { itemId; discNumber; trackNumber; title; artist; durationSeconds; coverUrl; mediaFileId }[];
  editions?: { itemId; family: 'text' | 'audio'; format; language; narrators: string[]; coverUrl; durationSeconds; pageCount; fileIds: number[] }[]; // text: latest version first
  issues?: { itemId; mediaFileId; format; number; title; coverUrl; pageCount }[];
  files?: { id; episodeId: number | null; quality: string; streamInfo: { video; audio; subtitles; formatBitRate; durationSeconds; chapters };
            subtitles: { id; language; forced; hearingImpaired; codec; streamIndex; external: boolean; burnIn }[] }[];
}
```

28. Without `mediaId`, a title carries its own fields only: no `metadata`, `seasons`, `tracks`, `editions`, `issues` or `files`. `external` is true for a sidecar subtitle, which has no `streamIndex`; its path is never sent.
29. Only what the share grants is listed (rules 5-9): a season shared alone shows that season. Episodes without a file are listed with `hasFile: false`; tracks, editions and issues without one are left out, and so are text editions the reader cannot open. An orphaned track is covered but not listed.
30. Never in it: paths, folder names, library, sizes, provider ids, acquisition, monitoring, progress, likes, users' ratings, `streamInfo.error`. Artwork URLs are keyed (`images.md`); a saved one outlives the share.

## Existing routes that also accept a share

31. `POST /api/stream/{mediaFileId}/playback-info`, `POST /api/items/{itemId}/playback-info`, `GET /api/stream/{id}/keyframes`, `GET /api/stream/{id}/timeline`, `DELETE /api/stream/sessions/{sessionId}`, `GET /api/items/{itemId}/lyrics`, `GET /api/books/{itemId}/pub/{*path}`, `GET /api/comics/{itemId}/pages` and `/pages/{n}`. Same bodies and answers, except for a share:
    - `startAtSeconds` is the `startAt` sent, else 0; no `preRoll`, no `edl`; the latest version is used;
    - `download=1` is 403, anything not covered 404, an ended share 401;
    - lyrics carry no `sourceLabel` and no `sourceRef`, and a `source` of `provider:<name>` reads `provider`;
    - 409 `share_at_capacity` `{ limit }` and `share_stopped` at open.
32. Every other route answers 401 to a share token. Nothing of the account is written or read: no history, progress, likes, requests, downloads, subtitle search, watch party, remote control, karaoke, bookmarks or highlights.

## Playback

33. Session owner: `share-<id>-<guest>`. Presence and every stop or beat compare the owner key; an unknown owner is refused, and one the engine cannot be read for is 503. The admin streams list shows a guest with `userId: null` and the share's name as `username`.
34. The owner's quality limits apply. `maxViewers` counts the guests with a live session, under one lock per share; a guest holds at most 3 sessions (a fourth open ends the oldest) and plays on one device. Guests do not use up the owner's own streams. Reading opens no session. Not counted: a raw file or audio part read with a stream token, which opens no session either.
35. An admin stop ends the guest's sessions and marks the guest stopped: the next open answers 409 `share_stopped` and the engine refuses the guest. Stop is the only admin command a guest takes. Deleting a share, a new link or password, an earlier expiry, a removed target or member revoke the live sessions. A request already started is not cut, and a stopped guest can open the link again: renew or delete it to keep them out.
36. `engine/resolve`: purposes `stream`, `sprite`, `subtitle` only, a file-bound token whose `mf` is the media id, never from a cookie, `ownerId` = the owner key, `ttlS: min(30, time left)` (a denial too), no download rates; `probe`, `download` and live are refused.

## Events

37. SSE `social.share_received` `{ userId, username, avatar, shareId, title }` to each newly added member; push category `social`, kind `share_received`, opening `/share/with-me/<shareId>`. `title` is the first shared title that member can see; a member who can see none gets nothing. Narrowing or ending a share (delete, new link, new password, shorter expiry, removed target or member) revokes its live sessions.
