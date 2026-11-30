-- One `collection` field for every kind: a book's `series` field source (and lock) becomes `collection`.
-- media_field_sources has no updatedAt trigger, so the rename bumps nothing.
DELETE FROM "media_field_sources" s
 WHERE s."field" = 'series'
   AND EXISTS (SELECT 1 FROM "media_field_sources" c
                WHERE c."mediaId" = s."mediaId" AND c."field" = 'collection');
UPDATE "media_field_sources" SET "field" = 'collection' WHERE "field" = 'series';
