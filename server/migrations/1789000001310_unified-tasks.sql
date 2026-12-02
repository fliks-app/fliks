-- The unified task table (`docs/spec/tasks.md`) and the queues that moved onto it, in sections the data-migration tests slice.

-- section: unified-tasks
-- One durable task table for every unit of background work (`docs/spec/tasks.md`); it replaces `commands`.
CREATE TABLE tasks (
  id bigserial PRIMARY KEY,
  "parentId" bigint REFERENCES tasks(id) ON DELETE CASCADE,
  "rootId" bigint NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  kind text NOT NULL,
  lane text NOT NULL,
  "dedupeKey" text,
  payload jsonb NOT NULL DEFAULT '{}',
  "mediaId" integer REFERENCES media(id) ON DELETE SET NULL,
  "mediaFileId" integer REFERENCES media_files(id) ON DELETE SET NULL,
  subject jsonb,
  label jsonb,
  state text NOT NULL CHECK (state IN ('queued', 'running', 'paused', 'done', 'failed', 'cancelled', 'skipped')),
  phase text,
  priority integer NOT NULL DEFAULT 0,
  position bigint NOT NULL,
  "notBefore" timestamptz NOT NULL DEFAULT now(),
  attempt integer NOT NULL DEFAULT 0,
  "rerunRequested" boolean NOT NULL DEFAULT false,
  exempt boolean NOT NULL DEFAULT false,
  recoveries smallint NOT NULL DEFAULT 0,
  "retriedBy" bigint REFERENCES tasks(id) ON DELETE SET NULL,
  "engineJobId" text,
  "originKind" text NOT NULL CHECK ("originKind" IN
    ('scheduled', 'manual', 'download', 'library', 'playback', 'boot', 'system', 'watch')),
  "originUserId" integer REFERENCES users(id) ON DELETE SET NULL,
  "originRef" jsonb,
  "stoppedBy" integer REFERENCES users(id) ON DELETE SET NULL,
  error jsonb,
  result jsonb,
  "createdAt" timestamptz NOT NULL DEFAULT now(),
  "startedAt" timestamptz,
  "endedAt" timestamptz,
  "updatedAt" timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE task_deps (
  "taskId" bigint NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  "dependsOn" bigint NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  edge text NOT NULL CHECK (edge IN ('after', 'requires')),
  PRIMARY KEY ("taskId", "dependsOn")
);

-- A dependency is read from both ends.
CREATE INDEX "IDX_task_deps_dependsOn" ON task_deps ("dependsOn");
CREATE INDEX "IDX_tasks_dispatch" ON tasks (lane, priority DESC, position, id) WHERE state = 'queued';
CREATE UNIQUE INDEX "UQ_tasks_active_dedupe" ON tasks ("dedupeKey")
  WHERE "dedupeKey" IS NOT NULL AND state IN ('queued', 'running', 'paused');
CREATE INDEX "IDX_tasks_dedupeKey" ON tasks ("dedupeKey");
CREATE INDEX "IDX_tasks_parentId" ON tasks ("parentId");
CREATE INDEX "IDX_tasks_rootId" ON tasks ("rootId");
CREATE INDEX "IDX_tasks_mediaId" ON tasks ("mediaId");
CREATE INDEX "IDX_tasks_mediaFileId" ON tasks ("mediaFileId");
CREATE INDEX "IDX_tasks_retriedBy" ON tasks ("retriedBy");
CREATE INDEX "IDX_tasks_originUserId" ON tasks ("originUserId");
CREATE INDEX "IDX_tasks_stoppedBy" ON tasks ("stoppedBy");
CREATE INDEX "IDX_tasks_kind_endedAt" ON tasks (kind, "endedAt" DESC);
CREATE INDEX "IDX_tasks_state" ON tasks (state);
CREATE TRIGGER set_updated_at BEFORE UPDATE ON tasks FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- The global pause: one row, `pausedSince` set while the server is paused.
CREATE TABLE task_control (
  id smallint PRIMARY KEY CHECK (id = 1),
  "pausedSince" timestamptz,
  "pausedUntil" timestamptz
);
INSERT INTO task_control (id) VALUES (1);

-- `commands` rows keep their ids; an active row was interrupted by whatever stopped the server.
-- The legacy body round-trips through `payload` (and `error` for a failed row), which `/api/commands` projects back.
ALTER TABLE tasks DISABLE TRIGGER set_updated_at;
INSERT INTO tasks (id, "rootId", kind, lane, state, position, "originKind", payload, error,
                   "createdAt", "updatedAt", "startedAt", "endedAt")
SELECT id, id, name, name,
       CASE WHEN status = 'completed' THEN 'done' ELSE 'failed' END,
       id,
       CASE trigger WHEN 'manual' THEN 'manual' WHEN 'scheduled' THEN 'scheduled' ELSE 'system' END,
       COALESCE(body, '{}'::jsonb) - 'error',
       CASE WHEN status = 'completed' THEN NULL
            ELSE jsonb_build_object('key', COALESCE(body ->> 'error', 'system.command_interrupted')) END,
       "createdAt", "updatedAt", "startedOn",
       CASE WHEN status IN ('queued', 'running') THEN now() ELSE "endedOn" END
FROM commands;
SELECT setval(pg_get_serial_sequence('tasks', 'id'), GREATEST((SELECT COALESCE(max(id), 0) FROM tasks), 1));
ALTER TABLE tasks ENABLE TRIGGER set_updated_at;
DROP TABLE commands;

-- section: worker-tasks
-- Worker jobs (optimize, verify, karaoke steps) become tasks (`docs/spec/tasks.md`): the lease columns move to
-- `worker_jobs`, what a finished encode or karaoke step leaves behind to `optimize_encodes`, `karaoke_steps` and
-- `media_file_optimization`. `jobs` is dropped; its ids stay the worker wire ids (`worker_jobs."jobId"`).

CREATE TABLE worker_jobs (
  "taskId" bigint PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
  "jobId" bigint NOT NULL UNIQUE,
  "profileHash" text NOT NULL,
  "workerId" text,
  "deviceId" text,
  "leaseUntil" timestamptz,
  failures integer NOT NULL DEFAULT 0,
  progress real NOT NULL DEFAULT 0,
  paused boolean NOT NULL DEFAULT false,
  "inPath" text,
  "inSize" bigint,
  "inMtimeMs" bigint,
  "inDev" bigint,
  "inIno" bigint,
  "stagedPath" text,
  "outSize" bigint,
  "outSha256" text,
  "runsOn" text,
  diff jsonb,
  "encodedAt" timestamptz
);
CREATE INDEX "IDX_worker_jobs_lease" ON worker_jobs ("leaseUntil") WHERE "leaseUntil" IS NOT NULL;

-- The wire id sequence continues `jobs_id_seq`.
ALTER SEQUENCE jobs_id_seq OWNED BY NONE;
ALTER SEQUENCE jobs_id_seq RENAME TO "worker_jobs_jobId_seq";
ALTER SEQUENCE "worker_jobs_jobId_seq" OWNED BY worker_jobs."jobId";
ALTER TABLE worker_jobs ALTER COLUMN "jobId" SET DEFAULT nextval('"worker_jobs_jobId_seq"');

-- A finished, failed or skipped optimize or verify job: the encode report, its restore and the facts read back.
-- Trash, purge and restore facts are columns (the purge, budget and restore scan them); `result` keeps the report.
CREATE TABLE optimize_encodes (
  id bigserial PRIMARY KEY,
  "jobId" bigint NOT NULL UNIQUE,
  kind text NOT NULL CHECK (kind IN ('optimize', 'verify')),
  outcome text NOT NULL CHECK (outcome IN ('done', 'skipped', 'failed')),
  "mediaFileId" integer REFERENCES media_files(id) ON DELETE SET NULL,
  payload jsonb NOT NULL,
  "profileHash" text NOT NULL,
  priority integer NOT NULL DEFAULT 0,
  attempt integer NOT NULL DEFAULT 0,
  failures integer NOT NULL DEFAULT 0,
  "deviceId" text,
  "runsOn" text,
  error jsonb,
  result jsonb,
  diff jsonb,
  "inPath" text,
  "inSize" bigint,
  "inMtimeMs" bigint,
  "inDev" bigint,
  "inIno" bigint,
  "stagedPath" text,
  "outSize" bigint,
  "outSha256" text,
  "trashPath" text,
  "trashPurgedAt" timestamptz,
  "ocrTrash" jsonb,
  "ocrPurgedAt" timestamptz,
  "restoreJournal" jsonb,
  "restoredAt" timestamptz,
  "createdAt" timestamptz NOT NULL DEFAULT now(),
  "startedAt" timestamptz,
  "encodedAt" timestamptz,
  "finishedAt" timestamptz NOT NULL DEFAULT now(),
  "updatedAt" timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX "IDX_optimize_encodes_mediaFileId" ON optimize_encodes ("mediaFileId");
CREATE INDEX "IDX_optimize_encodes_finishedAt" ON optimize_encodes ("finishedAt" DESC);
CREATE TRIGGER set_updated_at BEFORE UPDATE ON optimize_encodes FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Per-file facts: when the last verification ended, the corruption notice, the shared review marker.
CREATE TABLE media_file_optimization (
  "mediaFileId" integer PRIMARY KEY REFERENCES media_files(id) ON DELETE CASCADE,
  "lastVerifiedAt" timestamptz,
  "corruptNotifiedAt" timestamptz,
  "reviewSharedAt" timestamptz
);

-- A finished karaoke step: the chain marks and failures `S/karaoke` reads back.
CREATE TABLE karaoke_steps (
  id bigserial PRIMARY KEY,
  "jobId" bigint NOT NULL UNIQUE,
  kind text NOT NULL CHECK (kind IN ('separate', 'align', 'melody')),
  outcome text NOT NULL CHECK (outcome IN ('done', 'skipped', 'failed')),
  "mediaFileId" integer REFERENCES media_files(id) ON DELETE SET NULL,
  payload jsonb NOT NULL,
  priority integer NOT NULL DEFAULT 0,
  error jsonb,
  result jsonb,
  "createdAt" timestamptz NOT NULL DEFAULT now(),
  "finishedAt" timestamptz NOT NULL DEFAULT now(),
  "updatedAt" timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX "IDX_karaoke_steps_mediaFileId" ON karaoke_steps ("mediaFileId");
CREATE TRIGGER set_updated_at BEFORE UPDATE ON karaoke_steps FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Active jobs become tasks. Prioritized rows (above the `user` band) keep their order as positions.
CREATE TEMP TABLE job_map AS
SELECT id AS "jobId", nextval(pg_get_serial_sequence('tasks', 'id')) AS "taskId"
FROM jobs WHERE state IN ('queued', 'leased', 'staged', 'committing');

ALTER TABLE tasks DISABLE TRIGGER set_updated_at;
INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", payload, "mediaFileId", state, phase, priority, position,
                   "notBefore", attempt, "originKind", error, result, "createdAt", "startedAt", "updatedAt")
SELECT m."taskId", m."taskId", j.kind, CASE WHEN j.kind IN ('optimize', 'verify') THEN 'optimize' ELSE 'karaoke' END,
       CASE WHEN j."mediaFileId" IS NOT NULL THEN 'file:' || j."mediaFileId" END,
       j.payload, j."mediaFileId",
       CASE WHEN j.state = 'queued' THEN 'queued' ELSE 'running' END,
       CASE WHEN j.state = 'queued' THEN NULL ELSE j.state END,
       GREATEST(-10, LEAST(j.priority, 2)),
       CASE WHEN j.priority > 2 THEN -j.priority::bigint ELSE j.id END,
       j."notBefore", j.attempt, 'system', j.error, j.result, j."createdAt", j."startedAt", j."updatedAt"
FROM jobs j JOIN job_map m ON m."jobId" = j.id;
ALTER TABLE tasks ENABLE TRIGGER set_updated_at;

INSERT INTO worker_jobs ("taskId", "jobId", "profileHash", "workerId", "deviceId", "leaseUntil", failures, progress, paused,
                         "inPath", "inSize", "inMtimeMs", "inDev", "inIno", "stagedPath", "outSize", "outSha256",
                         "runsOn", diff, "encodedAt")
SELECT m."taskId", j.id, j."profileHash", j."workerId", j."deviceId", j."leaseUntil", j.failures, j.progress, j.paused,
       j."inPath", j."inSize", j."inMtimeMs", j."inDev", j."inIno", j."stagedPath", j."outSize", j."outSha256",
       j."runsOn", j.diff, j."encodedAt"
FROM jobs j JOIN job_map m ON m."jobId" = j.id;

INSERT INTO optimize_encodes ("jobId", kind, outcome, "mediaFileId", payload, "profileHash", priority, attempt, failures,
                              "deviceId", "runsOn", error, result, diff, "inPath", "inSize", "inMtimeMs", "inDev",
                              "inIno", "stagedPath", "outSize", "outSha256", "trashPath", "trashPurgedAt", "ocrTrash",
                              "ocrPurgedAt", "restoreJournal", "restoredAt", "createdAt", "startedAt",
                              "encodedAt", "finishedAt")
SELECT id, kind, state, "mediaFileId", payload, "profileHash", priority, attempt, failures, "deviceId", "runsOn", error,
       result - 'trashPath' - 'trashPurgedAt' - 'ocrTrash' - 'ocrPurgedAt' - 'restore' - 'restoredAt', diff, "inPath",
       "inSize", "inMtimeMs", "inDev", "inIno", "stagedPath", "outSize", "outSha256",
       result ->> 'trashPath', (result ->> 'trashPurgedAt')::timestamptz, result -> 'ocrTrash',
       (result ->> 'ocrPurgedAt')::timestamptz, result -> 'restore', (result ->> 'restoredAt')::timestamptz,
       "createdAt", "startedAt", "encodedAt", COALESCE("finishedAt", "updatedAt")
FROM jobs WHERE kind IN ('optimize', 'verify') AND state IN ('done', 'skipped', 'failed');

INSERT INTO karaoke_steps ("jobId", kind, outcome, "mediaFileId", payload, priority, error, result, "createdAt", "finishedAt")
SELECT id, kind, state, "mediaFileId", payload, priority, error, result, "createdAt", COALESCE("finishedAt", "updatedAt")
FROM jobs WHERE kind IN ('separate', 'align', 'melody') AND state IN ('done', 'skipped', 'failed');

INSERT INTO media_file_optimization ("mediaFileId", "lastVerifiedAt", "corruptNotifiedAt", "reviewSharedAt")
SELECT j."mediaFileId",
       max(j."finishedAt") FILTER (WHERE j.kind = 'verify' AND j.state = 'done'),
       max((j.result ->> 'corruptNotifiedAt')::timestamptz),
       max(j."finishedAt") FILTER (WHERE j.state = 'skipped' AND j.error ->> 'class' = 'ocr_pending')
FROM jobs j JOIN media_files f ON f.id = j."mediaFileId"
GROUP BY j."mediaFileId"
HAVING bool_or(j.kind = 'verify' AND j.state = 'done') OR bool_or(j.result ? 'corruptNotifiedAt')
    OR bool_or(j.state = 'skipped' AND j.error ->> 'class' = 'ocr_pending');

DROP TRIGGER media_files_cancel_jobs_delete ON media_files;
DROP TRIGGER media_files_cancel_jobs_move ON media_files;
DROP FUNCTION cancel_jobs_of_media_file();
DROP TABLE jobs;

-- A moved or deleted file ends its active worker jobs; a delete also cancels the file's other queued tasks.
CREATE FUNCTION cancel_tasks_of_media_file() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  UPDATE tasks
     SET state = 'cancelled',
         error = '{"class":"cancelled","message":"media file moved or deleted"}'::jsonb,
         "endedAt" = now()
   WHERE "mediaFileId" = OLD.id
     AND ((lane IN ('optimize', 'karaoke') AND (state = 'queued' OR (state = 'running' AND phase IN ('leased', 'staged'))))
          OR (TG_OP = 'DELETE' AND state = 'queued'));
  RETURN CASE TG_OP WHEN 'DELETE' THEN OLD ELSE NEW END;
END $$;

CREATE TRIGGER media_files_cancel_tasks_delete BEFORE DELETE ON media_files
  FOR EACH ROW EXECUTE FUNCTION cancel_tasks_of_media_file();
CREATE TRIGGER media_files_cancel_tasks_move
  BEFORE UPDATE OF "folderId", "relativePath" ON media_files
  FOR EACH ROW WHEN (OLD."folderId" IS DISTINCT FROM NEW."folderId"
                  OR OLD."relativePath" IS DISTINCT FROM NEW."relativePath")
  EXECUTE FUNCTION cancel_tasks_of_media_file();

-- section: import-family
-- The import follow-ups become tasks (unified-activity UAI). Unfinished enrichments and settles of the last
-- 7 days, which `post_import::recover` replayed from `enrichedAt` and `settledAt`, are queued as tasks; the
-- column and the volume-import attempt counter then go (the task row holds `attempt`).
ALTER TABLE tasks DISABLE TRIGGER set_updated_at;

WITH n AS (
  SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id, f.id AS file, f."mediaId" AS media
  FROM media_files f
  WHERE f."enrichedAt" IS NULL AND f."createdAt" > now() - interval '7 days'
  ORDER BY f.id
)
INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", payload, "mediaId", "mediaFileId", state, priority,
                   position, "originKind")
SELECT id, id, 'Enrich', 'enrich', 'enrich:' || file,
       jsonb_build_object('fileId', file, 'mediaId', media, 'bulk', true), media, file, 'queued', -1, id, 'system'
FROM n;

WITH n AS (
  SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id, m.id AS media, m.type::text AS type
  FROM media m
  WHERE EXISTS (SELECT 1 FROM media_files f WHERE f."mediaId" = m.id
                  AND f."createdAt" > now() - interval '7 days'
                  AND f."createdAt" > COALESCE(m."settledAt", '-infinity'))
  ORDER BY m.id
), s AS (
  INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", payload, "mediaId", state, priority, position,
                     "originKind")
  SELECT id, id, 'Settle',
         CASE WHEN type IN ('book', 'album') THEN 'settle-' || type || ':' || media ELSE 'settle' END,
         'settle:' || media, jsonb_build_object('mediaId', media, 'mediaType', type), media, 'queued', 1, id,
         'system'
  FROM n
  RETURNING id, "mediaId"
)
INSERT INTO task_deps ("taskId", "dependsOn", edge)
SELECT s.id, e.id, 'after' FROM s JOIN tasks e ON e.kind = 'Enrich' AND e."mediaId" = s."mediaId";

SELECT setval(pg_get_serial_sequence('tasks', 'id'), GREATEST((SELECT COALESCE(max(id), 0) FROM tasks), 1));
ALTER TABLE tasks ENABLE TRIGGER set_updated_at;

ALTER TABLE media_files DROP COLUMN "enrichedAt";
ALTER TABLE requests DROP COLUMN "attempts";

-- section: domain-tasks
-- BookMerge: a `running` or `retry` merge record becomes one queued task per media (notBefore from the retry
-- time, the engine job id kept on the task); the record stays as the fact, `retry` folds into `running`.
DO $uad_books$
BEGIN
  IF EXISTS (SELECT 1 FROM information_schema.columns
             WHERE table_name = 'book_merges' AND column_name = 'jobId') THEN
    EXECUTE $q$
      WITH src AS (
        SELECT DISTINCT ON (b."mediaId") b."mediaId", b."nextAttemptAt", b."jobId"
        FROM book_merges b JOIN media m ON m.id = b."mediaId"
        WHERE b.state IN ('running', 'retry')
        ORDER BY b."mediaId", b."nextAttemptAt" DESC NULLS LAST
      ), n AS (
        SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id, s.* FROM src s
      )
      INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", state, priority, position, "notBefore",
                         "engineJobId", "originKind", payload, "mediaId")
      SELECT id, id, 'BookMerge', 'book-merge', 'merge:' || "mediaId", 'queued', 1, id,
             COALESCE("nextAttemptAt", now()), "jobId", 'system',
             jsonb_build_object('mediaId', "mediaId"), "mediaId"
      FROM n
      WHERE NOT EXISTS (SELECT 1 FROM tasks t WHERE t."dedupeKey" = 'merge:' || n."mediaId"
                          AND t.state IN ('queued', 'running', 'paused'))
    $q$;
  END IF;
END
$uad_books$;

ALTER TABLE book_merges DISABLE TRIGGER set_updated_at;
UPDATE book_merges SET state = 'running' WHERE state = 'retry';
ALTER TABLE book_merges ENABLE TRIGGER set_updated_at;
ALTER TABLE book_merges DROP CONSTRAINT IF EXISTS "CK_book_merges_state";
ALTER TABLE book_merges ADD CONSTRAINT "CK_book_merges_state"
  CHECK (state IN ('running', 'failed', 'replace', 'done'));
ALTER TABLE book_merges DROP COLUMN IF EXISTS attempts, DROP COLUMN IF EXISTS "nextAttemptAt",
  DROP COLUMN IF EXISTS "jobId";
ALTER TABLE libraries DROP COLUMN IF EXISTS "mergeM4bBackfill";

-- BookDrain: a pass has no state of its own; the boot enqueues one.
-- BookSend: the book_sends row is the send log; its live status comes from the task. A send that was
-- queued or sending when the old queue stopped may have left, so it ends as the old boot sweep ended it.
ALTER TABLE book_sends DISABLE TRIGGER set_updated_at;
UPDATE book_sends SET status = 'failed', error = 'interrupted' WHERE status IN ('queued', 'sending');
ALTER TABLE book_sends ENABLE TRIGGER set_updated_at;
-- UAD subs: interrupted OCR and transcription runs become queued tasks; the sync queue was in memory only.
-- The `processing` subtitle_files row stays as the output row the task adopts.
WITH src AS (
  SELECT DISTINCT ON (o."mediaFileId", o."sourceStreamIndex")
         o.id AS ph, e.id AS sid, o."mediaId" AS mid, o."mediaFileId" AS fid,
         o."sourceStreamIndex" AS si, o.language, m.title
    FROM subtitle_files o
    JOIN subtitle_files e ON e."mediaFileId" = o."mediaFileId" AND e."providerType" = 'embedded'
                         AND e."streamIndex" = o."sourceStreamIndex"
    JOIN media m ON m.id = o."mediaId"
   WHERE o."providerType" = 'ocr' AND o.status = 'processing' AND o."mediaFileId" IS NOT NULL
   ORDER BY o."mediaFileId", o."sourceStreamIndex", o.id DESC
), n AS (
  SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id, src.* FROM src
   WHERE NOT EXISTS (SELECT 1 FROM tasks t WHERE t."dedupeKey" = 'ocr:' || src.fid || ':' || src.si
                       AND t.state IN ('queued', 'running', 'paused'))
)
INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", state, position, priority, exempt, "originKind",
                   payload, "mediaId", "mediaFileId", subject)
SELECT id, id, 'SubtitleOcr', 'subtitle-ocr', 'ocr:' || fid || ':' || si, 'queued', id, 2, true, 'manual',
       jsonb_build_object('placeholder', ph, 'subtitleId', sid, 'fileId', fid, 'stream', si,
                          'language', language, 'automatic', false),
       mid, fid, jsonb_build_object('title', title, 'mediaId', mid)
  FROM n;

WITH src AS (
  SELECT DISTINCT ON (o."mediaFileId", o."sourceStreamIndex")
         o.id AS ph, o."mediaId" AS mid, o."mediaFileId" AS fid,
         o."sourceStreamIndex" AS si, o.language, m.title
    FROM subtitle_files o
    JOIN media m ON m.id = o."mediaId"
   WHERE o."providerType" = 'whisper' AND o.status = 'processing' AND o."mediaFileId" IS NOT NULL
     AND o."sourceStreamIndex" IS NOT NULL
   ORDER BY o."mediaFileId", o."sourceStreamIndex", o.id DESC
), n AS (
  SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id, src.* FROM src
   WHERE NOT EXISTS (SELECT 1 FROM tasks t WHERE t."dedupeKey" = 'transcribe:' || src.fid || ':' || src.si
                       AND t.state IN ('queued', 'running', 'paused'))
)
INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", state, position, priority, exempt, "originKind",
                   payload, "mediaId", "mediaFileId", subject)
SELECT id, id, 'SubtitleTranscribe', 'subtitle-transcribe', 'transcribe:' || fid || ':' || si, 'queued', id, 2, true, 'manual',
       jsonb_build_object('placeholder', ph, 'fileId', fid, 'audioIndex', si, 'language', language, 'requested', true),
       mid, fid, jsonb_build_object('title', title, 'mediaId', mid)
  FROM n;

-- A run whose data cannot be rebuilt (no source track, no file) is failed as the boot sweep did.
UPDATE subtitle_files o SET status = 'failed', "errorMessage" = 'activity.subtitle_error_interrupted'
 WHERE o."providerType" IN ('ocr', 'whisper') AND o.status = 'processing'
   AND NOT EXISTS (
     SELECT 1 FROM tasks t
      WHERE t.kind IN ('SubtitleOcr', 'SubtitleTranscribe') AND t.state IN ('queued', 'running', 'paused')
        AND (t.payload ->> 'placeholder')::int = o.id);
-- SubtitleTranslate: a running translation row does not hold its source subtitle, so it cannot become a task.
UPDATE subtitle_files SET status = 'failed', "errorMessage" = 'activity.subtitle_error_interrupted'
 WHERE "providerType" = 'translated' AND status = 'processing';
