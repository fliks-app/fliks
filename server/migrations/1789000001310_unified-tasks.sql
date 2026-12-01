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
    ('scheduled', 'manual', 'download', 'library', 'playback', 'boot', 'system')),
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
