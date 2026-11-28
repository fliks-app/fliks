-- Every karaoke step runs through the jobs queue; a failed row keeps what karaoke_failures held (karaoke.md rule 13)
ALTER TABLE "jobs" DROP CONSTRAINT "jobs_kind_check",
  ADD CONSTRAINT "jobs_kind_check" CHECK ("kind" IN ('optimize', 'verify', 'separate', 'align', 'melody'));
DROP TABLE "karaoke_failures";

-- Stem identity (rule 12): SHA-256 of the decoded audio the stems were made from, and of the file at its last change
ALTER TABLE "derived_audio" ADD COLUMN "audioSha256" text, ADD COLUMN "fileAudioSha256" text;
