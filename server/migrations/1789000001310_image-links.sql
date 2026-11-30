-- Keyless image URLs are accepted for 30 days on an upgrade (a database with users); a fresh install has no
-- outdated app and no grace.
INSERT INTO "app_settings" ("key", "value")
SELECT 'images.keyless_until', to_char((now() + interval '30 days') AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')
 WHERE EXISTS (SELECT 1 FROM "users")
ON CONFLICT ("key") DO NOTHING;

-- Anonymous keyless hits per day, agent and outcome; no address and no user.
CREATE TABLE "image_keyless_hits" (
  "day" date NOT NULL,
  "agent" text NOT NULL,
  "served" boolean NOT NULL,
  "hits" bigint NOT NULL,
  "lastAt" timestamptz NOT NULL,
  CONSTRAINT "PK_image_keyless_hits" PRIMARY KEY ("day", "agent", "served")
);
