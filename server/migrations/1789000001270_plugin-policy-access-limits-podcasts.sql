-- Per-plugin update policy (plugins.md rule 29) replaces the global `plugins.auto_update` setting; branding takes over `server_name`.
CREATE TYPE "plugin_packages_update_policy_enum" AS ENUM ('auto', 'ask', 'never');
ALTER TABLE "plugin_packages"
  ADD COLUMN "updatePolicy" "plugin_packages_update_policy_enum" NOT NULL DEFAULT 'auto';
ALTER TABLE "plugin_packages" DISABLE TRIGGER set_updated_at;
UPDATE "plugin_packages" SET "updatePolicy" = 'ask'
  WHERE EXISTS (SELECT 1 FROM "app_settings" WHERE "key" = 'plugins.auto_update' AND "value" = 'false');
ALTER TABLE "plugin_packages" ENABLE TRIGGER set_updated_at;
DELETE FROM "app_settings" WHERE "key" = 'plugins.auto_update';

-- The unused `server_name` setting becomes the branding name.
INSERT INTO "app_settings" ("key", "value")
  SELECT 'branding.server_name', "value" FROM "app_settings" WHERE "key" = 'server_name' AND "value" <> ''
  ON CONFLICT ("key") DO NOTHING;
DELETE FROM "app_settings" WHERE "key" = 'server_name';

-- Per-user consent of the watched sync plugins (plugins.md rule 81), and the origin of a history row.
CREATE TABLE "plugin_user_links" (
  "pluginId" text NOT NULL,
  "userId" integer NOT NULL REFERENCES "users"("id") ON DELETE CASCADE,
  "linkedAt" timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT "PK_plugin_user_links" PRIMARY KEY ("pluginId", "userId")
);
CREATE INDEX "IDX_plugin_user_links_userId" ON "plugin_user_links" ("userId");

ALTER TABLE "playback_history" ADD COLUMN "source" text;
CREATE INDEX "IDX_playback_history_core_user_id" ON "playback_history" ("userId", "id") WHERE "source" IS NULL;

-- The age rating of a movie or series (years, 0 = all ages), NULL when unrated; read by `media_visible`
ALTER TABLE media ADD COLUMN "ageRating" smallint;

-- The one visibility predicate (`libraries.md` rules 30-34): library grant, then the age limit of movies and
-- series. NULL `max_age` means no limit; not STRICT, so a NULL argument never turns the result into NULL.
CREATE FUNCTION media_visible(lib int, kind text, age smallint, libs int[], max_age smallint, unrated bool)
RETURNS bool LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
  SELECT lib IS NOT NULL AND lib = ANY(coalesce(libs, '{}'))
     AND (max_age IS NULL
          OR kind NOT IN ('movie', 'series')
          OR (age IS NULL AND coalesce(unrated, false))
          OR coalesce(age <= max_age, false))
$$;

-- Row insertion time, distinct from the client-reported "playedAt"; `watched.list` holds back the
-- newest rows until they are older than its tail guard.
ALTER TABLE "playback_history" ADD COLUMN "createdAt" timestamptz;
UPDATE "playback_history" SET "createdAt" = "playedAt";
ALTER TABLE "playback_history" ALTER COLUMN "createdAt" SET DEFAULT now(), ALTER COLUMN "createdAt" SET NOT NULL;

ALTER TYPE "device_token_kind" ADD VALUE IF NOT EXISTS 'abs';

-- The country rating of a movie or series as text; `ageRating` (S0) is its minimum age in years, derived from it
ALTER TABLE media ADD COLUMN "contentRating" text;

-- Access policy (parental controls and playback or download limits): NULL = unlimited on roles, inherit on users
ALTER TABLE roles
  ADD COLUMN "maxStreams" integer CHECK ("maxStreams" >= 1),
  ADD COLUMN "maxTranscodes" integer CHECK ("maxTranscodes" >= 1),
  ADD COLUMN "maxBitrateKbps" integer CHECK ("maxBitrateKbps" >= 1),
  ADD COLUMN "maxHeight" integer CHECK ("maxHeight" >= 1),
  ADD COLUMN "maxAge" smallint CHECK ("maxAge" BETWEEN 0 AND 99),
  ADD COLUMN "downloadsConcurrent" integer CHECK ("downloadsConcurrent" >= 1),
  ADD COLUMN "downloadsPerPeriod" integer CHECK ("downloadsPerPeriod" >= 1),
  ADD COLUMN "downloadPeriodDays" integer CHECK ("downloadPeriodDays" >= 1),
  ADD COLUMN "downloadRateKbps" integer CHECK ("downloadRateKbps" >= 1),
  ADD COLUMN "unratedVisible" boolean NOT NULL DEFAULT false,
  ADD COLUMN "downloadsAllowed" boolean NOT NULL DEFAULT true;

ALTER TABLE users
  ADD COLUMN "maxStreams" integer CHECK ("maxStreams" >= 1),
  ADD COLUMN "maxTranscodes" integer CHECK ("maxTranscodes" >= 1),
  ADD COLUMN "maxBitrateKbps" integer CHECK ("maxBitrateKbps" >= 1),
  ADD COLUMN "maxHeight" integer CHECK ("maxHeight" >= 1),
  ADD COLUMN "maxAge" smallint CHECK ("maxAge" BETWEEN 0 AND 99),
  ADD COLUMN "downloadsConcurrent" integer CHECK ("downloadsConcurrent" >= 1),
  ADD COLUMN "downloadsPerPeriod" integer CHECK ("downloadsPerPeriod" >= 1),
  ADD COLUMN "downloadPeriodDays" integer CHECK ("downloadPeriodDays" >= 1),
  ADD COLUMN "downloadRateKbps" integer CHECK ("downloadRateKbps" >= 1),
  ADD COLUMN "unratedVisible" boolean,
  ADD COLUMN "downloadsAllowed" boolean;

-- A login-issued `abs` row keeps its token sealed, so a later login returns it instead of adding a row
ALTER TABLE "device_tokens" DROP CONSTRAINT "CK_device_tokens_secret",
  ADD CONSTRAINT "CK_device_tokens_secret" CHECK ("secret" IS NULL OR "kind"::text IN ('subsonic', 'abs'));

-- One row per (user, file, period): a file counts once against `downloadsPerPeriod` however often it is fetched
CREATE TABLE download_grants (
  "userId" integer NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  "mediaFileId" integer NOT NULL REFERENCES media_files (id) ON DELETE CASCADE,
  "periodStart" timestamptz NOT NULL,
  PRIMARY KEY ("userId", "mediaFileId", "periodStart")
);
CREATE INDEX "IDX_download_grants_media_file" ON download_grants ("mediaFileId");

-- Kind: `podcast` joins the kinds (a show is a media, an episode an item with an audio file).
ALTER TABLE "media" DROP CONSTRAINT "CK_media_type",
  ADD CONSTRAINT "CK_media_type" CHECK ("type" IN ('movie', 'series', 'book', 'comic', 'album', 'podcast'));
ALTER TABLE "requests" DROP CONSTRAINT "CK_requests_mediaType",
  ADD CONSTRAINT "CK_requests_mediaType" CHECK ("mediaType" IN ('movie', 'series', 'book', 'comic', 'album', 'podcast'));
ALTER TABLE "user_quotas" DROP CONSTRAINT "CK_user_quotas_kind",
  ADD CONSTRAINT "CK_user_quotas_kind" CHECK ("kind" IN ('movie', 'series', 'book', 'comic', 'album', 'podcast'));
ALTER TABLE "cleanup_rules" DROP CONSTRAINT "CK_cleanup_rules_levels",
  ADD CONSTRAINT "CK_cleanup_rules_levels"
    CHECK (cardinality("levels") >= 1
      AND "levels" <@ ARRAY['movie', 'series', 'season', 'episode', 'book', 'comic', 'album', 'podcast']);
ALTER TABLE "account_sessions" DROP CONSTRAINT "account_sessions_kind_check",
  ADD CONSTRAINT "account_sessions_kind_check" CHECK ("kind" IN ('movie', 'series', 'book', 'comic', 'album', 'podcast'));
ALTER TABLE "users" DROP CONSTRAINT "users_sessionKinds_check",
  ADD CONSTRAINT "users_sessionKinds_check"
    CHECK ("sessionKinds" <@ ARRAY['movie', 'series', 'book', 'comic', 'album', 'podcast']::text[]);

-- Show-level detail row (media-details.md rule 12: one details table per kind)
CREATE TABLE "podcast_details" (
  "id" integer NOT NULL DEFAULT nextval('media_details_id_seq'),
  "createdAt" timestamptz NOT NULL DEFAULT now(),
  "updatedAt" timestamptz NOT NULL DEFAULT now(),
  "mediaId" integer NOT NULL,
  "kind" text NOT NULL DEFAULT 'podcast',
  "originalLanguage" text,
  CONSTRAINT "PK_podcast_details" PRIMARY KEY ("id"),
  CONSTRAINT "UQ_podcast_details_media" UNIQUE ("mediaId"),
  CONSTRAINT "CK_podcast_details_kind" CHECK ("kind" = 'podcast'),
  CONSTRAINT "FK_podcast_details_media" FOREIGN KEY ("mediaId", "kind") REFERENCES "media"("id", "type")
    ON DELETE CASCADE ON UPDATE CASCADE
);
CREATE INDEX "IDX_podcast_details_media_kind" ON "podcast_details" ("mediaId", "kind");
CREATE TRIGGER set_updated_at BEFORE UPDATE ON "podcast_details" FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE OR REPLACE FUNCTION media_details_json(media integer) RETURNS jsonb LANGUAGE sql STABLE PARALLEL SAFE AS $$
  SELECT jsonb_build_object('id', d.id, 'createdAt', iso_ms(d."createdAt"), 'updatedAt', iso_ms(d."updatedAt"),
    'budget', d.budget::text, 'revenue', d.revenue::text, 'tagline', d.tagline, 'popularity', d.popularity,
    'voteCount', d."voteCount", 'originalLanguage', d."originalLanguage",
    'productionCountries', d."productionCountries", 'productionCompanies', d."productionCompanies",
    'videos', d.videos, 'keywords', d.keywords)
    FROM movie_details d WHERE d."mediaId" = media
  UNION ALL
  SELECT jsonb_build_object('id', d.id, 'createdAt', iso_ms(d."createdAt"), 'updatedAt', iso_ms(d."updatedAt"),
    'budget', NULL, 'revenue', NULL, 'tagline', d.tagline, 'popularity', d.popularity,
    'voteCount', d."voteCount", 'originalLanguage', d."originalLanguage",
    'productionCountries', d."productionCountries", 'productionCompanies', d."productionCompanies",
    'videos', d.videos, 'keywords', d.keywords)
    FROM series_details d WHERE d."mediaId" = media
  UNION ALL
  SELECT jsonb_build_object('id', d.id, 'createdAt', iso_ms(d."createdAt"), 'updatedAt', iso_ms(d."updatedAt"),
    'budget', NULL, 'revenue', NULL, 'tagline', NULL, 'popularity', NULL,
    'voteCount', NULL, 'originalLanguage', d."originalLanguage",
    'productionCountries', NULL, 'productionCompanies', NULL,
    'videos', NULL, 'keywords', NULL)
    FROM book_details d WHERE d."mediaId" = media
  UNION ALL
  SELECT jsonb_build_object('id', d.id, 'createdAt', iso_ms(d."createdAt"), 'updatedAt', iso_ms(d."updatedAt"),
    'budget', NULL, 'revenue', NULL, 'tagline', NULL, 'popularity', NULL,
    'voteCount', NULL, 'originalLanguage', d."originalLanguage",
    'productionCountries', NULL, 'productionCompanies', NULL,
    'videos', NULL, 'keywords', NULL)
    FROM comic_details d WHERE d."mediaId" = media
  UNION ALL
  SELECT jsonb_build_object('id', d.id, 'createdAt', iso_ms(d."createdAt"), 'updatedAt', iso_ms(d."updatedAt"),
    'budget', NULL, 'revenue', NULL, 'tagline', NULL, 'popularity', d.popularity,
    'voteCount', NULL, 'originalLanguage', d."originalLanguage",
    'productionCountries', NULL, 'productionCompanies', NULL,
    'videos', NULL, 'keywords', NULL)
    FROM album_details d WHERE d."mediaId" = media
  UNION ALL
  SELECT jsonb_build_object('id', d.id, 'createdAt', iso_ms(d."createdAt"), 'updatedAt', iso_ms(d."updatedAt"),
    'budget', NULL, 'revenue', NULL, 'tagline', NULL, 'popularity', NULL,
    'voteCount', NULL, 'originalLanguage', d."originalLanguage",
    'productionCountries', NULL, 'productionCompanies', NULL,
    'videos', NULL, 'keywords', NULL)
    FROM podcast_details d WHERE d."mediaId" = media
  LIMIT 1
$$;

CREATE TABLE "item_external_ids" (
  "itemId" integer NOT NULL REFERENCES "items" ("id") ON DELETE CASCADE,
  "provider" text NOT NULL CHECK ("provider" IN ('tmdb', 'tvdb', 'imdb')),
  "value" text NOT NULL,
  PRIMARY KEY ("itemId", "provider")
);
CREATE INDEX "IDX_item_external_ids_value" ON "item_external_ids" ("provider", "value");

-- Show-level facts, the per-show retention of the cleanup job and the last feed read
ALTER TABLE "podcast_details"
  ADD COLUMN "author" text,
  ADD COLUMN "feedUrl" text,
  ADD COLUMN "keepLast" integer CONSTRAINT "CK_podcast_details_keepLast" CHECK ("keepLast" BETWEEN 1 AND 10000),
  ADD COLUMN "deletePlayed" boolean NOT NULL DEFAULT false,
  ADD COLUMN "refreshedAt" timestamptz;

-- An episode is an item of the show's audio edition; its air date is the day it was published
CREATE TABLE "podcast_episodes" (
  "itemId" integer NOT NULL,
  "mediaId" integer NOT NULL,
  "guid" text CONSTRAINT "CK_podcast_episodes_guid" CHECK ("guid" <> ''),
  "number" integer CONSTRAINT "CK_podcast_episodes_number" CHECK ("number" >= 0),
  "publishedAt" timestamptz,
  "durationSeconds" integer CONSTRAINT "CK_podcast_episodes_duration" CHECK ("durationSeconds" > 0),
  "enclosureUrl" text,
  CONSTRAINT "PK_podcast_episodes" PRIMARY KEY ("itemId"),
  CONSTRAINT "UQ_podcast_episodes_guid" UNIQUE ("mediaId", "guid"),
  CONSTRAINT "FK_podcast_episodes_item" FOREIGN KEY ("itemId", "mediaId") REFERENCES "items"("id", "mediaId") ON DELETE CASCADE
);
CREATE INDEX "IDX_podcast_episodes_item_media" ON "podcast_episodes" ("itemId", "mediaId");
CREATE INDEX "IDX_podcast_episodes_published" ON "podcast_episodes" ("mediaId", "publishedAt" DESC);

