# Spec: library watch (watched library folders)

Origin: fliks#3250. Scope: the per-library option that imports the files of the library's kinds (video, books, comics, music, podcasts) copied into a library folder by anything other than Fliks, and drops the rows of files that are gone, without a user action: the four `libraries` columns, the two detectors and the filesystem decision, the settle and completeness rules, bursts, removals and moves, the `WatchSync` root, the actor, restart and lifecycle, and the two `/api/libraries/{id}/watch` routes. Not here: the task model (`tasks.md`), the orphan listing and the in-place link (`ingest.md` rules 52, 60-66), the library routes and folders (`libraries.md`), the client section and its labels (client only). Auth, CASL and error-body rules are in `auth.md`; library ACL = `libraries.md` rule 40.

Rules marked "proposed" are open decisions with a working answer that applies until the owner confirms: the actor (rule 7), keeping an unmatched media (rule 28), the mass-removal thresholds (rule 37), the history retention (rule 46) and the timing constants of the Jobs/timers table.

## Routes

2 routes in the libraries router, both `Manage Library` on the library (`libraries.md` rule 1), no stream-allowed token; 401 without a credential, 403 without the policy.

| Method path | Auth | Request | Response | Errors | Side effects |
|---|---|---|---|---|---|
| `GET /api/libraries/:id/watch` | `Manage Library` | path `id` integer | 200 `{mode, userId, folders}` (rule 47) | 400 (`ParseIntPipe`); 403; 404 `Library #<id> not found` (also outside the caller's ACL, `libraries.md` rule 40) | none |
| `POST /api/libraries/:id/watch/confirm` | `Manage Library` | path `id`; no body | 200 `{confirmed: int}` (rule 48) | 400; 403; 404 as above | releases the removals held in `attention` (rule 37) |

## Rules

### A. The option

1. `libraries."watchMode"` is `text NOT NULL DEFAULT 'off'` with a `CHECK` in `off`, `auto`, `notifications`, `polling`. `off` runs no watcher. `auto` picks the detector from the filesystem (rule 15). `notifications` and `polling` force the detector; a forced `notifications` on a filesystem `auto` would poll is accepted (the watcher still falls back on an error, rule 17).
2. `libraries."watchPollSeconds"` is `int NOT NULL DEFAULT 300` with a `CHECK` of at least 60: the wait between two polling walks (rule 10). `libraries."watchSettleSeconds"` is `int NOT NULL DEFAULT 60` with a `CHECK` between 10 and 3600: the stability delay of rule 20. Both are stored whatever the mode.
3. `libraries."watchUserId"` is `int NULL REFERENCES users(id) ON DELETE SET NULL`: the user a watch import runs as (rule 7). Clients read it and never write it.
4. The watch reads the files of every kind the library takes (`ingest.md` rule 62: video for movies and series, book, comic and audio files for the other kinds), through the one predicate that rule names; `watchMode` is accepted on every library. A name that is not valid UTF-8 cannot travel in a task payload or a row: such a file is skipped and logged, and is not imported. Imports link the file where it is: nothing is moved, copied or renamed on disk, and a read-only mount is watched like any other.
5. A watcher exists per library with `watchMode <> 'off'` and watches every folder of the library (`libraries.md` rule 42). A folder is one unit of detection, status and burst.
6. Starting a watcher on a folder walks it once. Files that are not linked yet are new files (rule 18), so switching the watch on imports what is already unlinked in the folder. The orphan count the client shows beforehand is the orphan scan of the folder (`ingest.md` rule 60).
7. Actor. Switching `watchMode` from `off` to another value, on `POST` or `PATCH`, sets `watchUserId` to the caller, who holds `Manage Library` on that library. Changing between the three active values keeps it; switching to `off` leaves it as is. Every `Import` child of the watch runs as that user, with that user's rights, as the orphan batch does for its caller (`ingest.md` rule 73).
8. Proposed (owner to confirm: the user who switched it on, or a server-internal actor with every right). A `watchUserId` that is `NULL` (the user was deleted) or that no longer holds `Manage Library` on the library puts every folder of the library in `attention` and stops flushing until a manager switches the watch off and on again; detection continues.

### B. Detectors

9. Snapshot. Per folder the watcher keeps in memory a map `relative path -> (size, mtime, dev, ino)` of the files of the library's kinds, built by the walk of rules 11 and 12. The path is the identity: the same path with the same size and mtime is the same file whatever its inode. Nothing of it is persisted; the database rows and a fresh walk rebuild it (rule 40).
10. Polling detector: it walks the whole folder, then waits `watchPollSeconds` counted from the end of the walk, and at least 10 times the duration of the last walk (slow SMB or rclone listings do not queue walks).
11. Notification detector: it watches every directory the walk read, a folder that holds no such file yet included (a file finished by a rename in a new folder is seen), one non-recursive watch per directory, and a change of any entry triggers a walk of the whole folder after a 2 second pause for further events, spaced by rule 10. A dropped watch or a watch that cannot be set makes the folder poll, with the reason. A new directory is watched once a walk has listed it, so a file created before its watch exists is still seen. It also runs the full walk every 6 hours (the safety net for the races and drops of the platform APIs; the poll interval does not apply to it). Paths reported by the platform are mapped against the canonicalised folder root.
12. Walk rules, for both detectors. Each directory is listed, then every file of the library's kinds is stat-ed by path (`stat` on the path, never the metadata of the directory entry, which is stale on Windows while the file is open). Entries are the ones the orphan listing collects (`ingest.md` rule 62: depth, bonus folders, samples, hidden entries). The walk marks itself incomplete on any directory or entry error and never treats an error as "no file". A video entry (a book, comic or audio file is never read through a link) that is a symlink with a missing target is reported as dangling and is not a file of the snapshot. The walk runs off the async runtime with a 30 s limit per stat: a stat that exceeds it makes the walk incomplete and the folder `unavailable` (rule 34).
13. The root of a folder is stat-ed every poll interval, and every 6 hours in notification mode. When its `st_dev` or its filesystem type changed (late mount, automount), the folder's detector is chosen again (rule 15) and the snapshot rebuilt without producing removals.
14. Statuses, in memory, per folder: `notifications`, `polling`, `unavailable` or `attention`, with a `reason`, the duration of the last walk and the number of pending items (rule 24). They are lost at restart and rebuilt by the first walk.
15. `auto` decision. The filesystem type is read at the folder root with `statfs` (Linux `f_type`, macOS `f_fstypename`, Windows `GetVolumeInformationW` on a fixed volume). Notifications are chosen only for an allowlisted local filesystem: Linux ext2, ext3, ext4, xfs, btrfs, zfs, f2fs, bcachefs, tmpfs; macOS apfs, hfs; Windows NTFS, ReFS on a fixed drive. Everything else polls. A directory under the folder on another `st_dev` (nested mount, junction, volume mount point) gets its own check, and one non-allowlisted subtree makes the whole folder poll.

    | Filesystem or mount | Detector | New file | Move | Removal |
    |---|---|---|---|---|
    | ext4, xfs, btrfs, zfs, f2fs, bcachefs, tmpfs (bare, bind mount, host path, block volume) | notifications and 6 h walk | settle and completeness check | id, size and mtime | two walks and grace |
    | overlayfs, Linux exFAT, FAT, ntfs3, ntfs-3g | polling | yes | unique candidate | yes |
    | NFS, CephFS | polling (directory cache up to 60 s) | the completeness check covers attribute caching | unique candidate | yes; ESTALE gives an incomplete walk; a hung mount is `unavailable` |
    | SMB/CIFS | polling | the completeness check covers preallocation | unique candidate, case-only renames included | yes; a reconnect is `unavailable` |
    | mergerfs, Unraid `shfs` | polling | yes | unique candidate | yes; a dropped branch is `unavailable` |
    | rclone, sshfs, symlink libraries | polling, floored by the walk time | yes | unique candidate | dangling links are `unavailable` |
    | Docker Desktop mounts, WSL2 9p and drvfs | polling | yes | unique candidate | yes |
    | Windows NTFS, ReFS (fixed) | notifications and 6 h walk | yes, junctions checked apart | id, size and mtime | yes |
    | Windows exFAT, FAT, mapped drive, UNC, WinFsp | polling | yes | unique candidate | an unplugged drive is `unavailable` |
    | macOS APFS, HFS+ | notifications on the canonical root and 6 h walk | yes | id, size and mtime | yes |
    | macOS exFAT, SMB | polling | yes | unique candidate | yes |
    | late mount, automount, empty mount point | rebuilt when `st_dev` changes | after the mount | n/a | `unavailable`, never removals |

16. A filesystem whose type cannot be read polls.
17. Any watch error (no watch left, a watch dropped, a platform error) releases the watches taken and the folder polls, with `watch_failed` as its `reason` and the error as its `detail`; the notification detector is retried at the next root re-check (rule 13).

### C. A new, complete file

18. A candidate is a file of a kind the library takes that the orphan listing collects (`ingest.md` rule 62) that no `media_files` row of the library links, comparing normalised paths (rule 44). Hidden entries never count, so Fliks's own temporaries, AppleDouble files and system folders are not candidates. A name that has no extension of the library's kinds (`.part`, `.!qB`, rsync temporaries) is not a candidate until it is renamed to one.
19. A file whose path is linked, but whose size or mtime differs from the snapshot taken when it was linked or last seen, is a changed file: it becomes a `Rescan` child of its media (rule 29), never an `Import`.
20. Settle. A candidate is stable when its size and mtime are equal across two stats `watchSettleSeconds` apart; any change restarts the delay. Only stable files are pending for import.
21. Completeness. Before an `Import` child links a watch file, it proves the file whole, per format, and runs the sparse test of `ingest.md` rule 100 on every file, so preallocated Explorer copies, torrents without their temporary extension, stalled transfers and attribute-cached shares are not linked early. The check fails closed: a file that cannot be proven whole is not linked. Such a file ends its `Import` child `skipped` with the reason `incomplete` (`tasks.md` rule 10e); no row is created. The proof, an exhaustive choice on the file's format:

    | Format | Proof |
    |---|---|
    | video | probe with a video stream and a declared duration, then the engine `Scan` (`ingest.md` rule 21a): data ends no more than 5 seconds before the declared duration (the 5 % and 120 second tolerance of rule 21a is for imports from outside the library) |
    | audio (album, podcast, audiobook parts) | probe with an audio stream and a declared duration, then the engine `Scan` of the audio family (`end` and `breakSeconds` only), same 5 seconds; when the probe says the duration is an estimate (`durationEstimated`: ADTS aac, VBR mp3 without a Xing header) `end` is not compared to it, and the settle of rule 20 and the sparse test decide |
    | epub, cbz, kepub, a zip read as cbr | the central directory opens and lists its entries |
    | rar, 7z, tar comics | the archive lists its entries |
    | pdf | `%%EOF` in the last 1 KiB |
    | fb2 | `</FictionBook>` in the last 1 KiB |
    | mobi, azw3 | the PDB header: its record count is declared and the offset of the last record lies inside the file |

    A file that cannot be probed or read, whose scan fails or takes too long, or that is sparse is not whole. An import whose metadata providers do not answer ends `skipped` with the reason `provider_down` and is offered again like an incomplete file; it never fails for that. A title made of several files (an album, an audiobook) is held whole: while any of its pending files is still settling or `incomplete`, none of them is imported, so the title is identified on its full set; a file that stays `incomplete` past the last back-off step of rule 22 no longer holds the others, which are imported without it. Only an album or a book is held whole: a series, a podcast or a volume imports file by file. The child of a held title ends `done` with `linked` 0 and the list of files it held, which the watcher offers again with the unfinished one; a burst carries the files still settling (`waiting`), and a title with one of them is held the same way by the body of the root.
22. An `incomplete` file is flushed again by the watcher with a back-off of 1, 5, 15 and 60 minutes, then every 6 hours, while its size and mtime stay the same, six times; after that it waits for a change of either (which goes back to the settle of rule 20 with the back-off reset) or for a manual orphan import, and the skipped child stays in the history. The scan of the check waits five minutes plus one per GiB, at most an hour.
23. A file named by a watch import that failed, or ended `incomplete`, in the last 24 hours, with the same size and mtime, is not flushed again at boot (rule 40). A transient skip (providers down) is never held.

### D. Bursts and the `WatchSync` root

24. Pending, per folder: new stable files, confirmed removals (rule 33), moves (rule 35) and changed files. The folder flushes when it was quiet for `watchSettleSeconds`, or 10 minutes after its first pending item, whichever comes first (a folder that never goes quiet flushes every 10 minutes).
25. A flush inserts one root task `WatchSync` (`tasks.md` rule 10h) with the dedupe key `watch:<folderId>`. A queued root with that key is joined and the payloads are unioned (files, moves, `missing`, `goneFolders` and `changed` as sets). The key is released when the root's body reaches phase `children` (`tasks.md` rule 14a), so the next burst never waits for the sprites and enrich retries of the previous one; a flush that meets a root whose body is still running waits until it reaches `children`.
26. Payload: `{libraryId, folderId, path, files: [relativePath], moves: [{fileId, from, to}], missing: [mediaId], goneFolders: [mediaId], changed: [mediaId], waiting: [relativePath], boot?: true}`. `path` is the folder's path and `files` are relative to it; `waiting` lists the files of the burst still settling or in back-off, which are never imported and only hold their album or book.
27. Body, idempotent (`tasks.md` rule 4: it skips what already has a child and re-applies nothing): apply the moves (rule 35) under the per-media lock, each guarded by `WHERE "relativePath" = from`; scan the burst's files with the files the library links under the folder, with no walk of the folder (a walk would see a half-readable folder as an empty one; the stat of the burst's files that outlasts 30 seconds, a hung mount, fails the root), and import the groups of the listed files in place (rule 28); enqueue the `Rescan` children (rule 29); store the total in `result.counts.total`; set phase `children`.
28. Imports. One `Import` child per title group of the listed files, through the orphan import (`ingest.md` rules 72b, 83): `source` `library`, in place (no `transfer`, no `reorganize`), explicit `files`, run as `watchUserId`, with the origin of the root (rule 45). The key of a child is the one of a manual orphan import of the same title (`ingest.md` rule 64: by `folderName` for every kind but a movie when it is not empty, else by the first file), so a watch and a manual import of one title join and their files are unioned. A group that adds to a title the library already holds carries its `mediaId` (`ingest.md` rule 64) and the import links into that title with no search and no new media. The owner of the files an import joins is resolved again when it runs, under the media lock, so two bursts of one unanchored album that arrive while the first import waits make one album. Files already linked are dropped before the children are made. Proposed: a title the metadata search does not match is imported as an unmatched media (`ingest.md` rule 73), not as a failed child. The root's total is the number of titles, recounted when a child joined an import queued elsewhere (a join writes no row).
29. `Rescan` children (`tasks.md` rule 10b): one per media of `missing` (rows of files that are gone, rule 33), of `goneFolders` (with the input `folderGone` set to the watched folder's id, `ingest.md` rule 39), of `changed` (rule 19) and of every media that had a file moved inside its folder (rule 35, for its sidecars). They never link new files (`addNew` false, honoured by every kind, `tasks.md` rule 10b): new files enter through the imports of rule 28, settled and checked. A root of the sync is `done` when its body succeeded even if children failed (`tasks.md` rule 14).
30. Pause. Under the global pause the root is held (`tasks.md` rule 30; `WatchSync` is pausable and never exempt); the watcher keeps detecting and merges its next flushes into the queued root.
31. Stop. Stopping a root cancels its queued children (`tasks.md` rule 21). The files of a stopped root are not flushed again until the next boot or a manual orphan scan.

### E. Removals and moves

32. Removal candidates come from the database rows read at flush time, never from a memory of what the watcher saw, so a file Fliks itself deleted or renamed leaves no stale candidate.
33. A file is removed only when it is absent from two consecutive complete walks of the folder, the first at least 5 minutes (the grace) after it was first missing. A walk that is incomplete counts for nothing. A file that reappears in the grace, or is replaced by another file at the same path, is not a removal.
34. Unavailable, never removed: the folder root is unreadable; a walk that finds no file while the folder holds linked files; a path that exists by `lstat` but whose target cannot be read (rclone or debrid symlinks, a dropped union branch); a stat that exceeds 30 s (rule 12); a root whose `st_dev` changed (rule 13). An `unavailable` folder produces no removal, move or import and is walked again at the next interval. A directory below the root that holds no entry at all while rows are linked under it, and a nested mount point seen before that is none now (an unmounted or late share leaves an empty or plain directory), do not make the folder `unavailable`: the rows below them, and only those, wait for the share and are never removed, while the other titles go on; the status keeps its detector and carries the reason `empty` or `mount_lost` with `detail` naming the directories (at most three).
35. Moves. A file missing from its path and a new file with the same size and mtime are one move when they have the same `(dev, ino)` on an allowlisted filesystem, or when the new file is the only pending candidate with that size and mtime (SMB, FAT, FUSE, case-only renames). An inode that is reused by a new file with another size or mtime (delete then copy) is not a move. A media's folder is its `folderName` (any number of components), or, for a `folderName` of `''`, the directory of its file. Inside that folder a move renames the row: `relativePath` and the `filePath` of its sidecars in one transaction, then a `Rescan` child of the media rediscovers the sidecars (`ingest.md` rule 47). A title folder renamed as a whole (every row moves under one new prefix, the directories below it kept, the file names free to change) renames `media.folderName` and the rows of its files, unless the media has rows in another folder of the library or another media already has that folder name, in which case it is a removal plus an import. A loose title (`folderName` `''`) whose every row moves into one other directory follows it the same way, unless a file of another media already sits there. Any other move, including one to another title's folder, is a removal plus an import and keeps no row.
36. A removal that still waits for its second walk or its grace is not pending: a flush carries only confirmed removals.
37. Mass removal guard, proposed (thresholds 20 titles and 10 %): when one flush would remove more than 20 titles, or more than 10 % of the titles that have linked files in the folder, the folder goes to `attention` with the list of removals held and nothing is removed until a manager confirms (rule 48). New files still flush while a folder is in `attention`. A removal below the thresholds needs no confirmation (open: whether it should).
38. `folderGone`. A title folder that vanished while its parent listed completely is a removal of that media's rows through a `Rescan` with the input `folderGone` (`ingest.md` rule 39), which treats the missing media folder as empty. The input is the id of the watched library folder: it applies to the rows of that folder only, never to another folder of the same media, and only when the title folder is really absent (`ENOENT` of an `lstat`, not an unreadable or out-of-root path). It is set only by a removal that passed rules 33 to 37, never by a user route.

### F. Lifecycle, restart, cost

39. The watcher starts after the task system (`tasks.md` rule 32 ran) and is not started under `FLIKS_DISABLE_CRON=1` (`tasks.md` rule 33), whether at boot, after a restore or on a change of a library.
40. Restart. At start each watched folder is walked once. Unlinked stable files enter rule 20; linked files missing from the walk enter rule 33 with the guards of rules 34 and 37 against the database count, so a share that mounts after Fliks started is `unavailable` and does not empty the library. A walk that finds no file while rows are linked is `unavailable`: a folder emptied on purpose is not removed by the watcher (a manual rescan does it); a partial loss is a mass removal and waits for the confirmation of rule 37. The flush of a boot comparison carries `boot: true`. A queued or running `WatchSync` found at boot follows its restart rule (`tasks.md` rule 32: it resumes); a running in-place `Import` resumes and skips the files already linked, while an import that transfers files or calls a plugin fails (`tasks.md` rule 10e).
41. Changes of the library restart or stop the watcher: a `PATCH /api/libraries/:id` that changes any of the four fields, adds, moves or deletes a folder (`libraries.md` rules 50 to 52), or the delete of the library (`libraries.md` rule 18). A restore of a backup stops every watcher before the restore and starts them again on the restored rows (`tasks.md` rule 43). Tasks already enqueued keep their own life.
42. Cost. Notification mode costs one watch per directory and one full walk every 6 hours; polling costs one walk per interval, floored by rule 10.
43. A watcher never writes a file and never writes a database row itself: every change goes through a task (rules 25 to 29).
43a. Own outputs and sidecars. The m4b merge writes its output under a hidden `.fliks-merge-<edition>.m4b` name beside the final one and renames it when it registers it, so no listing, scan or watch ever sees a half-written merge. Sidecars (lyrics, covers, nfo, opf, subtitles) alone are not watched: they are read when their media file is imported, moved or changed, and by a manual rescan.

### G. Paths

44. The snapshot, the linked set and every comparison between a path of the disk and a path of the database use the NFC normalisation of the path (macOS decomposed names, ZFS `normalization`), so a boot never imports a linked file again under another normalisation. The database keeps the bytes the filesystem returned.

### H. Task origin

45. Origin `watch`, `originRef = {libraryId, folderId, path}` (`path` the folder's path), set on the `WatchSync` root and inherited by every descendant (`tasks.md` rule 5). The client label is not specified here.
46. Retention, proposed: a `watch` root is kept in the history like a `library` root, and a successful one is hidden by default (`tasks.md` rules 34 and 36).

### I. Routes

47. `GET /api/libraries/:id/watch` answers `{mode, userId, folders}`: `mode` is `watchMode`, `userId` is `watchUserId` (`int|null`), `folders` one entry per folder of the library in `position`, `id` order, empty while `mode` is `off`. A folder entry is `{folderId, path, detector, reason?, detail?, pending, lastWalkMs, attention?}`: `detector` is the status of rule 14; `reason` is a closed code, present when the folder polls for a stated cause, is `unavailable` or is in `attention` (`starting`, `unreadable`, `empty`, `timeout`, `dangling_links`, `mount_lost`, `mass_removal`, `no_actor`, `unsupported_filesystem`, `watch_failed`); `detail` is the text of a platform error or of the filesystem found, shown as secondary text; `pending` is the number of items of rule 24; `lastWalkMs` the duration of the last complete walk (`null` before the first); `attention` is present in `attention` as `{removals: [{mediaId, title}]}`, the titles held by rule 37.
48. `POST /api/libraries/:id/watch/confirm` releases every removal held in the `attention` of every folder of the library: they are flushed at once, and the answer is `{confirmed: n}`, `n` the number of folders released. A library that has no folder in `attention` is a no-op that answers 200 `{confirmed: 0}`; there is no 409. The confirmation releases exactly the titles listed in `attention` at the time of the call: titles that ripen later, or a later mass removal, are held again and ask again, and a confirmation never outlives the removals it covered. A folder in `attention` for the reason of rule 8 is not released by it.

## SQL

- Columns: `libraries."watchMode"`, `"watchPollSeconds"`, `"watchSettleSeconds"`, `"watchUserId"` (rules 1 to 3); `tasks."originKind"` accepts `watch` (`tasks.md` rule 5).
- Removal candidates (rule 32): `SELECT mf.id, mf."mediaId", mf."relativePath", mf.size FROM media_files mf WHERE mf."folderId" = $1`.
- Linked set (rule 18): the orphan query of `ingest.md` (Orphans), per folder.
- Move (rule 35): `UPDATE media_files SET "relativePath" = $to WHERE id = $1 AND "relativePath" = $from`, with the matching `UPDATE subtitle_files SET "filePath" = $to` on that file's sidecars, in one transaction.

## Events

none of its own. The tasks it creates emit `task.changed` (`tasks.md` Events); the imports emit what an orphan import emits (`ingest.md` Events).

## Settings keys

none: the options are columns of `libraries`.

## Jobs/timers

| What | Value | Rule |
|---|---|---|
| polling interval | `watchPollSeconds`, at least 60, at least 10 times the last walk | 2, 10 |
| settle delay | `watchSettleSeconds`, 10 to 3600 | 20 |
| burst cap | 10 min after the first pending item, proposed | 24 |
| removal grace | 5 min, proposed | 33 |
| safety walk and root re-check in notification mode | 6 h, proposed | 11, 13 |
| `incomplete` back-off | 1, 5, 15, 60 min, then 6 h, proposed | 22 |
| stat limit | 30 s | 12 |

## Vectors/parity

Unit tests: the snapshot diff (new, unchanged, growing, `.part` renamed, dot and `._` files, move by id, move by unique candidate, an inode reused after delete and copy is not a move, case-only rename, removal after two walks, a replacement inside the grace, unmount, empty root against the database count, dangling symlink, incomplete walk on an entry error, mass-removal guard); the `auto` decision per filesystem name and a nested `st_dev`; NFC comparison; the field `CHECK`s and the 400 bodies; per kind, `is_listed` agreeing with the walk on a generated tree, the folder of a move (a multi-component album folder renamed follows, a move inside a `folderName ''` book's directory is inside), and the completeness proof of each format (a cut zip, a zero-filled epub tail, a pdf without `%%EOF`, an fb2 cut mid-element, audio whose scan ends 10 seconds short, a mobi whose last record lies past the end).

Integration tests on a temp library with the polling detector at short intervals: a film folder gives one `watch` root, one `Import`, linked in place; 100 episodes of two series give one root, two imports; three root-level movies give three imports; a preallocated file (final size, zero tail) is `skipped` `incomplete` and imported once filled; a watch and a manual orphan import of one title give one import; the global pause holds the root, then it runs; a restart with a queued root and a running in-place `Import` imports each file once; a bind-mounted empty directory replacing the root is `unavailable` with no removal; a deleted title folder has its rows removed after two walks (`folderGone`); a mass removal waits in `attention` and `POST .../watch/confirm` releases it; a notification test on Linux; per kind: a new album folder is one import, anchored by its folder; a track added to an imported album, or to an unanchored one, joins it by `mediaId`; a new podcast episode joins its show; a new epub is one book, an audiobook folder one book, a cbz one volume and the next issue joins it; a removal per kind and a deleted album folder (`folderGone`); a partial copy per kind ends `incomplete` and is imported once whole; an album with one incomplete track is held whole; an album folder rename keeps its rows; a merge being written is never imported nor listed. Parity (group `libraries`): the four fields on every library body, `GET .../watch`, `POST .../watch/confirm` with nothing held (`{confirmed: 0}`) and the 404 and 403 cases.

## Open questions

- The actor, keeping an unmatched media, the thresholds and confirmation below them, the retention of `watch` roots and the timing defaults, each marked "proposed" above.
