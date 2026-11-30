-- Parity seed delta "wire", applied on top of base.sql: optional nested objects that released clients read
-- (`lastSearch`, `acquisition`, book `wants`, queue and history rows), so the key paths stay recorded.
-- Ids start at 201 so base rows keep theirs.
INSERT INTO libraries (id, "createdAt", "updatedAt", name, icon, color, "mediaTypes") VALUES
 (3, '2026-01-01', '2026-01-01', 'Books', 'book', '#8b5cf6', '["book"]');
INSERT INTO library_folders (id, "createdAt", "updatedAt", "libraryId", path) VALUES
 (3, '2026-01-01', '2026-01-01', 3, '/tmp/fliks-parity/media/books');
SELECT setval('library_folders_id_seq', 3);
SELECT setval('libraries_id_seq', 3);
INSERT INTO library_user_access ("libraryId", "userId") VALUES (3, 2);

-- fanart on the base movies: the hero carousel and recent additions need one
ALTER TABLE media DISABLE TRIGGER set_updated_at;
ALTER TABLE requests DISABLE TRIGGER set_updated_at;
UPDATE media SET "fanartUrl" = '/api/images/media/' || id || '/fanart' WHERE id IN (1, 2, 3, 4);

-- 201: monitored movie without a file, searched twice; 202: filed movie, searched then imported
INSERT INTO media (id, "createdAt", "updatedAt", title, year, type, overview, status, monitored, "folderName", rating, genres, runtime, "libraryId", "posterUrl", "fanartUrl") VALUES
 (201, '2026-01-01', '2026-01-01', 'Wire Movie Wanted', 2020, 'movie', 'Synthetic wanted movie', 'released', true, 'Wire Movie Wanted (2020)', 7.0, '["Drama"]', 90, 1, '/api/images/media/201/poster', NULL),
 (202, '2026-01-01', '2026-01-01', 'Wire Movie Filed', 2021, 'movie', 'Synthetic filed movie', 'released', true, 'Wire Movie Filed (2021)', 7.0, '["Drama"]', 90, 1, '/api/images/media/202/poster', '/api/images/media/202/fanart');
INSERT INTO media_release_dates ("mediaId", kind, date) VALUES (201, 'release', '2020-01-01'), (202, 'release', '2021-01-01');
INSERT INTO editions (id, "createdAt", "updatedAt", "mediaId", family) VALUES
 (201, '2026-01-01', '2026-01-01', 201, 'video'), (202, '2026-01-01', '2026-01-01', 202, 'video');
INSERT INTO wants ("mediaId", family) VALUES (201, 'video'), (202, 'video');
INSERT INTO items (id, "createdAt", "updatedAt", "mediaId", "editionId") VALUES
 (201, '2026-01-01', '2026-01-01', 201, 201), (202, '2026-01-01', '2026-01-01', 202, 202);
INSERT INTO media_files (id, "createdAt", "updatedAt", "mediaId", "folderId", "relativePath", size, quality, language, "streamInfo")
SELECT 201, '2026-01-01', '2026-01-01', 202, 1, 'Wire Movie Filed (2021)/Wire Movie Filed (2021).mkv', size, quality, language, "streamInfo"
  FROM media_files WHERE id = 1;
INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version) VALUES (202, 201, 202, 0);

-- book 211: an audio want in French and a text want, searched; a transfer on the audio want
INSERT INTO media (id, "createdAt", "updatedAt", title, year, type, overview, "folderName", "libraryId", monitored) VALUES
 (211, '2026-01-01', '2026-01-01', 'Wire Book', 2010, 'book', 'Synthetic book', 'Wire Book', 3, true);
INSERT INTO editions (id, "createdAt", "updatedAt", "mediaId", family, format, language) VALUES
 (211, '2026-01-01', '2026-01-01', 211, 'text', 'epub', 'en');
INSERT INTO wants ("mediaId", family, language) VALUES (211, 'audio', 'fr'), (211, 'text', NULL);

INSERT INTO acquisition_queue (id, "createdAt", "updatedAt", "finishedAt", "pluginId", ref, "mediaId", "sourceId", "sourceName", title, quality, method, state, progress, size) VALUES
 (1, '2026-01-02', '2026-01-02', NULL, 'parity.provider', 'ref-1', 201, 'src', 'Source', 'Wire Movie Wanted 2020 1080p', 'WEBDL-1080p', 'auto', 'active', 0.5, 1000),
 (2, '2026-01-02', '2026-01-03', '2026-01-03', 'parity.provider', 'ref-2', 202, 'src', 'Source', 'Wire Movie Filed 2021 1080p', 'WEBDL-1080p', 'manual', 'imported', 1, 1000);
SELECT setval('acquisition_queue_id_seq', 2);

INSERT INTO acquisition_events ("mediaId", "groupId", "itemId", family, language, at, kind, "queueId", data, repeat, "lastAt") VALUES
 (201, NULL, NULL, 'video', '', '2026-01-02 10:00', 'search', NULL,
  '{"outcome":"none","found":3,"eligible":0,"rejections":[{"code":"SIZE_TOO_HIGH","count":2},{"code":"MIN_SEEDERS","count":1}],"nextAt":"2026-01-03T10:00:00.000Z"}', 2, '2026-01-02 12:00'),
 (201, NULL, NULL, 'video', '', '2026-01-02 12:30', 'grabbed', 1, '{}', 1, '2026-01-02 12:30'),
 (202, NULL, NULL, 'video', '', '2026-01-02 09:00', 'search', NULL,
  '{"outcome":"grabbed","found":5,"eligible":2,"rejections":[],"nextAt":null}', 1, '2026-01-02 09:00'),
 (202, NULL, NULL, 'video', '', '2026-01-03 09:00', 'imported', 2, '{}', 1, '2026-01-03 09:00'),
 (1, NULL, NULL, 'video', '', '2026-01-02 08:00', 'search', NULL,
  '{"outcome":"none","found":0,"eligible":0,"rejections":[],"nextAt":null}', 1, '2026-01-02 08:00'),
 (18, 1, NULL, 'video', '', '2026-01-02 08:00', 'search', NULL,
  '{"outcome":"none","found":1,"eligible":0,"rejections":[{"code":"LANGUAGE_NOT_ALLOWED","count":1}],"nextAt":null}', 1, '2026-01-02 08:00'),
 (18, 1, 1, 'video', '', '2026-01-02 08:00', 'search', NULL,
  '{"outcome":"grabbed","found":4,"eligible":1,"rejections":[],"nextAt":null}', 1, '2026-01-02 08:00'),
 (211, NULL, NULL, 'audio', 'fr', '2026-01-02 08:00', 'search', NULL,
  '{"outcome":"none","found":2,"eligible":0,"rejections":[{"code":"TITLE_MISMATCH","count":2}],"nextAt":"2026-01-04T08:00:00.000Z"}', 1, '2026-01-02 08:00'),
 (211, NULL, NULL, 'audio', 'fr', '2026-01-02 09:00', 'grabbed', NULL, '{}', 1, '2026-01-02 09:00');

-- a request on a media that was searched, a title nobody searched
UPDATE requests SET "mediaId" = 201 WHERE id = 1;
UPDATE requests SET "mediaId" = 18 WHERE id = 2;
ALTER TABLE media ENABLE TRIGGER set_updated_at;
ALTER TABLE requests ENABLE TRIGGER set_updated_at;

INSERT INTO cleanup_rules (id, "createdAt", "updatedAt", name, enabled, criteria, action, "graceDays") VALUES
 (1, '2026-01-01', '2026-01-01', 'Wire rule', true, '{}', 'none', 7);
SELECT setval('cleanup_rules_id_seq', 1);
INSERT INTO cleanup_candidates ("mediaId", "ruleId", "flaggedAt", "deleteAt") VALUES (3, 1, '2026-01-01', '2026-02-01');

INSERT INTO user_quotas ("userId", kind, "limit") VALUES (4, 'movie', 1);

-- live sessions: the actor sessions the runner adds later have no refresh token, so they are not listed
INSERT INTO sessions (id, "userId", method, "userAgent", client, "createdAt", "lastSeenAt") VALUES
 (1, 2, 'password', 'Parity Browser', 'web', '2026-01-01', '2026-01-02'),
 (2, 2, 'password', 'Parity Phone', 'ios', '2026-01-01', '2026-01-03'),
 (3, 4, 'password', 'Parity Browser', 'web', '2026-01-01', '2026-01-02');
SELECT setval('sessions_id_seq', 3);
INSERT INTO refresh_tokens ("userId", "tokenHash", "expiresAt", "sessionId", "createdAt", "updatedAt")
SELECT "userId", repeat(id::text, 64), '2099-01-01', id, '2026-01-01', '2026-01-01' FROM sessions WHERE id <= 3;
