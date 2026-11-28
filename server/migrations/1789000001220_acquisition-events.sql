-- Append-only journal of the acquisition of a title and its units: searches (repeats collapsed) and
-- every transfer transition. Replaces `acquisition_attempts`.
CREATE TABLE "acquisition_events" (
  "id" SERIAL PRIMARY KEY,
  "mediaId" integer NOT NULL REFERENCES "media" ("id") ON DELETE CASCADE,
  "groupId" integer REFERENCES "item_groups" ("id") ON DELETE CASCADE,
  "itemId" integer REFERENCES "items" ("id") ON DELETE CASCADE,
  "family" text,
  "language" text NOT NULL DEFAULT '',
  "at" timestamptz NOT NULL DEFAULT now(),
  "kind" text NOT NULL,
  "queueId" integer REFERENCES "acquisition_queue" ("id") ON DELETE SET NULL,
  "data" jsonb NOT NULL DEFAULT '{}',
  "repeat" integer NOT NULL DEFAULT 1,
  "lastAt" timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT "CK_acquisition_events_kind" CHECK ("kind" IN ('search', 'grabbed', 'started', 'stalled',
    'downloaded', 'import_failed', 'imported', 'failed', 'removed', 'retry_import', 'manual_import', 'blocklisted'))
);
CREATE INDEX "IDX_acquisition_events_media_at" ON "acquisition_events" ("mediaId", "at" DESC);
CREATE INDEX "IDX_acquisition_events_group" ON "acquisition_events" ("groupId");
CREATE INDEX "IDX_acquisition_events_item" ON "acquisition_events" ("itemId");
CREATE INDEX "IDX_acquisition_events_queue" ON "acquisition_events" ("queueId");
CREATE INDEX "IDX_acquisition_events_search" ON "acquisition_events"
  ("mediaId", "groupId", "itemId", "family", "language", "at" DESC) WHERE "kind" = 'search';

INSERT INTO "acquisition_events" ("mediaId", "family", "language", "at", "kind", "data", "lastAt")
SELECT "mediaId", "family", "language", "at", 'search',
       jsonb_build_object('outcome', "outcome", 'found', "found", 'eligible', "eligible",
                          'rejections', "rejections", 'nextAt', "nextAt"), "at"
  FROM "acquisition_attempts" ORDER BY "at";

DROP TABLE "acquisition_attempts";

-- When a request was approved or declined: the requests of a title are lines of its journal.
ALTER TABLE "requests" ADD COLUMN "decidedAt" timestamptz;
ALTER TABLE "requests" DISABLE TRIGGER set_updated_at;
UPDATE "requests" SET "decidedAt" = "updatedAt" WHERE "approvedById" IS NOT NULL;
ALTER TABLE "requests" ENABLE TRIGGER set_updated_at;

-- The book want a transfer serves, so its events and status are told apart per want.
ALTER TABLE "acquisition_queue" ADD COLUMN "family" text, ADD COLUMN "language" text;
