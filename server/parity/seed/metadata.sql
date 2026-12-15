-- Parity seed delta "metadata" (docs/spec/metadata.md and persons.md Vectors/parity), applied on top of base.sql.
-- Series library prefers TVDB; media 19 shares tmdb id 1001 with movie 1 (kind collision); persons cover fresh,
-- stale and never-refreshed rows. Refresh times are relative to the template build.
ALTER TABLE libraries DISABLE TRIGGER set_updated_at;
UPDATE libraries SET "preferredProvider" = 'tvdb' WHERE id = 2;
ALTER TABLE libraries ENABLE TRIGGER set_updated_at;
INSERT INTO media_external_ids ("mediaId", kind, provider, value) VALUES
 (18, 'series', 'tvdb', '81189'),
 (19, 'series', 'tmdb', '1001')
ON CONFLICT ("mediaId", provider) DO UPDATE SET value = EXCLUDED.value;

INSERT INTO persons (id, "createdAt", "updatedAt", name, "avatarUrl", biography, birthday, deathday, "placeOfBirth", "knownForDepartment", departments, "metadataRefreshedAt") VALUES
 (1, '2026-01-01', '2026-01-01', 'Claire Danes', '/api/images/person/1', 'Fresh bio', '1979-04-12', NULL, 'New York', 'Acting', '["Acting"]', now()),
 (2, '2026-01-01', '2026-01-01', 'Claude Rains', NULL, 'Old bio', NULL, NULL, NULL, 'Acting', '[]', now() - interval '30 days'),
 (3, '2026-01-01', '2026-01-01', 'Conan O''Brien', NULL, NULL, '1963-04-18', NULL, 'Brookline', NULL, '[]', NULL),
 (4, '2026-01-01', '2026-01-01', 'Jean-Luc Godard', NULL, 'Director', NULL, '2022-09-13', NULL, 'Directing', '["Directing"]', now()),
 (5, '2026-01-01', '2026-01-01', 'Amélie Poulain', NULL, NULL, NULL, NULL, NULL, 'Acting', '[]', now()),
 (6, '2026-01-01', '2026-01-01', 'Tvdb Actor', NULL, NULL, NULL, NULL, NULL, NULL, '[]', now() - interval '30 days'),
 (7, '2026-01-01', '2026-01-01', 'Clara Fallback', NULL, 'Old bio', NULL, NULL, NULL, 'Acting', '[]', now() - interval '30 days'),
 (8, '2026-01-01', '2026-01-01', 'Provider Fail', NULL, 'Stored bio', NULL, NULL, NULL, 'Acting', '[]', now() - interval '30 days'),
 (9, '2026-01-01', '2026-01-01', 'Shared Id', NULL, 'Fresh bio', NULL, NULL, NULL, 'Acting', '[]', now()),
 (10, '2026-01-01', '2026-01-01', 'Missing Avatar', NULL, 'Old bio', NULL, NULL, NULL, 'Acting', '[]', now() - interval '30 days');
INSERT INTO person_external_ids ("personId", provider, value) VALUES (1, 'tmdb', '101'), (2, 'tmdb', '102'), (3, 'tmdb', '103'), (4, 'tmdb', '104'), (5, 'tmdb', '105'), (6, 'tvdb', '5555'), (7, 'tmdb', '777'), (8, 'tmdb', '888'), (9, 'tmdb', '603'), (10, 'tmdb', '1010');
ALTER TABLE persons DISABLE TRIGGER set_updated_at;
-- the insert trigger indexed every row; person 5 stays never-indexed (persons.md rule 6)
UPDATE persons SET "searchVector" = NULL WHERE id = 5;
ALTER TABLE persons ENABLE TRIGGER set_updated_at;
SELECT setval('persons_id_seq', 10);

INSERT INTO media_credits (id, "createdAt", "updatedAt", role, character, position, "mediaId", "personId") VALUES
 (1, '2026-01-01', '2026-01-01', 'cast', 'Lead', 0, 1, 1), (2, '2026-01-01', '2026-01-01', 'cast', 'Guest', 1, 18, 1),
 (3, '2026-01-01', '2026-01-01', 'cast', 'Second', 0, 2, 1), (4, '2026-01-01', '2026-01-01', 'cast', 'Neo', 0, 1, 9);
INSERT INTO media_credits (id, "createdAt", "updatedAt", role, job, department, position, "mediaId", "personId") VALUES
 (5, '2026-01-01', '2026-01-01', 'crew', 'Director', 'Directing', 0, 3, 1),
 (6, '2026-01-01', '2026-01-01', 'crew', 'Writer', 'Writing', 0, 19, 1);
SELECT setval('media_credits_id_seq', 6);
-- /api/persons/search lists only credited persons: the rest are credited on an item, which leaves their media cast empty
INSERT INTO item_credits ("itemId", "personId", role, "position")
SELECT (SELECT min(id) FROM items WHERE "mediaId" = 1), id, 'composer', id FROM persons WHERE id BETWEEN 2 AND 10;

-- A held album and track of the catalog artist (parity/external/musicbrainz), so the catalog marks are set.
INSERT INTO persons (id, "createdAt", "updatedAt", name) VALUES (11, '2026-01-01', '2026-01-01', 'Parity Artist');
INSERT INTO person_external_ids ("personId", provider, value) VALUES (11, 'musicbrainz', 'a1a1a1a1-0000-4000-8000-000000000001');
SELECT setval('persons_id_seq', 11);
INSERT INTO media (id, "createdAt", "updatedAt", title, year, type, "folderName", "libraryId") VALUES
 (201, '2026-01-01', '2026-01-01', 'Parity Album', 2001, 'album', 'Parity Album', 1);
INSERT INTO album_details ("mediaId", "primaryType", "releaseGroupMbid") VALUES (201, 'album', 'b2b2b2b2-0000-4000-8000-000000000001');
INSERT INTO editions (id, "createdAt", "updatedAt", "mediaId", family, format) VALUES (201, '2026-01-01', '2026-01-01', 201, 'audio', 'flac');
INSERT INTO items (id, "createdAt", "updatedAt", "mediaId", "editionId", title) VALUES (201, '2026-01-01', '2026-01-01', 201, 201, 'Parity Track One');
INSERT INTO track_details ("itemId", "mediaId", position, "discNumber", "trackNumber", "recordingMbid") VALUES
 (201, 201, 1, 1, 1, 'd4d4d4d4-0000-4000-8000-000000000011');
INSERT INTO media_files (id, "createdAt", "updatedAt", "mediaId", "folderId", "relativePath", size, quality, "streamInfo") VALUES
 (201, '2026-01-01', '2026-01-01', 201, (SELECT min(id) FROM library_folders WHERE "libraryId" = 1), 'parity-track-one.flac', 1, 'FLAC', '{"durationSeconds": 180}');
INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (201, 201, 201, 0, 0);
SELECT setval('media_id_seq', (SELECT max(id) FROM media));
SELECT setval('media_files_id_seq', (SELECT max(id) FROM media_files));
SELECT setval('items_id_seq', (SELECT max(id) FROM items));
SELECT setval('editions_id_seq', (SELECT max(id) FROM editions));

-- Artist page: the artist is an album artist of album 201 (popularity set) and only a track artist on compilation 202.
INSERT INTO persons (id, "createdAt", "updatedAt", name) VALUES (12, '2026-01-01', '2026-01-01', 'Parity Various');
SELECT setval('persons_id_seq', 12);
INSERT INTO media (id, "createdAt", "updatedAt", title, year, type, "folderName", "libraryId") VALUES
 (202, '2026-01-01', '2026-01-01', 'Parity Mixtape', 2005, 'album', 'Parity Mixtape', 1);
INSERT INTO album_details ("mediaId", "primaryType", "secondaryTypes") VALUES (202, 'album', ARRAY['compilation']);
INSERT INTO editions (id, "createdAt", "updatedAt", "mediaId", family, format) VALUES (202, '2026-01-01', '2026-01-01', 202, 'audio', 'flac');
INSERT INTO items (id, "createdAt", "updatedAt", "mediaId", "editionId", title) VALUES (202, '2026-01-01', '2026-01-01', 202, 202, 'Parity Guest Track');
INSERT INTO track_details ("itemId", "mediaId", position, "discNumber", "trackNumber") VALUES (202, 202, 1, 1, 1);
INSERT INTO media_files (id, "createdAt", "updatedAt", "mediaId", "folderId", "relativePath", size, quality, "streamInfo") VALUES
 (202, '2026-01-01', '2026-01-01', 202, (SELECT min(id) FROM library_folders WHERE "libraryId" = 1), 'parity-guest-track.flac', 1, 'FLAC', '{"durationSeconds": 120}');
INSERT INTO item_parts ("itemId", "mediaFileId", "mediaId", version, position) VALUES (202, 202, 202, 0, 0);
INSERT INTO media_credits (id, "createdAt", "updatedAt", role, position, "mediaId", "personId") VALUES
 (101, '2026-01-01', '2026-01-01', 'artist', 0, 201, 11), (102, '2026-01-01', '2026-01-01', 'artist', 0, 202, 12);
SELECT setval('media_credits_id_seq', 102);
INSERT INTO item_credits ("itemId", "personId", role, "position") VALUES (202, 11, 'artist', 0);
UPDATE track_details SET popularity = 90 WHERE "itemId" = 201;
SELECT setval('media_id_seq', (SELECT max(id) FROM media));
SELECT setval('media_files_id_seq', (SELECT max(id) FROM media_files));
SELECT setval('items_id_seq', (SELECT max(id) FROM items));
SELECT setval('editions_id_seq', (SELECT max(id) FROM editions));
