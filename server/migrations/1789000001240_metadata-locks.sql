-- Fields edited by hand on seasons, items and persons: a refresh never overwrites them (`metadata-orchestrator.md` rule 37)
ALTER TABLE "item_groups"
  ADD COLUMN "lockedFields" text[] NOT NULL DEFAULT '{}'
    CONSTRAINT "CK_item_groups_lockedFields"
    CHECK ("lockedFields" <@ ARRAY['overview', 'airDate', 'posterUrl']);
ALTER TABLE "persons"
  ADD COLUMN "lockedFields" text[] NOT NULL DEFAULT '{}'
    CONSTRAINT "CK_persons_lockedFields"
    CHECK ("lockedFields" <@ ARRAY['name', 'sortName', 'biography', 'avatarUrl']);
ALTER TABLE "items"
  ADD COLUMN "lockedFields" text[] NOT NULL DEFAULT '{}'
    CONSTRAINT "CK_items_lockedFields"
    CHECK ("lockedFields" <@ ARRAY['title', 'overview', 'airDate', 'runtime', 'stillUrl', 'artists',
      'trackNumber', 'discNumber', 'label', 'sort', 'kind']);

-- The comic issue locks move to their item; `releaseDate` is the item's `airDate`.
ALTER TABLE "items" DISABLE TRIGGER set_updated_at;
UPDATE "items" i
SET "lockedFields" = ARRAY(SELECT CASE f WHEN 'releaseDate' THEN 'airDate' ELSE f END
                           FROM unnest(ci."lockedFields") f)
FROM "comic_issues" ci
WHERE ci."itemId" = i.id AND ci."lockedFields" <> '{}';
ALTER TABLE "items" ENABLE TRIGGER set_updated_at;
ALTER TABLE "comic_issues" DROP COLUMN "lockedFields";

-- The wire form of a `lockedFields` array: every name is a manual value, locked.
CREATE FUNCTION locked_sources(names text[]) RETURNS jsonb LANGUAGE sql IMMUTABLE AS $$
  SELECT COALESCE(jsonb_object_agg(n, jsonb_build_object('provider', NULL, 'locked', true)), '{}'::jsonb)
  FROM unnest(names) n
$$;
