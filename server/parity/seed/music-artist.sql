-- Parity seed delta "music-artist" (persons.md rule 29, music.md rule 46), applied on top of base.sql.
-- Artist 501 is an album artist of album 501 (popularity set) and only a track artist on compilation 502.
INSERT INTO persons (id, "createdAt", "updatedAt", name) VALUES
 (501, '2026-01-01', '2026-01-01', 'Parity Artist'), (502, '2026-01-01', '2026-01-01', 'Parity Various');
INSERT INTO media (id, "createdAt", "updatedAt", title, year, type, "folderName", "libraryId") VALUES
 (501, '2026-01-01', '2026-01-01', 'Parity Album', 2001, 'album', 'Parity Album', 1),
 (502, '2026-01-01', '2026-01-01', 'Parity Mixtape', 2005, 'album', 'Parity Mixtape', 1);
INSERT INTO album_details ("mediaId", "primaryType", "secondaryTypes") VALUES (501, 'album', '{}'), (502, 'album', ARRAY['compilation']);
INSERT INTO editions (id, "createdAt", "updatedAt", "mediaId", family, format) VALUES
 (501, '2026-01-01', '2026-01-01', 501, 'audio', 'flac'), (502, '2026-01-01', '2026-01-01', 502, 'audio', 'flac');
INSERT INTO items (id, "createdAt", "updatedAt", "mediaId", "editionId", title) VALUES
 (501, '2026-01-01', '2026-01-01', 501, 501, 'Parity Track One'), (502, '2026-01-01', '2026-01-01', 502, 502, 'Parity Guest Track');
INSERT INTO track_details ("itemId", "mediaId", position, "discNumber", "trackNumber", popularity) VALUES
 (501, 501, 1, 1, 1, 90), (502, 502, 1, 1, 1, NULL);
INSERT INTO media_files (id, "createdAt", "updatedAt", "mediaId", "folderId", "relativePath", size, quality, "streamInfo") VALUES
 (501, '2026-01-01', '2026-01-01', 501, (SELECT min(id) FROM library_folders WHERE "libraryId" = 1), 'parity-track-one.flac', 1, 'FLAC', '{"durationSeconds": 180}'),
 (502, '2026-01-01', '2026-01-01', 502, (SELECT min(id) FROM library_folders WHERE "libraryId" = 1), 'parity-guest-track.flac', 1, 'FLAC', '{"durationSeconds": 120}');
INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (501, 501, 501, 0, 0), (502, 502, 502, 0, 0);
INSERT INTO media_credits (id, "createdAt", "updatedAt", role, position, "mediaId", "personId") VALUES
 (501, '2026-01-01', '2026-01-01', 'artist', 0, 501, 501), (502, '2026-01-01', '2026-01-01', 'artist', 0, 502, 502);
INSERT INTO item_credits ("itemId", "personId", role, "position") VALUES (502, 501, 'artist', 0);
SELECT setval('persons_id_seq', (SELECT max(id) FROM persons));
SELECT setval('media_id_seq', (SELECT max(id) FROM media));
SELECT setval('media_files_id_seq', (SELECT max(id) FROM media_files));
SELECT setval('items_id_seq', (SELECT max(id) FROM items));
SELECT setval('editions_id_seq', (SELECT max(id) FROM editions));
SELECT setval('media_credits_id_seq', (SELECT max(id) FROM media_credits));
