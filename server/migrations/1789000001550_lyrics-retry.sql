-- Lyrics misses back off (1, 7, then 30 days) and a plugin update makes them due again (music.md rule 69).
ALTER TABLE "lyrics_lookups"
  ADD COLUMN "attempts" integer NOT NULL DEFAULT 1,
  ADD COLUMN "retryAt" timestamptz NOT NULL DEFAULT now(),
  ADD COLUMN "providerVersion" text;

-- Cached misses stay due: their provider version is unknown.
UPDATE "lyrics_lookups" SET "retryAt" = "checkedAt" + interval '30 days' WHERE "status" <> 'miss';
