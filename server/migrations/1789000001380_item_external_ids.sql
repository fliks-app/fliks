CREATE TABLE "item_external_ids" (
  "itemId" integer NOT NULL REFERENCES "items" ("id") ON DELETE CASCADE,
  "provider" text NOT NULL CHECK ("provider" IN ('tmdb', 'tvdb', 'imdb')),
  "value" text NOT NULL,
  PRIMARY KEY ("itemId", "provider")
);
CREATE INDEX "IDX_item_external_ids_value" ON "item_external_ids" ("provider", "value");
