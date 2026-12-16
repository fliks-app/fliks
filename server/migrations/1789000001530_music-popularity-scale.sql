-- Popularity is 0 to 100 for every provider: a stored listen count becomes 12.5 * log10(count + 1), capped.
UPDATE "track_details" SET "popularity" = LEAST(100, 12.5 * log("popularity" + 1)) WHERE "popularity" IS NOT NULL;
ALTER TABLE "track_details" DROP CONSTRAINT "CK_track_details_popularity",
  ADD CONSTRAINT "CK_track_details_popularity" CHECK ("popularity" BETWEEN 0 AND 100);

-- The bounds of a smart playlist's popularity criterion follow.
ALTER TABLE "playlists" DISABLE TRIGGER set_updated_at;
UPDATE "playlists" p SET "rules" = jsonb_set(p."rules", '{criteria}', (
  SELECT jsonb_agg(CASE WHEN c->>'type' = 'popularity' THEN
      c || jsonb_strip_nulls(jsonb_build_object(
        'min', CASE WHEN jsonb_typeof(c->'min') = 'number'
                    THEN LEAST(100, 12.5 * log(GREATEST(0, (c->>'min')::float8) + 1)) END,
        'max', CASE WHEN jsonb_typeof(c->'max') = 'number'
                    THEN LEAST(100, 12.5 * log(GREATEST(0, (c->>'max')::float8) + 1)) END))
    ELSE c END ORDER BY ord)
  FROM jsonb_array_elements(p."rules"->'criteria') WITH ORDINALITY AS t(c, ord)))
WHERE jsonb_typeof(p."rules"->'criteria') = 'array'
  AND EXISTS (SELECT 1 FROM jsonb_array_elements(p."rules"->'criteria') c WHERE c->>'type' = 'popularity');
ALTER TABLE "playlists" ENABLE TRIGGER set_updated_at;
