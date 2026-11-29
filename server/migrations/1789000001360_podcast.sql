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
