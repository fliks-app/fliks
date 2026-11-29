-- Row insertion time, distinct from the client-reported "playedAt"; `watched.list` holds back the
-- newest rows until they are older than its tail guard.
ALTER TABLE "playback_history" ADD COLUMN "createdAt" timestamptz;
UPDATE "playback_history" SET "createdAt" = "playedAt";
ALTER TABLE "playback_history" ALTER COLUMN "createdAt" SET DEFAULT now(), ALTER COLUMN "createdAt" SET NOT NULL;
