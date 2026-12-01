-- BookMerge: a `running` or `retry` merge record becomes one queued task per media (notBefore from the retry
-- time, the engine job id kept on the task); the record stays as the fact, `retry` folds into `running`.
DO $uad_books$
BEGIN
  IF EXISTS (SELECT 1 FROM information_schema.columns
             WHERE table_name = 'book_merges' AND column_name = 'jobId') THEN
    EXECUTE $q$
      WITH src AS (
        SELECT DISTINCT ON (b."mediaId") b."mediaId", b."nextAttemptAt", b."jobId"
        FROM book_merges b JOIN media m ON m.id = b."mediaId"
        WHERE b.state IN ('running', 'retry')
        ORDER BY b."mediaId", b."nextAttemptAt" DESC NULLS LAST
      ), n AS (
        SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id, s.* FROM src s
      )
      INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", state, priority, position, "notBefore",
                         "engineJobId", "originKind", payload, "mediaId")
      SELECT id, id, 'BookMerge', 'book-merge', 'merge:' || "mediaId", 'queued', 1, id,
             COALESCE("nextAttemptAt", now()), "jobId", 'system',
             jsonb_build_object('mediaId', "mediaId"), "mediaId"
      FROM n
      WHERE NOT EXISTS (SELECT 1 FROM tasks t WHERE t."dedupeKey" = 'merge:' || n."mediaId"
                          AND t.state IN ('queued', 'running', 'paused'))
    $q$;
  END IF;
END
$uad_books$;

ALTER TABLE book_merges DISABLE TRIGGER set_updated_at;
UPDATE book_merges SET state = 'running' WHERE state = 'retry';
ALTER TABLE book_merges ENABLE TRIGGER set_updated_at;
ALTER TABLE book_merges DROP CONSTRAINT IF EXISTS "CK_book_merges_state";
ALTER TABLE book_merges ADD CONSTRAINT "CK_book_merges_state"
  CHECK (state IN ('running', 'failed', 'replace', 'done'));
ALTER TABLE book_merges DROP COLUMN IF EXISTS attempts, DROP COLUMN IF EXISTS "nextAttemptAt",
  DROP COLUMN IF EXISTS "jobId";
ALTER TABLE libraries DROP COLUMN IF EXISTS "mergeM4bBackfill";

-- BookDrain: a pass has no state of its own; the boot enqueues one.
-- BookSend: the book_sends row is the send log; its live status comes from the task. A send that was
-- queued or sending when the old queue stopped may have left, so it ends as the old boot sweep ended it.
ALTER TABLE book_sends DISABLE TRIGGER set_updated_at;
UPDATE book_sends SET status = 'failed', error = 'interrupted' WHERE status IN ('queued', 'sending');
ALTER TABLE book_sends ENABLE TRIGGER set_updated_at;
-- UAD subs: interrupted OCR and transcription runs become queued tasks; the sync queue was in memory only.
-- The `processing` subtitle_files row stays as the output row the task adopts.
WITH src AS (
  SELECT DISTINCT ON (o."mediaFileId", o."sourceStreamIndex")
         o.id AS ph, e.id AS sid, o."mediaId" AS mid, o."mediaFileId" AS fid,
         o."sourceStreamIndex" AS si, o.language, m.title
    FROM subtitle_files o
    JOIN subtitle_files e ON e."mediaFileId" = o."mediaFileId" AND e."providerType" = 'embedded'
                         AND e."streamIndex" = o."sourceStreamIndex"
    JOIN media m ON m.id = o."mediaId"
   WHERE o."providerType" = 'ocr' AND o.status = 'processing' AND o."mediaFileId" IS NOT NULL
   ORDER BY o."mediaFileId", o."sourceStreamIndex", o.id DESC
), n AS (
  SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id, src.* FROM src
   WHERE NOT EXISTS (SELECT 1 FROM tasks t WHERE t."dedupeKey" = 'ocr:' || src.fid || ':' || src.si
                       AND t.state IN ('queued', 'running', 'paused'))
)
INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", state, position, priority, exempt, "originKind",
                   payload, "mediaId", "mediaFileId", subject)
SELECT id, id, 'SubtitleOcr', 'subtitle-ocr', 'ocr:' || fid || ':' || si, 'queued', id, 2, true, 'manual',
       jsonb_build_object('placeholder', ph, 'subtitleId', sid, 'fileId', fid, 'stream', si,
                          'language', language, 'automatic', false),
       mid, fid, jsonb_build_object('title', title, 'mediaId', mid)
  FROM n;

WITH src AS (
  SELECT DISTINCT ON (o."mediaFileId", o."sourceStreamIndex")
         o.id AS ph, o."mediaId" AS mid, o."mediaFileId" AS fid,
         o."sourceStreamIndex" AS si, o.language, m.title
    FROM subtitle_files o
    JOIN media m ON m.id = o."mediaId"
   WHERE o."providerType" = 'whisper' AND o.status = 'processing' AND o."mediaFileId" IS NOT NULL
     AND o."sourceStreamIndex" IS NOT NULL
   ORDER BY o."mediaFileId", o."sourceStreamIndex", o.id DESC
), n AS (
  SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id, src.* FROM src
   WHERE NOT EXISTS (SELECT 1 FROM tasks t WHERE t."dedupeKey" = 'transcribe:' || src.fid || ':' || src.si
                       AND t.state IN ('queued', 'running', 'paused'))
)
INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", state, position, priority, exempt, "originKind",
                   payload, "mediaId", "mediaFileId", subject)
SELECT id, id, 'SubtitleTranscribe', 'subtitle-transcribe', 'transcribe:' || fid || ':' || si, 'queued', id, 2, true, 'manual',
       jsonb_build_object('placeholder', ph, 'fileId', fid, 'audioIndex', si, 'language', language, 'requested', true),
       mid, fid, jsonb_build_object('title', title, 'mediaId', mid)
  FROM n;

-- A run whose data cannot be rebuilt (no source track, no file) is failed as the boot sweep did.
UPDATE subtitle_files o SET status = 'failed', "errorMessage" = 'activity.subtitle_error_interrupted'
 WHERE o."providerType" IN ('ocr', 'whisper') AND o.status = 'processing'
   AND NOT EXISTS (
     SELECT 1 FROM tasks t
      WHERE t.kind IN ('SubtitleOcr', 'SubtitleTranscribe') AND t.state IN ('queued', 'running', 'paused')
        AND (t.payload ->> 'placeholder')::int = o.id);
-- SubtitleTranslate: a running translation row does not hold its source subtitle, so it cannot become a task.
UPDATE subtitle_files SET status = 'failed', "errorMessage" = 'activity.subtitle_error_interrupted'
 WHERE "providerType" = 'translated' AND status = 'processing';
