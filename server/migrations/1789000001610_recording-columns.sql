-- Written by the scheduler but never read.
ALTER TABLE "livetv_recordings"
  DROP COLUMN "guideChannelId",
  DROP COLUMN "description",
  DROP COLUMN "iconUrl",
  DROP COLUMN "bytes";
