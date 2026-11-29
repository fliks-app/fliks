-- One row per (user, file, period): a file counts once against `downloadsPerPeriod` however often it is fetched
CREATE TABLE download_grants (
  "userId" integer NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  "mediaFileId" integer NOT NULL REFERENCES media_files (id) ON DELETE CASCADE,
  "periodStart" timestamptz NOT NULL,
  PRIMARY KEY ("userId", "mediaFileId", "periodStart")
);
CREATE INDEX "IDX_download_grants_media_file" ON download_grants ("mediaFileId");
