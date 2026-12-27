ALTER TABLE playlists ADD COLUMN queue text CHECK (queue IN ('video'));
CREATE UNIQUE INDEX playlists_owner_queue_key ON playlists ("ownerId", queue) WHERE queue IS NOT NULL;

-- A later episode of a file that holds several has no file to open on: only the first one is playable.
CREATE FUNCTION item_playable(item integer) RETURNS boolean
LANGUAGE sql STABLE PARALLEL SAFE AS $$
  SELECT EXISTS (SELECT 1 FROM item_parts p JOIN items e ON e.id = p."itemId"
    WHERE p."itemId" = item AND NOT EXISTS (SELECT 1 FROM item_parts q JOIN items j ON j.id = q."itemId"
      WHERE q."mediaFileId" = p."mediaFileId" AND j."number" < e."number"))
$$;
