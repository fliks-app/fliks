-- Library colors become the server accent presets; theme role names map to the closest one.
-- A library orders its providers per media kind instead of pinning one for all of them.
ALTER TABLE "libraries" ADD COLUMN "providerOrder" jsonb NOT NULL DEFAULT '{}';

ALTER TABLE "libraries" DISABLE TRIGGER set_updated_at;
UPDATE "libraries" SET color = CASE color
    WHEN 'secondary' THEN 'pink'
    WHEN 'accent' THEN 'teal'
    WHEN 'info' THEN 'blue'
    WHEN 'success' THEN 'green'
    WHEN 'warning' THEN 'yellow'
    WHEN 'error' THEN 'red'
END
WHERE color IN ('secondary', 'accent', 'info', 'success', 'warning', 'error');

UPDATE "libraries" l SET "providerOrder" = (
    SELECT COALESCE(jsonb_object_agg(k, jsonb_build_array(l."preferredProvider")), '{}')
    FROM jsonb_array_elements_text(l."mediaTypes") AS k
)
WHERE l."preferredProvider" IS NOT NULL AND l."preferredProvider" <> '';
ALTER TABLE "libraries" ENABLE TRIGGER set_updated_at;

ALTER TABLE "libraries" DROP COLUMN "preferredProvider";
