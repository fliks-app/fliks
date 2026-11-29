-- Show-level facts, the per-show retention of the cleanup job and the last feed read
ALTER TABLE "podcast_details"
  ADD COLUMN "author" text,
  ADD COLUMN "feedUrl" text,
  ADD COLUMN "keepLast" integer CONSTRAINT "CK_podcast_details_keepLast" CHECK ("keepLast" BETWEEN 1 AND 10000),
  ADD COLUMN "deletePlayed" boolean NOT NULL DEFAULT false,
  ADD COLUMN "refreshedAt" timestamptz;

-- An episode is an item of the show's audio edition; its air date is the day it was published
CREATE TABLE "podcast_episodes" (
  "itemId" integer NOT NULL,
  "mediaId" integer NOT NULL,
  "guid" text CONSTRAINT "CK_podcast_episodes_guid" CHECK ("guid" <> ''),
  "number" integer CONSTRAINT "CK_podcast_episodes_number" CHECK ("number" >= 0),
  "publishedAt" timestamptz,
  "durationSeconds" integer CONSTRAINT "CK_podcast_episodes_duration" CHECK ("durationSeconds" > 0),
  "enclosureUrl" text,
  CONSTRAINT "PK_podcast_episodes" PRIMARY KEY ("itemId"),
  CONSTRAINT "UQ_podcast_episodes_guid" UNIQUE ("mediaId", "guid"),
  CONSTRAINT "FK_podcast_episodes_item" FOREIGN KEY ("itemId", "mediaId") REFERENCES "items"("id", "mediaId") ON DELETE CASCADE
);
CREATE INDEX "IDX_podcast_episodes_item_media" ON "podcast_episodes" ("itemId", "mediaId");
CREATE INDEX "IDX_podcast_episodes_published" ON "podcast_episodes" ("mediaId", "publishedAt" DESC);
