-- The import follow-ups become tasks (unified-activity UAI). Unfinished enrichments and settles of the last
-- 7 days, which `post_import::recover` replayed from `enrichedAt` and `settledAt`, are queued as tasks; the
-- column and the volume-import attempt counter then go (the task row holds `attempt`).
ALTER TABLE tasks DISABLE TRIGGER set_updated_at;

WITH n AS (
  SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id, f.id AS file, f."mediaId" AS media
  FROM media_files f
  WHERE f."enrichedAt" IS NULL AND f."createdAt" > now() - interval '7 days'
  ORDER BY f.id
)
INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", payload, "mediaId", "mediaFileId", state, priority,
                   position, "originKind")
SELECT id, id, 'Enrich', 'enrich', 'enrich:' || file,
       jsonb_build_object('fileId', file, 'mediaId', media, 'bulk', true), media, file, 'queued', -1, id, 'system'
FROM n;

WITH n AS (
  SELECT nextval(pg_get_serial_sequence('tasks', 'id')) AS id, m.id AS media, m.type::text AS type
  FROM media m
  WHERE EXISTS (SELECT 1 FROM media_files f WHERE f."mediaId" = m.id
                  AND f."createdAt" > now() - interval '7 days'
                  AND f."createdAt" > COALESCE(m."settledAt", '-infinity'))
  ORDER BY m.id
), s AS (
  INSERT INTO tasks (id, "rootId", kind, lane, "dedupeKey", payload, "mediaId", state, priority, position,
                     "originKind")
  SELECT id, id, 'Settle',
         CASE WHEN type IN ('book', 'album') THEN 'settle-' || type || ':' || media ELSE 'settle' END,
         'settle:' || media, jsonb_build_object('mediaId', media, 'mediaType', type), media, 'queued', 1, id,
         'system'
  FROM n
  RETURNING id, "mediaId"
)
INSERT INTO task_deps ("taskId", "dependsOn", edge)
SELECT s.id, e.id, 'after' FROM s JOIN tasks e ON e.kind = 'Enrich' AND e."mediaId" = s."mediaId";

SELECT setval(pg_get_serial_sequence('tasks', 'id'), GREATEST((SELECT COALESCE(max(id), 0) FROM tasks), 1));
ALTER TABLE tasks ENABLE TRIGGER set_updated_at;

ALTER TABLE media_files DROP COLUMN "enrichedAt";
ALTER TABLE requests DROP COLUMN "attempts";
