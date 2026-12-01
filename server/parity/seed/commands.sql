-- Parity seed delta "commands" (docs/spec/scheduler.md Vectors/parity), applied on top of base.sql by the runner.
-- The legacy `commands` rows live in `tasks` with the same ids (docs/spec/tasks.md rule 40): one of each status, one old enough
-- to prune, two sharing a createdAt (the id DESC tie-break). Queued rows carry a far `notBefore`; the kinds are external, never dispatched.
-- Row 2 is failed with no `error`, so its projected body stays null as recorded.
ALTER TABLE tasks DISABLE TRIGGER set_updated_at;
INSERT INTO tasks (id, "rootId", kind, lane, state, position, "notBefore", "originKind", payload,
                   "createdAt", "updatedAt", "startedAt", "endedAt") VALUES
 (1, 1, 'Backup', 'Backup', 'done', 1, '2025-01-01 10:00:00+00', 'scheduled', '{}', '2025-01-01 10:00:00+00', '2025-01-01 10:00:00+00', '2025-01-01 10:00:00+00', '2025-01-01 10:00:05+00'),
 (2, 2, 'RefreshMetadata', 'RefreshMetadata', 'failed', 2, '2026-10-01 10:00:00+00', 'manual', '{}', '2026-10-01 10:00:00+00', '2026-10-01 10:00:00+00', '2026-10-01 10:00:00+00', '2026-10-01 10:00:09+00'),
 (3, 3, 'RescanAll', 'RescanAll', 'running', 3, '2026-10-02 10:00:00+00', 'manual', '{}', '2026-10-02 10:00:00+00', '2026-10-02 10:00:00+00', '2026-10-02 10:00:00+00', NULL),
 (4, 4, 'DetectMarkers', 'DetectMarkers', 'queued', 4, '2099-01-01 00:00:00+00', 'manual', '{}', '2026-10-03 10:00:00+00', '2026-10-03 10:00:00+00', NULL, NULL),
 (5, 5, 'Backup', 'Backup', 'done', 5, '2026-10-04 12:00:00+00', 'scheduled', '{}', '2026-10-04 12:00:00+00', '2026-10-04 12:00:00+00', '2026-10-04 12:00:00+00', '2026-10-04 12:00:03+00'),
 (6, 6, 'RefreshMetadata', 'RefreshMetadata', 'done', 6, '2026-10-04 12:00:00+00', 'scheduled', '{}', '2026-10-04 12:00:00+00', '2026-10-04 12:00:00+00', '2026-10-04 12:00:00+00', '2026-10-04 12:00:04+00'),
 (7, 7, 'IntroDetection', 'IntroDetection', 'done', 7, '2026-10-05 08:00:00+00', 'system', '{"seasonId": 1, "mediaId": 1, "seasonNumber": 1}', '2026-10-05 08:00:00+00', '2026-10-05 08:00:00+00', '2026-10-05 08:00:00+00', '2026-10-05 08:00:02+00');
SELECT setval(pg_get_serial_sequence('tasks', 'id'), 7);
ALTER TABLE tasks ENABLE TRIGGER set_updated_at;
