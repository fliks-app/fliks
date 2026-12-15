-- A file the health checks found unreadable gets its own problem kind.
ALTER TABLE "media_issues" DROP CONSTRAINT "media_issues_issueKind_check";
ALTER TABLE "media_issues" ADD CONSTRAINT "media_issues_issueKind_check"
  CHECK ("issueKind" IN ('video', 'audio', 'subtitles', 'playback', 'other', 'corrupt'));

ALTER TABLE "media_issues" DISABLE TRIGGER set_updated_at;
UPDATE "media_issues" SET "issueKind" = 'corrupt' WHERE "source" = 'health';
ALTER TABLE "media_issues" ENABLE TRIGGER set_updated_at;
