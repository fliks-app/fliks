-- Album first release date: the title-level "release" row of media_release_dates, as for any other media.
INSERT INTO "media_release_dates" ("mediaId", "editionId", "kind", "date")
SELECT "mediaId", NULL, 'release', "firstReleaseDate" FROM "album_details" WHERE "firstReleaseDate" IS NOT NULL
ON CONFLICT ("mediaId", "editionId", "kind") DO NOTHING;
ALTER TABLE "album_details" DROP COLUMN "firstReleaseDate";

CREATE FUNCTION album_first_release(media_id integer) RETURNS date LANGUAGE sql STABLE AS $$
  SELECT (SELECT "date" FROM media_release_dates WHERE "mediaId" = media_id AND "editionId" IS NULL AND "kind" = 'release')
$$;

-- An album's monitoring is derived from its non-orphaned tracks: 'none' | 'partial' | 'all'; with none, the flag stands.
CREATE FUNCTION album_monitoring(media_id integer) RETURNS text LANGUAGE sql STABLE AS $$
  SELECT CASE WHEN count(*) = 0 THEN CASE WHEN (SELECT m.monitored FROM media m WHERE m.id = media_id) THEN 'all' ELSE 'none' END
              WHEN count(*) FILTER (WHERE i.monitored) = 0 THEN 'none'
              WHEN count(*) FILTER (WHERE NOT i.monitored) = 0 THEN 'all'
              ELSE 'partial' END
    FROM items i JOIN track_details td ON td."itemId" = i.id
   WHERE i."mediaId" = media_id AND td."orphanedAt" IS NULL
$$;

-- A track still to find: not orphaned, with no file of its own or a shared one.
CREATE FUNCTION track_missing(item integer) RETURNS boolean LANGUAGE sql STABLE AS $$
  SELECT EXISTS (SELECT 1 FROM track_details td WHERE td."itemId" = item AND td."orphanedAt" IS NULL)
     AND track_file(item) IS NULL
$$;

ALTER TABLE "media" DISABLE TRIGGER set_updated_at;
ALTER TABLE "items" DISABLE TRIGGER set_updated_at;
-- Unmonitoring an album used to leave its tracks: they follow the album's flag now.
UPDATE "items" SET monitored = false
 WHERE monitored AND "mediaId" IN (SELECT id FROM "media" WHERE "type" = 'album' AND NOT monitored);
UPDATE "media" SET monitored = album_monitoring(id) <> 'none'
 WHERE "type" = 'album' AND monitored IS DISTINCT FROM (album_monitoring(id) <> 'none');
ALTER TABLE "media" ENABLE TRIGGER set_updated_at;
ALTER TABLE "items" ENABLE TRIGGER set_updated_at;

-- A derived "monitored" of a series or an album alone does not bump "updatedAt".
CREATE OR REPLACE FUNCTION media_set_updated_at() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  derived text[] := CASE WHEN NEW."type" IN ('series', 'album') THEN ARRAY['sortCreator', 'lastFileAddedAt', 'monitored']
                         ELSE ARRAY['sortCreator', 'lastFileAddedAt'] END;
BEGIN
  IF NEW."updatedAt" IS NOT DISTINCT FROM OLD."updatedAt"
     AND NOT ((NEW."sortCreator" IS DISTINCT FROM OLD."sortCreator"
               OR NEW."lastFileAddedAt" IS DISTINCT FROM OLD."lastFileAddedAt"
               OR (NEW."type" IN ('series', 'album') AND NEW.monitored IS DISTINCT FROM OLD.monitored))
              AND to_jsonb(NEW) - derived = to_jsonb(OLD) - derived) THEN
    NEW."updatedAt" = now();
  END IF;
  RETURN NEW;
END $$;

-- Locks the albums first (the order every writer follows), then recomputes the cache.
CREATE FUNCTION sync_album_monitored(ids integer[]) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
  PERFORM 1 FROM media WHERE id = ANY(ids) AND "type" = 'album' ORDER BY id FOR NO KEY UPDATE;
  UPDATE media SET monitored = album_monitoring(id) <> 'none'
   WHERE id = ANY(ids) AND "type" = 'album'
     AND monitored IS DISTINCT FROM (album_monitoring(id) <> 'none');
END $$;

-- The triggers sync only what changed, as a series' do; every writer locks the album first (`lock_media`).
CREATE FUNCTION album_tracks_sync() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  PERFORM sync_album_monitored((SELECT array_agg(DISTINCT "mediaId") FROM changed WHERE "mediaId" IS NOT NULL));
  RETURN NULL;
END $$;
CREATE FUNCTION album_tracks_sync_update() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  PERFORM sync_album_monitored((SELECT array_agg(DISTINCT x.id) FROM (
    SELECT n."mediaId" AS id FROM new_rows n JOIN old_rows o USING ("itemId")
     WHERE (n."orphanedAt" IS NULL) IS DISTINCT FROM (o."orphanedAt" IS NULL) OR n."mediaId" IS DISTINCT FROM o."mediaId"
    UNION ALL
    SELECT o."mediaId" FROM new_rows n JOIN old_rows o USING ("itemId") WHERE n."mediaId" IS DISTINCT FROM o."mediaId") x
    WHERE x.id IS NOT NULL));
  RETURN NULL;
END $$;
CREATE FUNCTION album_items_sync_update() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  PERFORM sync_album_monitored((SELECT array_agg(DISTINCT n."mediaId") FROM new_rows n JOIN old_rows o USING (id)
    JOIN media m ON m.id = n."mediaId" AND m."type" = 'album'
    WHERE n.monitored IS DISTINCT FROM o.monitored OR n."mediaId" IS DISTINCT FROM o."mediaId"));
  RETURN NULL;
END $$;
CREATE TRIGGER album_sync_insert AFTER INSERT ON "track_details"
  REFERENCING NEW TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION album_tracks_sync();
CREATE TRIGGER album_sync_update AFTER UPDATE ON "track_details"
  REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows FOR EACH STATEMENT EXECUTE FUNCTION album_tracks_sync_update();
CREATE TRIGGER album_sync_delete AFTER DELETE ON "track_details"
  REFERENCING OLD TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION album_tracks_sync();
CREATE TRIGGER album_sync_items AFTER UPDATE ON "items"
  REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows FOR EACH STATEMENT EXECUTE FUNCTION album_items_sync_update();

-- "new": albums released after the follow; "all": the back catalogue too.
ALTER TABLE "person_follows" ADD COLUMN "scope" text NOT NULL DEFAULT 'new'
  CONSTRAINT "CK_person_follows_scope" CHECK ("scope" IN ('new', 'all'));

-- An album sorts by its first album artist, as a book by its first author.
CREATE OR REPLACE FUNCTION media_sort_creator(media integer) RETURNS text LANGUAGE sql STABLE AS $$
  SELECT COALESCE(p."sortName", p.name) FROM media_credits c JOIN persons p ON p.id = c."personId"
   WHERE c."mediaId" = media AND c."editionId" IS NULL
     AND c.role = CASE WHEN (SELECT mt."type" FROM media mt WHERE mt.id = media_sort_creator.media) = 'album' THEN 'artist' ELSE 'author' END
   ORDER BY c.position, c.id LIMIT 1 $$;
DROP TRIGGER sort_creator_insert ON "media_credits";
DROP TRIGGER sort_creator_delete ON "media_credits";
DROP TRIGGER sort_creator_update ON "media_credits";
CREATE TRIGGER sort_creator_insert AFTER INSERT ON "media_credits"
  FOR EACH ROW WHEN (NEW.role IN ('author', 'artist')) EXECUTE FUNCTION media_credits_sort_creator();
CREATE TRIGGER sort_creator_delete AFTER DELETE ON "media_credits"
  FOR EACH ROW WHEN (OLD.role IN ('author', 'artist')) EXECUTE FUNCTION media_credits_sort_creator();
CREATE TRIGGER sort_creator_update AFTER UPDATE ON "media_credits"
  FOR EACH ROW WHEN (OLD.role IN ('author', 'artist') OR NEW.role IN ('author', 'artist'))
  EXECUTE FUNCTION media_credits_sort_creator();
CREATE OR REPLACE FUNCTION persons_sort_creator() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE m integer;
BEGIN
  FOR m IN SELECT id FROM media
            WHERE id IN (SELECT "mediaId" FROM media_credits
                          WHERE "personId" = NEW.id AND role IN ('author', 'artist') AND "editionId" IS NULL)
            ORDER BY id FOR UPDATE LOOP
    PERFORM refresh_media_sort_creator(m);
  END LOOP;
  RETURN NULL;
END $$;
ALTER TABLE "media" DISABLE TRIGGER set_updated_at;
UPDATE "media" SET "sortCreator" = media_sort_creator(id)
 WHERE "type" = 'album' AND "sortCreator" IS DISTINCT FROM media_sort_creator(id);
ALTER TABLE "media" ENABLE TRIGGER set_updated_at;
