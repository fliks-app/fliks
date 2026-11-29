# Spec: podcasts

Scope: the `podcast` media kind: a show is a media, an episode an item with an audio file; the provider and acquisition contract, follow, the `PodcastRefresh` job, retention, the payload and the ingest. Feeds and downloads stay out of the core: a plugin (`P/podcasts`) reads them (`provider-plugins.md` rules 64-66, `plugins.md` rule 82).

## Model

1. A show is a `media` of type `podcast` (`podcast_details`: `author`, `feedUrl`, `originalLanguage`, `keepLast`, `deletePlayed`, `refreshedAt`), with one `audio` want and one `audio` edition made on demand. An episode is an `items` row of that edition with `podcast_episodes("itemId", "mediaId", guid, number, "publishedAt", "durationSeconds", "enclosureUrl")`, `UNIQUE ("mediaId", guid)`; `items.title` is its title and `items."airDate"` the day it was published. An episode without a guid is a local file.
2. A library of `podcast` holds only podcasts. A show's folder is named by the `{Title}` format. The show's external id is its feed URL under the provider's namespace.

## Adding and following

3. `POST /api/media/import {type: "podcast", provider, externalId, libraryId?, folderId?}` (permissions `media.create` and `media.edit`: the add follows the show for everyone) reads the show and its episodes from the provider, creates the media monitored and answers it with its `podcast` object (201). A title held already is a 409. `GET /api/metadata/search/podcast?q=` searches the providers declaring `podcast` (a name or a feed URL); a hit adds `author`, `overview`, `episodeCount` and `language` to the usual keys. `GET /api/metadata/providers` lists them under `serving.podcast`.
4. Following is the show's `monitored` flag (`PUT /api/media/:id {monitored}`). The first read monitors the newest `keepLast` episodes (else one); the older ones stay unmonitored and are never fetched. A later read monitors an episode only when it is newer than every feed episode already known (a local file does not count), so a backlog surfacing in the feed is not downloaded.
5. `PodcastRefresh` is a core job (`scheduler.md` rule 10): cron `0 0-23/2 * * *`, label `system.cmd_podcast_refresh`, triggerable. For each monitored podcast holding a provider id it reads the show again (background priority), merges its episodes by guid (a known one is updated, a new one becomes an item), and asks the acquisition to search the show when episodes were added. A show whose read fails is logged; the job ends `failed` only when every show failed. `POST /api/media/:id/refresh` does the same for one show, and `RefreshMetadata` leaves podcasts to the job. A new episode with the flattened title (rule 7) of a local file gives it its guid instead of a second item. An unchanged episode is not written again.

## Acquisition

6. `acquisition.candidates` also lists every monitored show as a target with no want (`plugins.md` rule 82). An episode item carries `items.number` (the feed's episode number), `title` and `airDate` (its publication day) and `podcast_episodes."publishedAt"`: a provider matches the wanted episode by title, then date, then number. The wants of an episode are fulfilled by the sweep (`plugins.md` rules 66 and 82): one target per monitored episode with no file, published by today, of a monitored show holding an `audio` want. `media.acquisitionContext` of a podcast answers the show (no scope) or, with `item-id`, one episode.
7. A file ingested for a show (`library.ingest`, a folder scan, a rescan) is registered in `media_files`, probed, and paired to an episode: the `item-id` of `library.ingestEpisode` (the first file; any other kind is `ERR_VALIDATION`), else the free episode (no file) whose enclosure file name (letters and digits, lower case) is the file's, else the free episode whose flattened title (letters and digits, lower case) equals the tag title of the file, else the one whose title the file name contains (4 characters at least); with none, the file becomes an unmonitored episode of its own (title: tag title or name, date: the file's modification time).
8. A show has no per-user follow row: the monitoring is the show's, and the library's access rules decide who sees it (`media_visible`).

## Payload

9. `GET /api/media/:id` of a podcast carries `podcast: {author, feedUrl, language, refreshedAt, keepLast, deletePlayed, episodeCount, episodes}`; `episodes` is every readable episode, newest first: `{itemId, guid, title, number, publishedAt, durationSeconds, hasFile, mediaFileId, monitored, positionSeconds, played, lastPlayedAt, acquisition}`; `positionSeconds` and `played` are the caller's (`playback_states`). An episode plays through the audio player like an audiobook: its progress is the item's.

## Retention

10. `cleanup.md` rules 38-39.

## Client

11. The podcasts library is a grid of square covers; the show page lists the episodes with progress, a played state and a New badge (unplayed, published within 7 days); "Add podcast" searches the providers (a name or a feed URL) and tells to install a plugin when none serves `podcast`; the retention dialog sets rule 38. TV lists and plays; adding and retention are hidden there.
