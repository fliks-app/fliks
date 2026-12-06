-- TVDB episode numbers and air dates per series, bridging scene numbers to a library numbered otherwise.
CREATE TABLE "tvdb_episode_dates" (
  "tvdbId" integer PRIMARY KEY,
  "episodes" jsonb NOT NULL,
  "fetchedAt" timestamptz NOT NULL DEFAULT now()
);
