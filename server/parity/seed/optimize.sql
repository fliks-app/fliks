-- Parity seed delta "optimize": one worker job of each state worth pinning, on the base files
-- (1-9 movies of library 1, 13 an episode of library 2): finished ones as facts, active and cancelled ones as tasks.
INSERT INTO optimize_encodes ("jobId", kind, outcome, "mediaFileId", payload, "profileHash", priority, attempt, failures,
                              "deviceId", error, result, diff, "inPath", "inSize", "outSize",
                              "createdAt", "startedAt", "encodedAt", "finishedAt", "updatedAt") VALUES
 (1, 'optimize', 'done', 1, '{"plan": {"level": "transcode", "codec": "hevc"}, "info": {"durationSeconds": 5400.5}}', 'h1', 0, 1, 0,
  'gpu0', NULL,
  '{"journal": {"backup": "/trash/1"}, "level": "transcode", "video": {"codec": "hevc"}, "audio": [], "subtitles": [], "formatName": "matroska", "formatBitRate": 1000, "savingsPct": 42.5, "sampledSavingsPct": 40, "ssim": 0.98, "cpuFallback": true, "cpuFallbackReason": "gpu busy"}',
  '{"changes": ["video: h264 to hevc"], "warnings": []}', '/tmp/fliks-parity/Parity Movie 01 (2020).mkv', 73237, 41000,
  '2026-11-01 10:00:00+00', '2026-11-01 10:01:00+00', '2026-11-01 10:05:00+00', '2026-11-01 10:06:00+00', '2026-11-01 10:06:00+00'),
 (2, 'optimize', 'failed', 2, '{"plan": {"level": "remux", "codec": "copy"}, "info": {"durationSeconds": 60}}', 'h1', 0, 3, 3,
  'cpu', '{"class": "encode", "message": "encoder exited 1"}', NULL, NULL, NULL, NULL, NULL,
  '2026-11-02 10:00:00+00', '2026-11-02 10:01:00+00', NULL, '2026-11-02 10:02:00+00', '2026-11-02 10:02:00+00'),
 (6, 'optimize', 'skipped', 6, '{"plan": {"level": "transcode", "codec": "hevc"}}', 'h1', 0, 0, 0,
  NULL, '{"class": "unchanged", "message": "already optimal"}', NULL, NULL, NULL, NULL, NULL,
  '2026-11-05 10:00:00+00', NULL, NULL, '2026-11-05 10:00:01+00', '2026-11-05 10:00:01+00'),
 (7, 'optimize', 'skipped', 7, '{}', 'h1', 0, 0, 0,
  NULL, '{"class": "shared", "message": "reviewed with its twin"}', NULL, NULL, NULL, NULL, NULL,
  '2026-11-05 11:00:00+00', NULL, NULL, '2026-11-05 11:00:01+00', '2026-11-05 11:00:01+00');

INSERT INTO karaoke_steps ("jobId", kind, outcome, "mediaFileId", payload, priority, attempt, failures, error,
                           "createdAt", "finishedAt", "updatedAt")
VALUES (9, 'align', 'failed', 13, '{}', 0, 1, 1, '{"class": "align", "message": "no lyrics"}',
        '2026-11-07 10:00:00+00', '2026-11-07 10:00:01+00', '2026-11-07 10:00:01+00');

INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", payload, "mediaFileId", state, phase, priority, position, attempt,
                   "notBefore", "originKind", error, "createdAt", "startedAt", "endedAt", "updatedAt") VALUES
 (9003, 9003, 'optimize', 'optimize', 'file:3', '{"plan": {"level": "transcode", "codec": "av1"}, "info": {"durationSeconds": 120}}', 3,
  'running', 'leased', 3, 3, 1, now(), 'system', NULL, '2026-11-03 10:00:00+00', '2026-11-03 10:01:00+00', NULL, '2026-11-03 10:02:00+00'),
 (9004, 9004, 'optimize', 'optimize', 'file:4', '{"plan": {"level": "transcode", "codec": "hevc"}}', 4,
  'queued', NULL, 2, -5, 0, '2099-01-01 00:00:00+00', 'system', NULL, '2026-11-04 10:00:00+00', NULL, NULL, '2026-11-04 10:00:00+00'),
 (9005, 9005, 'verify', 'optimize', 'file:5', '{}', 5,
  'queued', NULL, 0, 5, 0, '2099-01-01 00:00:00+00', 'system', NULL, '2026-11-04 11:00:00+00', NULL, NULL, '2026-11-04 11:00:00+00'),
 (9008, 9008, 'optimize', 'optimize', NULL, '{}', 8,
  'cancelled', NULL, 0, 8, 0, now(), 'system', NULL, '2026-11-06 10:00:00+00', NULL, '2026-11-06 10:00:01+00', '2026-11-06 10:00:01+00');

INSERT INTO worker_jobs ("taskId", "jobId", "profileHash", "workerId", "deviceId", "leaseUntil", progress, "pauseReason", "runsOn") VALUES
 (9003, 3, 'h1', 'worker-b', 'gpu0', '2099-01-01 00:00:00+00', 0.5, NULL, 'cpu'),
 (9004, 4, 'h1', NULL, NULL, NULL, 0, NULL, NULL),
 (9005, 5, 'v1', NULL, NULL, NULL, 0, 'background', NULL),
 (9008, 8, 'h1', NULL, NULL, NULL, 0, NULL, NULL);

SELECT setval('"worker_jobs_jobId_seq"', 9);
