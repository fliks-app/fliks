-- A member's series watch is tied to the series request that gave it, and goes with it.
ALTER TABLE "series_watches"
  ADD COLUMN "requestId" integer REFERENCES "requests" ("id") ON DELETE CASCADE;
CREATE INDEX "IDX_series_watches_requestId" ON "series_watches" ("requestId");
