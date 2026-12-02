-- A watched library folder imports the video files copied into it by anything but Fliks.
ALTER TABLE libraries
  ADD COLUMN "watchMode" text NOT NULL DEFAULT 'off'
    CHECK ("watchMode" IN ('off', 'auto', 'notifications', 'polling')),
  ADD COLUMN "watchPollSeconds" integer NOT NULL DEFAULT 300 CHECK ("watchPollSeconds" >= 60),
  ADD COLUMN "watchSettleSeconds" integer NOT NULL DEFAULT 60
    CHECK ("watchSettleSeconds" BETWEEN 10 AND 3600),
  ADD COLUMN "watchUserId" integer REFERENCES users(id) ON DELETE SET NULL;
CREATE INDEX "IDX_libraries_watchUserId" ON libraries ("watchUserId");

ALTER TABLE tasks DROP CONSTRAINT "tasks_originKind_check";
ALTER TABLE tasks ADD CONSTRAINT "tasks_originKind_check" CHECK ("originKind" IN
  ('scheduled', 'manual', 'download', 'library', 'playback', 'boot', 'system', 'watch'));
