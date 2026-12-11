-- The media file an issue's cover was read from or attempted on (no FK: a plain record).
ALTER TABLE comic_issues ADD COLUMN "coverFileId" integer;
