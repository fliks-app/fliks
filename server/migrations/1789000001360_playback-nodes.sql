-- A worker token can also be a playback node: the main engine dials `playbackUrl` to run sessions on it.
ALTER TABLE "worker_tokens"
  ADD COLUMN "role" text NOT NULL DEFAULT 'jobs' CHECK ("role" IN ('jobs', 'playback', 'both')),
  ADD COLUMN "playbackUrl" text,
  ADD COLUMN "maxSessions" integer CHECK ("maxSessions" >= 1),
  ADD COLUMN "maxTranscodes" integer CHECK ("maxTranscodes" >= 1),
  ADD COLUMN "nodeSettings" jsonb NOT NULL DEFAULT '{}'::jsonb,
  ADD CONSTRAINT "worker_tokens_playback_url" CHECK ("role" = 'jobs' OR "playbackUrl" IS NOT NULL);
