-- A series request is a parent row with one child book request per volume; a child that fails its import counts an attempt.
ALTER TABLE "requests"
  ADD COLUMN "parentId" integer REFERENCES "requests" ("id") ON DELETE CASCADE,
  ADD COLUMN "attempts" smallint NOT NULL DEFAULT 0,
  DROP CONSTRAINT "CK_requests_monitorNewSeasons",
  ADD CONSTRAINT "CK_requests_monitorNewSeasons" CHECK ("monitorNewSeasons" IS NULL OR "mediaType" = 'series' OR ("mediaType" = 'book' AND "parentId" IS NULL));
CREATE INDEX "IDX_requests_parentId" ON "requests" ("parentId");
