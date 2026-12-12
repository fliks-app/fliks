-- Parity seed delta "karaoke" (docs/spec/karaoke.md rules 44-48): the admin's sing requests, one queued (far
-- `notBefore`, so no body runs), one done and one failed (ended far ahead, so they stay listed at replay).
ALTER TABLE tasks DISABLE TRIGGER set_updated_at;
INSERT INTO tasks (id, "parentId", "rootId", kind, lane, "dedupeKey", payload, "mediaId", state, phase, priority, position,
                   "notBefore", attempt, "originKind", "originUserId", error, result,
                   "createdAt", "updatedAt", "startedAt", "endedAt") VALUES
 (1, NULL, 1, 'KaraokeRequest', 'karaoke-request', 'karaoke-request:1:0:7', '{"userId": 1, "partyId": null, "source": {"itemId": 7}, "title": "Sample Song", "artist": "Sample Artist", "libraryId": null, "folderId": null}', NULL, 'queued', NULL, 2, 1, '2099-01-01 00:00:00+00', 0, 'manual', 1, NULL, NULL, '2026-12-01 08:00:00+00', '2026-12-01 08:00:00+00', NULL, NULL),
 (2, NULL, 2, 'KaraokeRequest', 'karaoke-request', NULL, '{"userId": 1, "partyId": null, "source": {"provider": "sample", "externalId": "r1", "title": "Other Song", "artist": "Sample Artist"}, "title": "Other Song", "artist": "Sample Artist", "itemId": 8, "recording": "r1", "warning": "no_lyrics"}', NULL, 'done', 'children', 2, 2, '2026-12-01 08:00:00+00', 0, 'manual', 1, NULL, '{"state": "ready"}', '2026-12-01 08:00:00+00', '2026-12-01 08:00:00+00', '2026-12-01 08:00:00+00', '2099-01-01 00:00:00+00'),
 (3, NULL, 3, 'KaraokeRequest', 'karaoke-request', NULL, '{"userId": 1, "partyId": null, "source": {"itemId": 9}, "title": "Third Song", "artist": null}', NULL, 'failed', 'children', 2, 3, '2026-12-01 08:00:00+00', 0, 'manual', 1, '{"key": "no_source"}', NULL, '2026-12-01 08:00:00+00', '2026-12-01 08:00:00+00', '2026-12-01 08:00:00+00', '2099-01-01 00:00:00+00');
SELECT setval(pg_get_serial_sequence('tasks', 'id'), 3);
ALTER TABLE tasks ENABLE TRIGGER set_updated_at;
