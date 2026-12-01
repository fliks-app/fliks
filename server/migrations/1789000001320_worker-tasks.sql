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
