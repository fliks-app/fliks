--
-- PostgreSQL database dump
--


-- Dumped from database version 18.3
-- Dumped by pg_dump version 18.3

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

--
-- Name: pg_trgm; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA public;


--
-- Name: EXTENSION pg_trgm; Type: COMMENT; Schema: -; Owner: -
--

COMMENT ON EXTENSION pg_trgm IS 'text similarity measurement and index searching based on trigrams';


--
-- Name: unaccent; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS unaccent WITH SCHEMA public;


--
-- Name: EXTENSION unaccent; Type: COMMENT; Schema: -; Owner: -
--

COMMENT ON EXTENSION unaccent IS 'text search dictionary that removes accents';


--
-- Name: device_token_kind; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.device_token_kind AS ENUM (
    'opds',
    'kosync',
    'kobo',
    'subsonic',
    'abs'
);


--
-- Name: media_servers_type_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.media_servers_type_enum AS ENUM (
    'local',
    'jellyfin',
    'emby',
    'plex'
);


--
-- Name: media_status_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.media_status_enum AS ENUM (
    'tba',
    'announced',
    'released',
    'ended',
    'continuing',
    'deleted'
);


--
-- Name: playlist_shares_role_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.playlist_shares_role_enum AS ENUM (
    'viewer',
    'editor',
    'administrator'
);


--
-- Name: playlists_visibility_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.playlists_visibility_enum AS ENUM (
    'private',
    'followers',
    'public'
);


--
-- Name: plugin_packages_origin_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.plugin_packages_origin_enum AS ENUM (
    'catalog',
    'manual',
    'bundled'
);


--
-- Name: plugin_packages_status_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.plugin_packages_status_enum AS ENUM (
    'active',
    'failed'
);


--
-- Name: plugin_packages_update_policy_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.plugin_packages_update_policy_enum AS ENUM (
    'auto',
    'ask',
    'never'
);


--
-- Name: requests_kind_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.requests_kind_enum AS ENUM (
    'add',
    'delete'
);


--
-- Name: requests_status_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.requests_status_enum AS ENUM (
    'pending',
    'approved',
    'declined',
    'processing',
    'available',
    'failed',
    'removed'
);


--
-- Name: subtitle_files_providertype_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.subtitle_files_providertype_enum AS ENUM (
    'opensubtitles',
    'subscene',
    'sous_titres_eu',
    'subdl',
    'subsynchro',
    'supersubtitles',
    'whisper',
    'yify',
    'gestdown',
    'embedded',
    'radarr',
    'sonarr',
    'disk',
    'ocr',
    'translated'
);


--
-- Name: subtitle_files_status_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.subtitle_files_status_enum AS ENUM (
    'missing',
    'downloaded',
    'upgraded',
    'synced',
    'failed',
    'embedded',
    'processing'
);


--
-- Name: subtitle_providers_type_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.subtitle_providers_type_enum AS ENUM (
    'opensubtitles',
    'subscene',
    'sous_titres_eu',
    'subdl',
    'subsynchro',
    'supersubtitles',
    'whisper',
    'yify',
    'gestdown',
    'embedded',
    'radarr',
    'sonarr',
    'disk',
    'ocr',
    'translated'
);


--
-- Name: translation_providers_engine_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.translation_providers_engine_enum AS ENUM (
    'gemini',
    'openai',
    'libretranslate'
);


--
-- Name: user_follows_status_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.user_follows_status_enum AS ENUM (
    'pending',
    'accepted'
);


--
-- Name: users_mediaservertype_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.users_mediaservertype_enum AS ENUM (
    'local',
    'jellyfin',
    'emby',
    'plex'
);


--
-- Name: users_profilevisibility_enum; Type: TYPE; Schema: public; Owner: -
--

CREATE TYPE public.users_profilevisibility_enum AS ENUM (
    'public',
    'private'
);


--
-- Name: cancel_jobs_of_media_file(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.cancel_jobs_of_media_file() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  UPDATE "jobs"
     SET "state" = 'cancelled',
         "error" = '{"class":"cancelled","message":"media file moved or deleted"}'::jsonb,
         "finishedAt" = now(), "updatedAt" = now()
   WHERE "mediaFileId" = OLD."id" AND "state" IN ('queued', 'leased', 'staged');
  RETURN CASE TG_OP WHEN 'DELETE' THEN OLD ELSE NEW END;
END $$;


--
-- Name: comic_part(integer, integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.comic_part(item integer, uid integer) RETURNS integer
    LANGUAGE sql STABLE PARALLEL SAFE
    AS $$
  SELECT ip."mediaFileId" FROM item_parts ip
    LEFT JOIN playback_states ps ON ps."itemId" = ip."itemId" AND ps."userId" = uid
   WHERE ip."itemId" = item
   ORDER BY (ip."mediaFileId" = ps."mediaFileId") DESC NULLS LAST, (ip.version = ps.version) DESC NULLS LAST,
            ip.version DESC, ip.position, ip."mediaFileId"
   LIMIT 1
$$;


--
-- Name: f_unaccent(text); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.f_unaccent(text) RETURNS text
    LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    AS $_$
  SELECT public.unaccent('public.unaccent', $1) $_$;


--
-- Name: image_any_keyed(text[]); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.image_any_keyed(raw text[]) RETURNS boolean
    LANGUAGE sql IMMUTABLE PARALLEL SAFE
    AS $$
SELECT EXISTS (SELECT 1 FROM unnest(raw) u WHERE public."image_is_keyed"(u))
$$;


--
-- Name: image_is_keyed(text); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.image_is_keyed(raw text) RETURNS boolean
    LANGUAGE sql IMMUTABLE PARALLEL SAFE
    AS $$
SELECT COALESCE(raw LIKE '/api/images/%'
  AND CASE split_part(split_part(raw, '?', 1), '/', 4)
        WHEN 'media' THEN split_part(split_part(raw, '?', 1), '/', 7) <> ''
        WHEN 'request' THEN split_part(split_part(raw, '?', 1), '/', 7) <> ''
        WHEN 'remote' THEN split_part(split_part(raw, '?', 1), '/', 5) <> ''
        WHEN 'person' THEN split_part(split_part(raw, '?', 1), '/', 6) <> ''
        WHEN 'episode' THEN split_part(split_part(raw, '?', 1), '/', 6) <> ''
        WHEN 'season' THEN split_part(split_part(raw, '?', 1), '/', 6) <> ''
        WHEN 'user' THEN split_part(split_part(raw, '?', 1), '/', 6) <> ''
        WHEN 'party' THEN split_part(split_part(raw, '?', 1), '/', 6) <> ''
        WHEN 'branding' THEN split_part(split_part(raw, '?', 1), '/', 6) <> ''
        ELSE false
      END, false)
$$;


--
-- Name: image_key(text); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.image_key(ident text) RETURNS text
    LANGUAGE sql STABLE PARALLEL SAFE
    AS $$
SELECT translate(rtrim(encode(substr(sha256(opad || sha256(ipad || convert_to(ident, 'UTF8'))), 1, 16), 'base64'), '='), '+/', '-_')
  FROM public."image_keys" WHERE purpose = 'image' ORDER BY generation DESC LIMIT 1
$$;


--
-- Name: image_url(text); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.image_url(raw text) RETURNS text
    LANGUAGE sql STABLE PARALLEL SAFE
    AS $$
SELECT CASE
  WHEN raw IS NULL THEN NULL
  WHEN raw LIKE 'http://%' OR raw LIKE 'https://%' THEN '/api/images/remote/' || public."image_key"('remote/' || raw) || '/'
        || translate(replace(rtrim(encode(convert_to(raw, 'UTF8'), 'base64'), '='), E'\n', ''), '+/', '-_')
  WHEN raw NOT LIKE '/api/images/%' OR split_part(split_part(raw, '?', 1), '/', 5) = '' THEN raw
  WHEN split_part(split_part(raw, '?', 1), '/', 4) IN ('media', 'request') THEN
    CASE WHEN split_part(split_part(raw, '?', 1), '/', 7) <> '' THEN raw
         ELSE '/api/images/' || split_part(split_part(raw, '?', 1), '/', 4) || '/' || split_part(split_part(raw, '?', 1), '/', 5) || '/'
              || COALESCE(NULLIF(split_part(split_part(raw, '?', 1), '/', 6), ''), 'poster') || '/'
              || public."image_key"(split_part(split_part(raw, '?', 1), '/', 4) || '/' || split_part(split_part(raw, '?', 1), '/', 5))
              || substr(raw, length(split_part(raw, '?', 1)) + 1) END
  WHEN split_part(split_part(raw, '?', 1), '/', 4) IN ('person', 'episode', 'season', 'user', 'party', 'branding') THEN
    CASE WHEN split_part(split_part(raw, '?', 1), '/', 6) <> '' THEN raw
         ELSE '/api/images/' || split_part(split_part(raw, '?', 1), '/', 4) || '/' || split_part(split_part(raw, '?', 1), '/', 5) || '/'
              || public."image_key"(split_part(split_part(raw, '?', 1), '/', 4) || '/' || split_part(split_part(raw, '?', 1), '/', 5))
              || substr(raw, length(split_part(raw, '?', 1)) + 1) END
  ELSE raw
END
$$;


--
-- Name: image_urls(text[]); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.image_urls(raw text[]) RETURNS text[]
    LANGUAGE sql STABLE PARALLEL SAFE
    AS $$
SELECT CASE WHEN raw IS NULL THEN NULL
            ELSE ARRAY(SELECT public."image_url"(u) FROM unnest(raw) WITH ORDINALITY AS t(u, n) ORDER BY n)
       END
$$;


--
-- Name: iso_ms(timestamp without time zone); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.iso_ms(timestamp without time zone) RETURNS text
    LANGUAGE sql STABLE PARALLEL SAFE
    AS $_$
  SELECT to_char($1, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
$_$;


--
-- Name: iso_ms(timestamp with time zone); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.iso_ms(timestamp with time zone) RETURNS text
    LANGUAGE sql STABLE PARALLEL SAFE
    AS $_$
  SELECT to_char($1 AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')
$_$;


--
-- Name: item_groups_sync_delete(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.item_groups_sync_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  PERFORM sync_series_monitored((SELECT array_agg(DISTINCT "mediaId") FROM old_rows WHERE "mediaId" IS NOT NULL));
  RETURN NULL;
END $$;


--
-- Name: item_groups_sync_insert(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.item_groups_sync_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  PERFORM sync_series_monitored((SELECT array_agg(DISTINCT "mediaId") FROM new_rows WHERE "mediaId" IS NOT NULL));
  RETURN NULL;
END $$;


--
-- Name: item_groups_sync_update(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.item_groups_sync_update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  PERFORM sync_series_monitored((SELECT array_agg(DISTINCT n."mediaId") FROM new_rows n JOIN old_rows o USING (id)
    WHERE n."mediaId" IS NOT NULL AND (n.monitored IS DISTINCT FROM o.monitored OR n."number" IS DISTINCT FROM o."number")));
  RETURN NULL;
END $$;


--
-- Name: item_of(integer, integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.item_of(media integer, episode integer) RETURNS integer
    LANGUAGE sql STABLE PARALLEL SAFE
    AS $$
  SELECT CASE WHEN episode IS NULL
    THEN (SELECT min(id) FROM items WHERE "mediaId" = media AND "groupId" IS NULL HAVING count(*) = 1)
    ELSE (SELECT id FROM items WHERE id = episode AND "mediaId" = media) END
$$;


--
-- Name: item_parts_chapters(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.item_parts_chapters() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  INSERT INTO "item_markers" ("itemId", "mediaFileId", "kind", "startSeconds", "endSeconds", "title")
  SELECT NEW."itemId", NEW."mediaFileId", 'chapter', c.start_s, c.end_s, c.title
    FROM "media_files" f, probe_chapters(f."streamInfo") c
   WHERE f."id" = NEW."mediaFileId" ORDER BY c.n;
  RETURN NULL;
END $$;


--
-- Name: item_version_aliases_drop(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.item_version_aliases_drop() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  DELETE FROM "item_version_aliases" a WHERE a."itemId" = OLD."itemId" AND a."toVersion" = OLD."version"
    AND NOT EXISTS (SELECT 1 FROM "item_parts" p WHERE p."itemId" = OLD."itemId" AND p."version" = OLD."version");
  RETURN NULL;
END $$;


--
-- Name: items_track_search_text(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.items_track_search_text() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  UPDATE track_details SET "searchText" = track_search_text("itemId", label)
   WHERE "itemId" = NEW.id AND "searchText" IS DISTINCT FROM track_search_text("itemId", label);
  RETURN NULL;
END $$;


--
-- Name: locked_sources(text[]); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.locked_sources(names text[]) RETURNS jsonb
    LANGUAGE sql IMMUTABLE
    AS $$
  SELECT COALESCE(jsonb_object_agg(n, jsonb_build_object('provider', NULL, 'locked', true)), '{}'::jsonb)
  FROM unnest(names) n
$$;


--
-- Name: media_credits_sort_creator(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.media_credits_sort_creator() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF TG_OP <> 'INSERT' THEN PERFORM refresh_media_sort_creator(OLD."mediaId"); END IF;
  IF TG_OP <> 'DELETE' THEN PERFORM refresh_media_sort_creator(NEW."mediaId"); END IF;
  RETURN NULL;
END $$;


--
-- Name: media_details_json(integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.media_details_json(media integer) RETURNS jsonb
    LANGUAGE sql STABLE PARALLEL SAFE
    AS $$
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


--
-- Name: media_files_chapters(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.media_files_chapters() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  DELETE FROM "item_markers" WHERE "mediaFileId" = NEW."id" AND "kind" = 'chapter';
  INSERT INTO "item_markers" ("itemId", "mediaFileId", "kind", "startSeconds", "endSeconds", "title")
  SELECT p."itemId", p."mediaFileId", 'chapter', c.start_s, c.end_s, c.title
    FROM "item_parts" p, probe_chapters(NEW."streamInfo") c
   WHERE p."mediaFileId" = NEW."id" ORDER BY p."itemId", c.n;
  RETURN NULL;
END $$;


--
-- Name: media_files_last_added(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.media_files_last_added() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    UPDATE media SET "lastFileAddedAt" = NEW."createdAt"
     WHERE id = NEW."mediaId" AND ("lastFileAddedAt" IS NULL OR "lastFileAddedAt" < NEW."createdAt");
  ELSE
    PERFORM refresh_media_last_file_added(OLD."mediaId");
    IF TG_OP = 'UPDATE' AND NEW."mediaId" IS DISTINCT FROM OLD."mediaId" THEN
      PERFORM refresh_media_last_file_added(NEW."mediaId");
    END IF;
  END IF;
  RETURN NULL;
END $$;


--
-- Name: media_search_vector(text, text, jsonb, text); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.media_search_vector(title text, original text, alternatives jsonb, overview text) RETURNS tsvector
    LANGUAGE sql IMMUTABLE
    AS $$
  SELECT setweight(to_tsvector('simple', f_unaccent(COALESCE(title, ''))), 'A') ||
    setweight(to_tsvector('simple', f_unaccent(COALESCE(original, ''))), 'B') ||
    setweight(to_tsvector('simple', f_unaccent(COALESCE(
      CASE WHEN jsonb_typeof(alternatives) = 'array'
           THEN (SELECT string_agg(t, ' ') FROM jsonb_array_elements_text(alternatives) t) END, ''))), 'B') ||
    setweight(to_tsvector('french', f_unaccent(COALESCE(overview, ''))), 'C') $$;


--
-- Name: media_search_vector_update(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.media_search_vector_update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  NEW."searchVector" := media_search_vector(NEW.title, NEW."originalTitle", NEW."alternativeTitles", NEW.overview);
  RETURN NEW;
END $$;


--
-- Name: media_series_monitored(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.media_series_monitored() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE derived boolean;
BEGIN
  IF TG_OP = 'INSERT' THEN
    NEW.monitored := NEW."monitorNewSeasons";
  ELSE
    derived := series_monitoring(NEW.id, NEW."monitorNewSeasons") <> 'none';
    IF NEW."monitorNewSeasons" IS DISTINCT FROM OLD."monitorNewSeasons" OR OLD."type" <> 'series' THEN
      NEW.monitored := derived;
    ELSIF NEW.monitored IS DISTINCT FROM OLD.monitored AND NEW.monitored IS DISTINCT FROM derived THEN
      RAISE EXCEPTION 'media.monitored of series % is derived from its seasons', NEW.id;
    END IF;
  END IF;
  RETURN NEW;
END $$;


--
-- Name: media_set_updated_at(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.media_set_updated_at() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  derived text[] := CASE WHEN NEW."type" = 'series' THEN ARRAY['sortCreator', 'lastFileAddedAt', 'monitored']
                         ELSE ARRAY['sortCreator', 'lastFileAddedAt'] END;
BEGIN
  IF NEW."updatedAt" IS NOT DISTINCT FROM OLD."updatedAt"
     AND NOT ((NEW."sortCreator" IS DISTINCT FROM OLD."sortCreator"
               OR NEW."lastFileAddedAt" IS DISTINCT FROM OLD."lastFileAddedAt"
               OR (NEW."type" = 'series' AND NEW.monitored IS DISTINCT FROM OLD.monitored))
              AND to_jsonb(NEW) - derived = to_jsonb(OLD) - derived) THEN
    NEW."updatedAt" = now();
  END IF;
  RETURN NEW;
END $$;


--
-- Name: media_sort_creator(integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.media_sort_creator(media integer) RETURNS text
    LANGUAGE sql STABLE
    AS $$
  SELECT COALESCE(p."sortName", p.name) FROM media_credits c JOIN persons p ON p.id = c."personId"
   WHERE c."mediaId" = media AND c.role = 'author' AND c."editionId" IS NULL
   ORDER BY c.position, c.id LIMIT 1 $$;


--
-- Name: media_visible(integer, text, smallint, integer[], smallint, boolean); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.media_visible(lib integer, kind text, age smallint, libs integer[], max_age smallint, unrated boolean) RETURNS boolean
    LANGUAGE sql IMMUTABLE PARALLEL SAFE
    AS $$
  SELECT lib IS NOT NULL AND lib = ANY(coalesce(libs, '{}'))
     AND (max_age IS NULL
          OR kind NOT IN ('movie', 'series')
          OR (age IS NULL AND coalesce(unrated, false))
          OR coalesce(age <= max_age, false))
$$;


--
-- Name: name_key(text); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.name_key(t text) RETURNS text
    LANGUAGE sql IMMUTABLE PARALLEL SAFE
    AS $$
  SELECT string_agg(w, ' ' ORDER BY w)
  FROM regexp_split_to_table(
    replace(replace(lower(regexp_replace(normalize(t, NFD), '[\u0300-\u036f]', '', 'g')), 'œ', 'oe'), 'æ', 'ae'),
    '[[:space:][:punct:]]+') AS w
  WHERE w <> ''
$$;


--
-- Name: persons_search_vector_update(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.persons_search_vector_update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  NEW."searchVector" := to_tsvector('simple', f_unaccent(NEW.name || ' ' || COALESCE(NEW."sortName", '')));
  RETURN NEW;
END $$;


--
-- Name: persons_sort_creator(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.persons_sort_creator() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE m integer;
BEGIN
  FOR m IN SELECT id FROM media
            WHERE id IN (SELECT "mediaId" FROM media_credits
                          WHERE "personId" = NEW.id AND role = 'author' AND "editionId" IS NULL)
            ORDER BY id FOR UPDATE LOOP
    PERFORM refresh_media_sort_creator(m);
  END LOOP;
  RETURN NULL;
END $$;


--
-- Name: persons_track_search_text(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.persons_track_search_text() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  PERFORM refresh_track_search_text(a."mediaId")
     FROM (SELECT DISTINCT "mediaId" FROM media_credits WHERE "personId" = NEW.id AND role = 'artist') a;
  RETURN NULL;
END $$;


--
-- Name: playback_states_version(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.playback_states_version() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF NEW."mediaFileId" IS NOT NULL THEN
    NEW."version" := COALESCE((SELECT p."version" FROM item_parts p
                                WHERE p."itemId" = NEW."itemId" AND p."mediaFileId" = NEW."mediaFileId"),
                              NEW."version");
  END IF;
  RETURN NEW;
END $$;


--
-- Name: probe_chapters(jsonb); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.probe_chapters(info jsonb) RETURNS TABLE(n bigint, start_s double precision, end_s double precision, title text)
    LANGUAGE sql IMMUTABLE PARALLEL SAFE
    AS $$
  SELECT c.n, (c.v->>'startSeconds')::float8, (c.v->>'endSeconds')::float8, c.v->>'title'
    FROM jsonb_array_elements(CASE WHEN jsonb_typeof(info->'chapters') = 'array'
                                   THEN info->'chapters' ELSE '[]'::jsonb END) WITH ORDINALITY AS c(v, n)
   WHERE jsonb_typeof(c.v->'startSeconds') = 'number' AND jsonb_typeof(c.v->'endSeconds') = 'number'
     AND (c.v->>'startSeconds')::float8 >= 0
     AND (c.v->>'endSeconds')::float8 > (c.v->>'startSeconds')::float8
$$;


--
-- Name: refresh_media_last_file_added(integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.refresh_media_last_file_added(target integer) RETURNS void
    LANGUAGE sql
    AS $$
  UPDATE media SET "lastFileAddedAt" = f.added
    FROM (SELECT MAX("createdAt") AS added FROM media_files WHERE "mediaId" = target) f
   WHERE media.id = target AND media."lastFileAddedAt" IS DISTINCT FROM f.added $$;


--
-- Name: refresh_media_sort_creator(integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.refresh_media_sort_creator(m integer) RETURNS void
    LANGUAGE sql
    AS $$
  UPDATE media SET "sortCreator" = media_sort_creator(m)
   WHERE id = m AND "sortCreator" IS DISTINCT FROM media_sort_creator(m) $$;


--
-- Name: refresh_track_search_text(integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.refresh_track_search_text(album integer) RETURNS void
    LANGUAGE sql
    AS $$
  UPDATE track_details SET "searchText" = track_search_text("itemId", label)
   WHERE "mediaId" = album AND "searchText" IS DISTINCT FROM track_search_text("itemId", label) $$;


--
-- Name: series_monitoring(integer, boolean); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.series_monitoring(media_id integer, policy boolean) RETURNS text
    LANGUAGE sql STABLE
    AS $$
  SELECT CASE
    WHEN NOT EXISTS (SELECT 1 FROM item_groups WHERE "mediaId" = media_id AND "number" > 0) THEN
      CASE WHEN EXISTS (SELECT 1 FROM item_groups WHERE "mediaId" = media_id AND "number" = 0 AND monitored) THEN 'partial'
           WHEN policy THEN 'all' ELSE 'none' END
    WHEN NOT EXISTS (SELECT 1 FROM item_groups WHERE "mediaId" = media_id AND monitored) THEN 'none'
    WHEN NOT EXISTS (SELECT 1 FROM item_groups WHERE "mediaId" = media_id AND "number" > 0 AND NOT monitored) THEN 'all'
    ELSE 'partial'
  END $$;


--
-- Name: session_is_live(integer, timestamp with time zone); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.session_is_live(p_session integer, p_at timestamp with time zone) RETURNS boolean
    LANGUAGE sql STABLE
    AS $$
  SELECT EXISTS (
    SELECT 1 FROM sessions s JOIN refresh_tokens t ON t."sessionId" = s.id
    WHERE s.id = p_session AND s."revokedAt" IS NULL AND t."revokedAt" IS NULL AND t."expiresAt" > p_at)
$$;


--
-- Name: set_updated_at(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.set_updated_at() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF NEW."updatedAt" IS NOT DISTINCT FROM OLD."updatedAt" THEN
    NEW."updatedAt" = now();
  END IF;
  RETURN NEW;
END $$;


--
-- Name: sync_series_monitored(integer[]); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.sync_series_monitored(ids integer[]) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
  PERFORM 1 FROM media WHERE id = ANY(ids) AND "type" = 'series' ORDER BY id FOR NO KEY UPDATE;
  UPDATE media SET monitored = series_monitoring(id, "monitorNewSeasons") <> 'none'
   WHERE id = ANY(ids) AND "type" = 'series'
     AND monitored IS DISTINCT FROM (series_monitoring(id, "monitorNewSeasons") <> 'none');
END $$;


--
-- Name: track_details_search_text(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.track_details_search_text() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  NEW."searchText" := track_search_text(NEW."itemId", NEW.label);
  RETURN NEW;
END $$;


--
-- Name: track_file(integer); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.track_file(item integer) RETURNS integer
    LANGUAGE sql STABLE PARALLEL SAFE
    AS $$
  SELECT COALESCE(
    (SELECT p."mediaFileId" FROM item_parts p WHERE p."itemId" = item ORDER BY p.version DESC, p.position LIMIT 1),
    (SELECT p."mediaFileId" FROM track_details me JOIN media mm ON mm.id = me."mediaId"
       JOIN track_details o ON o."recordingMbid" = me."recordingMbid" AND o."mediaId" <> me."mediaId"
       JOIN media om ON om.id = o."mediaId" AND om."libraryId" IS NOT DISTINCT FROM mm."libraryId"
       JOIN item_parts p ON p."itemId" = o."itemId"
      WHERE me."itemId" = item
      ORDER BY om.id, o."itemId", p.version DESC, p.position LIMIT 1),
    (SELECT p."mediaFileId" FROM track_details me JOIN media mm ON mm.id = me."mediaId"
       JOIN track_details o ON o.isrc = me.isrc AND o."mediaId" <> me."mediaId"
         AND (o."recordingMbid" IS NULL OR me."recordingMbid" IS NULL)
       JOIN media om ON om.id = o."mediaId" AND om."libraryId" IS NOT DISTINCT FROM mm."libraryId"
       JOIN item_parts p ON p."itemId" = o."itemId"
      WHERE me."itemId" = item
      ORDER BY om.id, o."itemId", p.version DESC, p.position LIMIT 1))
$$;


--
-- Name: track_search_text(integer, text); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.track_search_text(track_item integer, track_label text) RETURNS text
    LANGUAGE sql STABLE
    AS $$
  SELECT f_unaccent(COALESCE(i.title, track_label, '') || ' ' || m.title || ' ' || COALESCE((SELECT string_agg(p.name, ' ' ORDER BY mc.position)
      FROM media_credits mc JOIN persons p ON p.id = mc."personId" WHERE mc."mediaId" = m.id AND mc.role = 'artist'), ''))
    FROM items i JOIN media m ON m.id = i."mediaId" WHERE i.id = track_item $$;


--
-- Name: track_search_text_refresh(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.track_search_text_refresh() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  IF TG_TABLE_NAME = 'media' THEN
    PERFORM refresh_track_search_text(NEW.id);
    RETURN NULL;
  END IF;
  IF TG_OP <> 'INSERT' THEN PERFORM refresh_track_search_text(OLD."mediaId"); END IF;
  IF TG_OP = 'INSERT' OR (TG_OP = 'UPDATE' AND NEW."mediaId" IS DISTINCT FROM OLD."mediaId") THEN
    PERFORM refresh_track_search_text(NEW."mediaId");
  END IF;
  RETURN NULL;
END $$;


--
-- Name: works_search_vector_update(); Type: FUNCTION; Schema: public; Owner: -
--

CREATE FUNCTION public.works_search_vector_update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
  NEW."searchVector" := to_tsvector('simple', f_unaccent(NEW.title));
  RETURN NEW;
END $$;


SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: _sqlx_migrations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public._sqlx_migrations (
    version bigint NOT NULL,
    description text NOT NULL,
    installed_on timestamp with time zone DEFAULT now() NOT NULL,
    success boolean NOT NULL,
    checksum bytea NOT NULL,
    execution_time bigint NOT NULL
);


--
-- Name: account_sessions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.account_sessions (
    "userId" integer NOT NULL,
    "sessionId" text NOT NULL,
    epoch bigint NOT NULL,
    "itemId" integer NOT NULL,
    "mediaFileId" integer,
    kind text NOT NULL,
    state text NOT NULL,
    "positionSeconds" double precision NOT NULL,
    "durationSeconds" double precision,
    "ownerTargetId" text,
    "ownerDeviceName" text,
    "ownerFormFactor" text,
    queue jsonb,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT account_sessions_kind_check CHECK ((kind = ANY (ARRAY['movie'::text, 'series'::text, 'book'::text, 'comic'::text, 'album'::text, 'podcast'::text]))),
    CONSTRAINT account_sessions_state_check CHECK ((state = ANY (ARRAY['playing'::text, 'paused'::text, 'buffering'::text, 'parked'::text])))
);


--
-- Name: acquisition_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.acquisition_events (
    id integer NOT NULL,
    "mediaId" integer NOT NULL,
    "groupId" integer,
    "itemId" integer,
    family text,
    language text DEFAULT ''::text NOT NULL,
    at timestamp with time zone DEFAULT now() NOT NULL,
    kind text NOT NULL,
    "queueId" integer,
    data jsonb DEFAULT '{}'::jsonb NOT NULL,
    repeat integer DEFAULT 1 NOT NULL,
    "lastAt" timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT "CK_acquisition_events_kind" CHECK ((kind = ANY (ARRAY['search'::text, 'grabbed'::text, 'started'::text, 'stalled'::text, 'downloaded'::text, 'import_failed'::text, 'imported'::text, 'failed'::text, 'removed'::text, 'retry_import'::text, 'manual_import'::text, 'blocklisted'::text])))
);


--
-- Name: acquisition_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.acquisition_events_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: acquisition_events_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.acquisition_events_id_seq OWNED BY public.acquisition_events.id;


--
-- Name: acquisition_queue; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.acquisition_queue (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "finishedAt" timestamp with time zone,
    "deletedAt" timestamp with time zone,
    "pluginId" text NOT NULL,
    ref text NOT NULL,
    "mediaId" integer NOT NULL,
    season integer,
    episode integer,
    "itemIds" integer[],
    "sourceId" text NOT NULL,
    "sourceName" text NOT NULL,
    title text NOT NULL,
    quality text NOT NULL,
    method text NOT NULL,
    "infoUrl" text,
    state text NOT NULL,
    progress double precision DEFAULT 0 NOT NULL,
    size bigint,
    "bytesPerSecond" double precision,
    eta double precision,
    error text,
    family text,
    language text,
    CONSTRAINT "CK_acquisition_queue_closed" CHECK ((("finishedAt" IS NULL) = (state = ANY (ARRAY['queued'::text, 'active'::text, 'stalled'::text, 'paused'::text, 'importing'::text, 'import_failed'::text])))),
    CONSTRAINT "CK_acquisition_queue_deleted" CHECK ((("deletedAt" IS NULL) OR ("finishedAt" IS NOT NULL))),
    CONSTRAINT "CK_acquisition_queue_method" CHECK ((method = ANY (ARRAY['manual'::text, 'auto'::text, 'rss'::text]))),
    CONSTRAINT "CK_acquisition_queue_state" CHECK ((state = ANY (ARRAY['queued'::text, 'active'::text, 'stalled'::text, 'paused'::text, 'importing'::text, 'import_failed'::text, 'imported'::text, 'failed'::text, 'removed'::text])))
);


--
-- Name: acquisition_queue_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.acquisition_queue_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: acquisition_queue_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.acquisition_queue_id_seq OWNED BY public.acquisition_queue.id;


--
-- Name: movie_details; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.movie_details (
    id integer CONSTRAINT media_metadata_id_not_null NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() CONSTRAINT "media_metadata_createdAt_not_null" NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() CONSTRAINT "media_metadata_updatedAt_not_null" NOT NULL,
    budget bigint,
    revenue bigint,
    tagline character varying,
    popularity double precision,
    "voteCount" integer,
    "originalLanguage" character varying,
    "productionCountries" jsonb,
    "productionCompanies" jsonb,
    videos jsonb,
    keywords jsonb,
    "mediaId" integer NOT NULL,
    kind text DEFAULT 'movie'::text NOT NULL,
    CONSTRAINT "CK_movie_details_kind" CHECK ((kind = 'movie'::text))
);


--
-- Name: media_details_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.media_details_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: media_details_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.media_details_id_seq OWNED BY public.movie_details.id;


--
-- Name: album_details; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.album_details (
    id integer DEFAULT nextval('public.media_details_id_seq'::regclass) NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "mediaId" integer NOT NULL,
    kind text DEFAULT 'album'::text NOT NULL,
    "primaryType" text,
    "secondaryTypes" text[] DEFAULT '{}'::text[] NOT NULL,
    "firstReleaseDate" date,
    "isCompilation" boolean DEFAULT false NOT NULL,
    "releaseGroupMbid" uuid,
    popularity double precision,
    "originalLanguage" text,
    "orphanedAt" timestamp with time zone,
    CONSTRAINT "CK_album_details_kind" CHECK ((kind = 'album'::text)),
    CONSTRAINT "CK_album_details_popularity" CHECK ((popularity >= (0)::double precision)),
    CONSTRAINT "CK_album_details_primaryType" CHECK (("primaryType" = ANY (ARRAY['album'::text, 'single'::text, 'ep'::text, 'broadcast'::text, 'other'::text]))),
    CONSTRAINT "CK_album_details_secondaryTypes" CHECK (("secondaryTypes" <@ ARRAY['compilation'::text, 'soundtrack'::text, 'spokenword'::text, 'interview'::text, 'audiobook'::text, 'audio drama'::text, 'live'::text, 'remix'::text, 'dj-mix'::text, 'mixtape/street'::text, 'demo'::text, 'field recording'::text]))
);


--
-- Name: annotations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.annotations (
    id integer NOT NULL,
    "userId" integer NOT NULL,
    "itemId" integer NOT NULL,
    kind text NOT NULL,
    colour text,
    note text DEFAULT ''::text NOT NULL,
    locator jsonb NOT NULL,
    excerpt text DEFAULT ''::text NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT "CK_annotations_colour" CHECK ((((kind = 'bookmark'::text) AND (colour IS NULL)) OR ((kind = 'highlight'::text) AND (colour = ANY (ARRAY['yellow'::text, 'green'::text, 'blue'::text, 'pink'::text]))))),
    CONSTRAINT "CK_annotations_kind" CHECK ((kind = ANY (ARRAY['bookmark'::text, 'highlight'::text]))),
    CONSTRAINT "CK_annotations_locator" CHECK ((jsonb_typeof(locator) = 'object'::text))
);


--
-- Name: annotations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.annotations_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: annotations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.annotations_id_seq OWNED BY public.annotations.id;


--
-- Name: api_key_libraries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.api_key_libraries (
    "apiKeyId" integer NOT NULL,
    "libraryId" integer NOT NULL
);


--
-- Name: api_keys; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.api_keys (
    id integer NOT NULL,
    name text NOT NULL,
    hash text NOT NULL,
    scopes jsonb NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "lastUsedAt" timestamp with time zone,
    "expiresAt" timestamp with time zone,
    CONSTRAINT api_keys_scopes_check CHECK ((jsonb_typeof(scopes) = 'array'::text))
);


--
-- Name: api_keys_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.api_keys_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: api_keys_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.api_keys_id_seq OWNED BY public.api_keys.id;


--
-- Name: app_settings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.app_settings (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    key character varying NOT NULL,
    value text
);


--
-- Name: app_settings_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.app_settings_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: app_settings_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.app_settings_id_seq OWNED BY public.app_settings.id;


--
-- Name: auto_approval_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.auto_approval_rules (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    criteria jsonb NOT NULL
);


--
-- Name: auto_approval_rules_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.auto_approval_rules_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: auto_approval_rules_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.auto_approval_rules_id_seq OWNED BY public.auto_approval_rules.id;


--
-- Name: book_details; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.book_details (
    id integer DEFAULT nextval('public.media_details_id_seq'::regclass) NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "mediaId" integer NOT NULL,
    kind text DEFAULT 'book'::text NOT NULL,
    subtitle text,
    "originalLanguage" text,
    subjects jsonb,
    CONSTRAINT "CK_book_details_kind" CHECK ((kind = 'book'::text))
);


--
-- Name: book_merges; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.book_merges (
    "mediaId" integer NOT NULL,
    fingerprint text NOT NULL,
    state text NOT NULL,
    "folderId" integer NOT NULL,
    output text NOT NULL,
    error text,
    "jobId" text,
    attempts integer DEFAULT 0 NOT NULL,
    "jobFailures" integer DEFAULT 0 NOT NULL,
    "nextAttemptAt" timestamp with time zone,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "editionId" integer NOT NULL,
    merge jsonb,
    CONSTRAINT "CK_book_merges_state" CHECK ((state = ANY (ARRAY['running'::text, 'failed'::text, 'retry'::text, 'replace'::text, 'done'::text])))
);


--
-- Name: book_sends; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.book_sends (
    id integer NOT NULL,
    "userId" integer NOT NULL,
    "deviceId" integer,
    "deviceName" text NOT NULL,
    "fileId" integer,
    "fileName" text NOT NULL,
    bytes bigint NOT NULL,
    status text DEFAULT 'queued'::text NOT NULL,
    error text,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT "CK_book_sends_status" CHECK ((status = ANY (ARRAY['queued'::text, 'sending'::text, 'sent'::text, 'failed'::text])))
);


--
-- Name: book_sends_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.book_sends_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: book_sends_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.book_sends_id_seq OWNED BY public.book_sends.id;


--
-- Name: cleanup_candidates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.cleanup_candidates (
    "mediaId" integer NOT NULL,
    "ruleId" integer NOT NULL,
    "flaggedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "deleteAt" timestamp with time zone,
    id integer NOT NULL,
    "groupId" integer,
    "itemId" integer,
    "lastReminderDays" integer
);


--
-- Name: cleanup_candidates_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.cleanup_candidates_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: cleanup_candidates_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.cleanup_candidates_id_seq OWNED BY public.cleanup_candidates.id;


--
-- Name: cleanup_exclusions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.cleanup_exclusions (
    "mediaId" integer NOT NULL,
    "userId" integer,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    id integer NOT NULL,
    "groupId" integer,
    "itemId" integer
);


--
-- Name: cleanup_exclusions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.cleanup_exclusions_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: cleanup_exclusions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.cleanup_exclusions_id_seq OWNED BY public.cleanup_exclusions.id;


--
-- Name: cleanup_rules; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.cleanup_rules (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    criteria jsonb NOT NULL,
    action text DEFAULT 'delete'::text NOT NULL,
    "graceDays" integer,
    "deleteSeriesWhenEmpty" boolean DEFAULT false NOT NULL,
    "reminderDays" integer[] DEFAULT '{7,1}'::integer[] NOT NULL,
    levels text[] DEFAULT '{movie}'::text[] NOT NULL,
    CONSTRAINT "CK_cleanup_rules_levels" CHECK (((cardinality(levels) >= 1) AND (levels <@ ARRAY['movie'::text, 'series'::text, 'season'::text, 'episode'::text, 'book'::text, 'comic'::text, 'album'::text, 'podcast'::text]))),
    CONSTRAINT cleanup_rules_action_check CHECK ((action = ANY (ARRAY['delete'::text, 'delete_files_unmonitor'::text, 'none'::text]))),
    CONSTRAINT "cleanup_rules_graceDays_check" CHECK (("graceDays" >= 0))
);


--
-- Name: cleanup_rules_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.cleanup_rules_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: cleanup_rules_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.cleanup_rules_id_seq OWNED BY public.cleanup_rules.id;


--
-- Name: client_codecs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.client_codecs (
    id integer NOT NULL,
    "deviceId" text NOT NULL,
    "deviceLabel" text NOT NULL,
    platform text NOT NULL,
    "directPlayProfiles" jsonb NOT NULL,
    "codecConditions" jsonb,
    "supportsHdr" boolean,
    "supportsDolbyVision" boolean,
    "firstSeenAt" timestamp with time zone DEFAULT now() NOT NULL,
    "lastSeenAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: client_codecs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.client_codecs_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: client_codecs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.client_codecs_id_seq OWNED BY public.client_codecs.id;


--
-- Name: collection_entries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.collection_entries (
    "collectionId" integer NOT NULL,
    "mediaId" integer NOT NULL,
    "position" numeric,
    id integer NOT NULL,
    "itemId" integer,
    "positionEnd" numeric,
    "positionLabel" text,
    CONSTRAINT "CK_collection_entries_position" CHECK (("position" >= (0)::numeric)),
    CONSTRAINT "CK_collection_entries_position_end" CHECK ((("positionEnd" IS NULL) OR (("position" IS NOT NULL) AND ("positionEnd" >= "position"))))
);


--
-- Name: collection_entries_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.collection_entries_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: collection_entries_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.collection_entries_id_seq OWNED BY public.collection_entries.id;


--
-- Name: collection_external_ids; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.collection_external_ids (
    "collectionId" integer NOT NULL,
    provider text NOT NULL,
    value text NOT NULL,
    CONSTRAINT "CK_collection_external_ids_plugin_value" CHECK (((provider !~~ '%:%'::text) OR ((char_length(value) >= 1) AND (char_length(value) <= 128)))),
    CONSTRAINT "CK_collection_external_ids_provider" CHECK (((octet_length(provider) <= 84) AND ((provider ~ '^[a-z][a-z0-9]{1,31}$'::text) OR (provider ~ '^[a-z][a-z0-9]*(\.[a-z0-9]+)*:[a-z][a-z0-9-]{0,31}$'::text)))),
    CONSTRAINT "CK_collection_external_ids_value" CHECK ((((provider <> 'tmdb'::text) OR (value ~ '^[1-9][0-9]{0,8}$'::text)) AND ((provider <> 'asin'::text) OR (value ~ '^[0-9A-Z]{10}$'::text)) AND ((provider <> 'bnf'::text) OR (value ~ '^cb[0-9a-z]+$'::text))))
);


--
-- Name: collections; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.collections (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name text NOT NULL
);


--
-- Name: collections_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.collections_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: collections_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.collections_id_seq OWNED BY public.collections.id;


--
-- Name: comic_details; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.comic_details (
    id integer DEFAULT nextval('public.media_details_id_seq'::regclass) NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "mediaId" integer NOT NULL,
    kind text DEFAULT 'comic'::text NOT NULL,
    publisher text,
    "startYear" integer,
    volume integer,
    "originalLanguage" text,
    CONSTRAINT "CK_comic_details_kind" CHECK ((kind = 'comic'::text)),
    CONSTRAINT "CK_comic_details_startYear" CHECK ((("startYear" >= 1) AND ("startYear" <= 9999))),
    CONSTRAINT "CK_comic_details_volume" CHECK ((volume >= 0))
);


--
-- Name: comic_issues; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.comic_issues (
    "itemId" integer NOT NULL,
    "mediaId" integer NOT NULL,
    kind text DEFAULT 'issue'::text NOT NULL,
    "sortNumber" numeric NOT NULL,
    label text NOT NULL,
    "pageCount" integer,
    "providerKind" text,
    "providerSort" numeric,
    "providerLabel" text,
    CONSTRAINT "CK_comic_issues_kind" CHECK ((kind = ANY (ARRAY['issue'::text, 'annual'::text, 'special'::text]))),
    CONSTRAINT "CK_comic_issues_label" CHECK ((label <> ''::text)),
    CONSTRAINT "CK_comic_issues_pageCount" CHECK (("pageCount" > 0)),
    CONSTRAINT "CK_comic_issues_sort" CHECK (("sortNumber" <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric, '-Infinity'::numeric])))
);


--
-- Name: commands; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.commands (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    status character varying DEFAULT 'queued'::character varying NOT NULL,
    "startedOn" timestamp with time zone,
    "endedOn" timestamp with time zone,
    trigger character varying DEFAULT 'manual'::character varying NOT NULL,
    body jsonb
);


--
-- Name: commands_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.commands_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: commands_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.commands_id_seq OWNED BY public.commands.id;


--
-- Name: content_recommendations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.content_recommendations (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "senderId" integer NOT NULL,
    "recipientId" integer NOT NULL,
    "mediaId" integer NOT NULL,
    "groupId" integer,
    "itemId" integer,
    message text,
    "dismissedAt" timestamp with time zone
);


--
-- Name: content_recommendations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.content_recommendations_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: content_recommendations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.content_recommendations_id_seq OWNED BY public.content_recommendations.id;


--
-- Name: custom_formats; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.custom_formats (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    score integer DEFAULT 0 NOT NULL,
    specs jsonb DEFAULT '[]'::jsonb CONSTRAINT custom_formats_specifications_not_null NOT NULL
);


--
-- Name: custom_formats_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.custom_formats_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: custom_formats_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.custom_formats_id_seq OWNED BY public.custom_formats.id;


--
-- Name: derived_audio; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.derived_audio (
    id integer NOT NULL,
    "mediaFileId" integer NOT NULL,
    kind text NOT NULL,
    model text NOT NULL,
    "modelVersion" text NOT NULL,
    provider text NOT NULL,
    path text NOT NULL,
    size bigint NOT NULL,
    "durationMs" integer NOT NULL,
    "lastUsedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    revision integer DEFAULT 1 NOT NULL,
    "audioSha256" text,
    "fileAudioSha256" text,
    CONSTRAINT "CK_derived_audio_kind" CHECK ((kind = ANY (ARRAY['vocals'::text, 'instrumental'::text]))),
    CONSTRAINT "CK_derived_audio_size" CHECK ((size >= 0))
);


--
-- Name: derived_audio_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.derived_audio_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: derived_audio_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.derived_audio_id_seq OWNED BY public.derived_audio.id;


--
-- Name: device_tokens; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.device_tokens (
    id integer NOT NULL,
    "userId" integer NOT NULL,
    name text NOT NULL,
    kind public.device_token_kind NOT NULL,
    hash text NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "lastUsedAt" timestamp with time zone,
    secret bytea,
    CONSTRAINT "CK_device_tokens_secret" CHECK (((secret IS NULL) OR ((kind)::text = ANY (ARRAY['subsonic'::text, 'abs'::text]))))
);


--
-- Name: device_tokens_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.device_tokens_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: device_tokens_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.device_tokens_id_seq OWNED BY public.device_tokens.id;


--
-- Name: discovered_works; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.discovered_works (
    provider text NOT NULL,
    value text NOT NULL,
    "mediaId" integer,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: download_grants; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.download_grants (
    "userId" integer NOT NULL,
    "mediaFileId" integer NOT NULL,
    "periodStart" timestamp with time zone NOT NULL
);


--
-- Name: edition_external_ids; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.edition_external_ids (
    "editionId" integer NOT NULL,
    "mediaId" integer NOT NULL,
    provider text NOT NULL,
    value text NOT NULL,
    CONSTRAINT "CK_edition_external_ids_plugin_value" CHECK (((provider !~~ '%:%'::text) OR ((char_length(value) >= 1) AND (char_length(value) <= 128)))),
    CONSTRAINT "CK_edition_external_ids_provider" CHECK (((octet_length(provider) <= 84) AND ((provider ~ '^[a-z][a-z0-9]{1,31}$'::text) OR (provider ~ '^[a-z][a-z0-9]*(\.[a-z0-9]+)*:[a-z][a-z0-9-]{0,31}$'::text)))),
    CONSTRAINT "CK_edition_external_ids_value" CHECK ((((provider <> 'isbn'::text) OR (value ~ '^97[89][0-9]{10}$'::text)) AND ((provider <> 'asin'::text) OR (value ~ '^[0-9A-Z]{10}$'::text)) AND ((provider <> 'openlibrary'::text) OR (value ~ '^OL[1-9][0-9]*M$'::text)) AND ((provider <> 'bnf'::text) OR (value ~ '^cb[0-9a-z]+$'::text)) AND ((provider <> 'googlebooks'::text) OR (value ~ '^[A-Za-z0-9_-]{1,32}$'::text))))
);


--
-- Name: edition_field_sources; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.edition_field_sources (
    "editionId" integer NOT NULL,
    field text NOT NULL,
    provider text,
    locked boolean DEFAULT false NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: editions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.editions (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "mediaId" integer NOT NULL,
    family text NOT NULL,
    label text,
    language text,
    title text,
    format text,
    "coverUrl" text,
    publisher text,
    "durationSeconds" integer,
    "pageCount" integer,
    country text,
    status text,
    media text,
    barcode text,
    "catalogNumber" text,
    "trackCount" integer,
    "discCount" integer,
    "albumGain" real,
    "albumPeak" real,
    disambiguation text,
    CONSTRAINT "CHK_editions_coverUrl_unkeyed" CHECK ((NOT public.image_is_keyed("coverUrl"))),
    CONSTRAINT "CK_editions_albumGain" CHECK ((("albumGain" >= ('-100'::integer)::double precision) AND ("albumGain" <= (100)::double precision))),
    CONSTRAINT "CK_editions_albumPeak" CHECK (("albumPeak" > (0)::double precision)),
    CONSTRAINT "CK_editions_barcode" CHECK ((barcode ~ '^[0-9]{8,14}$'::text)),
    CONSTRAINT "CK_editions_catalogNumber" CHECK (("catalogNumber" <> ''::text)),
    CONSTRAINT "CK_editions_country" CHECK ((country ~ '^[A-Z]{2}$'::text)),
    CONSTRAINT "CK_editions_disambiguation" CHECK ((disambiguation <> ''::text)),
    CONSTRAINT "CK_editions_discCount" CHECK (("discCount" >= 1)),
    CONSTRAINT "CK_editions_duration" CHECK (("durationSeconds" > 0)),
    CONSTRAINT "CK_editions_family" CHECK ((family = ANY (ARRAY['video'::text, 'audio'::text, 'text'::text, 'image'::text]))),
    CONSTRAINT "CK_editions_format" CHECK ((format ~ '^[a-z0-9]{1,8}$'::text)),
    CONSTRAINT "CK_editions_media" CHECK ((media = ANY (ARRAY['cd'::text, 'vinyl'::text, 'digital'::text, 'cassette'::text, 'other'::text]))),
    CONSTRAINT "CK_editions_pages" CHECK (("pageCount" > 0)),
    CONSTRAINT "CK_editions_status" CHECK ((status = ANY (ARRAY['official'::text, 'promotion'::text, 'bootleg'::text, 'pseudo-release'::text, 'withdrawn'::text, 'expunged'::text, 'cancelled'::text]))),
    CONSTRAINT "CK_editions_trackCount" CHECK (("trackCount" >= 0))
);


--
-- Name: editions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.editions_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: editions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.editions_id_seq OWNED BY public.editions.id;


--
-- Name: email_devices; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.email_devices (
    id integer NOT NULL,
    "userId" integer NOT NULL,
    name text NOT NULL,
    kind text NOT NULL,
    address text NOT NULL,
    formats text[] NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT "CK_email_devices_formats" CHECK ((cardinality(formats) > 0)),
    CONSTRAINT "CK_email_devices_kind" CHECK ((kind = ANY (ARRAY['kindle'::text, 'pocketbook'::text, 'other'::text])))
);


--
-- Name: email_devices_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.email_devices_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: email_devices_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.email_devices_id_seq OWNED BY public.email_devices.id;


--
-- Name: health_checks; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.health_checks (
    key text NOT NULL,
    state text NOT NULL,
    code text NOT NULL,
    params jsonb DEFAULT '{}'::jsonb NOT NULL,
    link text,
    since timestamp with time zone DEFAULT now() NOT NULL,
    "checkedAt" timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT health_checks_state_check CHECK ((state = ANY (ARRAY['warn'::text, 'error'::text])))
);


--
-- Name: image_keyless_hits; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.image_keyless_hits (
    day date NOT NULL,
    agent text NOT NULL,
    served boolean NOT NULL,
    hits bigint NOT NULL,
    "lastAt" timestamp with time zone NOT NULL
);


--
-- Name: image_keys; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.image_keys (
    purpose text NOT NULL,
    generation integer NOT NULL,
    ipad bytea NOT NULL,
    opad bytea NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "retiresAt" timestamp with time zone,
    CONSTRAINT image_keys_ipad_check CHECK ((octet_length(ipad) = 64)),
    CONSTRAINT image_keys_opad_check CHECK ((octet_length(opad) = 64)),
    CONSTRAINT image_keys_purpose_check CHECK ((purpose = ANY (ARRAY['image'::text, 'abs'::text])))
);


--
-- Name: item_credits; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.item_credits (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "itemId" integer NOT NULL,
    "personId" integer NOT NULL,
    role text NOT NULL,
    "position" integer DEFAULT 0 NOT NULL,
    "creditedName" text,
    "joinPhrase" text,
    instrument text,
    CONSTRAINT "CK_item_credits_creditedName" CHECK (("creditedName" <> ''::text)),
    CONSTRAINT "CK_item_credits_instrument" CHECK (((instrument <> ''::text) AND ((instrument IS NULL) OR (role = 'performer'::text)))),
    CONSTRAINT "CK_item_credits_position" CHECK (("position" >= 0)),
    CONSTRAINT "CK_item_credits_role" CHECK ((role = ANY (ARRAY['artist'::text, 'composer'::text, 'lyricist'::text, 'performer'::text, 'conductor'::text, 'orchestra'::text, 'ensemble'::text])))
);


--
-- Name: item_credits_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.item_credits_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: item_credits_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.item_credits_id_seq OWNED BY public.item_credits.id;


--
-- Name: item_external_ids; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.item_external_ids (
    "itemId" integer NOT NULL,
    provider text NOT NULL,
    value text NOT NULL,
    CONSTRAINT item_external_ids_provider_check CHECK ((provider = ANY (ARRAY['tmdb'::text, 'tvdb'::text, 'imdb'::text])))
);


--
-- Name: item_groups; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.item_groups (
    id integer CONSTRAINT seasons_id_not_null NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() CONSTRAINT "seasons_createdAt_not_null" NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() CONSTRAINT "seasons_updatedAt_not_null" NOT NULL,
    number integer CONSTRAINT "seasons_seasonNumber_not_null" NOT NULL,
    monitored boolean DEFAULT true CONSTRAINT seasons_monitored_not_null NOT NULL,
    "preferredProvider" text,
    "mediaId" integer NOT NULL,
    "posterUrl" text,
    overview text,
    "airDate" date,
    "lockedFields" text[] DEFAULT '{}'::text[] NOT NULL,
    CONSTRAINT "CHK_item_groups_posterUrl_unkeyed" CHECK ((NOT public.image_is_keyed("posterUrl"))),
    CONSTRAINT "CK_item_groups_lockedFields" CHECK (("lockedFields" <@ ARRAY['overview'::text, 'airDate'::text, 'posterUrl'::text]))
);


--
-- Name: item_groups_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.item_groups_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: item_groups_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.item_groups_id_seq OWNED BY public.item_groups.id;


--
-- Name: item_markers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.item_markers (
    id integer CONSTRAINT episode_markers_id_not_null NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() CONSTRAINT "episode_markers_createdAt_not_null" NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() CONSTRAINT "episode_markers_updatedAt_not_null" NOT NULL,
    kind text CONSTRAINT episode_markers_type_not_null NOT NULL,
    "startSeconds" double precision CONSTRAINT "episode_markers_startSeconds_not_null" NOT NULL,
    "endSeconds" double precision CONSTRAINT "episode_markers_endSeconds_not_null" NOT NULL,
    confidence double precision DEFAULT '1'::double precision CONSTRAINT episode_markers_confidence_not_null NOT NULL,
    manual boolean DEFAULT false CONSTRAINT episode_markers_manual_not_null NOT NULL,
    "itemId" integer NOT NULL,
    "mediaFileId" integer,
    title text,
    CONSTRAINT "CK_item_markers_file" CHECK (((kind = 'chapter'::text) = ("mediaFileId" IS NOT NULL))),
    CONSTRAINT "CK_item_markers_kind" CHECK ((kind = ANY (ARRAY['chapter'::text, 'intro'::text, 'outro'::text, 'recap'::text, 'credits'::text]))),
    CONSTRAINT "CK_item_markers_range" CHECK ((("startSeconds" >= (0)::double precision) AND ("endSeconds" > "startSeconds")))
);


--
-- Name: item_markers_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.item_markers_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: item_markers_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.item_markers_id_seq OWNED BY public.item_markers.id;


--
-- Name: item_parts; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.item_parts (
    "itemId" integer NOT NULL,
    "mediaFileId" integer NOT NULL,
    "mediaId" integer NOT NULL,
    "position" integer DEFAULT 0 NOT NULL,
    version integer NOT NULL,
    CONSTRAINT "CK_item_parts_position" CHECK (("position" >= 0)),
    CONSTRAINT "CK_item_parts_version" CHECK ((version >= 0))
);


--
-- Name: item_version_aliases; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.item_version_aliases (
    "itemId" integer NOT NULL,
    version integer NOT NULL,
    "toVersion" integer NOT NULL,
    CONSTRAINT "item_version_aliases_toVersion_check" CHECK (("toVersion" >= 0)),
    CONSTRAINT item_version_aliases_version_check CHECK ((version >= 0))
);


--
-- Name: item_works; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.item_works (
    "itemId" integer NOT NULL,
    "workId" integer NOT NULL,
    "position" integer DEFAULT 0 NOT NULL,
    CONSTRAINT "CK_item_works_position" CHECK (("position" >= 0))
);


--
-- Name: items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.items (
    id integer CONSTRAINT episodes_id_not_null NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() CONSTRAINT "episodes_createdAt_not_null" NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() CONSTRAINT "episodes_updatedAt_not_null" NOT NULL,
    number integer,
    "endNumber" integer,
    title character varying,
    overview text,
    "airDate" date,
    runtime integer,
    monitored boolean DEFAULT true CONSTRAINT episodes_monitored_not_null NOT NULL,
    "stillUrl" text,
    "markersScannedAt" timestamp with time zone,
    "groupId" integer,
    "mediaId" integer NOT NULL,
    "editionId" integer NOT NULL,
    "lockedFields" text[] DEFAULT '{}'::text[] NOT NULL,
    CONSTRAINT "CHK_items_stillUrl_unkeyed" CHECK ((NOT public.image_is_keyed("stillUrl"))),
    CONSTRAINT "CK_items_grouped_number" CHECK ((("groupId" IS NULL) OR (number IS NOT NULL))),
    CONSTRAINT "CK_items_lockedFields" CHECK (("lockedFields" <@ ARRAY['title'::text, 'overview'::text, 'airDate'::text, 'runtime'::text, 'stillUrl'::text, 'artists'::text, 'trackNumber'::text, 'discNumber'::text, 'label'::text, 'sort'::text, 'kind'::text]))
);


--
-- Name: items_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.items_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: items_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.items_id_seq OWNED BY public.items.id;


--
-- Name: jobs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.jobs (
    id bigint NOT NULL,
    kind text NOT NULL,
    "mediaFileId" integer,
    payload jsonb NOT NULL,
    "profileHash" text NOT NULL,
    state text DEFAULT 'queued'::text NOT NULL,
    priority integer DEFAULT 0 NOT NULL,
    "notBefore" timestamp with time zone DEFAULT now() NOT NULL,
    attempt integer DEFAULT 0 NOT NULL,
    failures integer DEFAULT 0 NOT NULL,
    "workerId" text,
    "deviceId" text,
    "leaseUntil" timestamp with time zone,
    progress real DEFAULT 0 NOT NULL,
    paused boolean DEFAULT false NOT NULL,
    error jsonb,
    "inPath" text,
    "inSize" bigint,
    "inMtimeMs" bigint,
    "inDev" bigint,
    "inIno" bigint,
    "stagedPath" text,
    "outSize" bigint,
    "outSha256" text,
    result jsonb,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "startedAt" timestamp with time zone,
    "encodedAt" timestamp with time zone,
    "finishedAt" timestamp with time zone,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    diff jsonb,
    "runsOn" text,
    CONSTRAINT jobs_kind_check CHECK ((kind = ANY (ARRAY['optimize'::text, 'verify'::text, 'separate'::text, 'align'::text, 'melody'::text]))),
    CONSTRAINT jobs_state_check CHECK ((state = ANY (ARRAY['queued'::text, 'leased'::text, 'staged'::text, 'committing'::text, 'done'::text, 'failed'::text, 'skipped'::text, 'cancelled'::text])))
);


--
-- Name: jobs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: jobs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.jobs_id_seq OWNED BY public.jobs.id;


--
-- Name: kobo_sync_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kobo_sync_items (
    "tokenId" integer NOT NULL,
    kind text NOT NULL,
    "refId" integer NOT NULL,
    "syncedAt" timestamp with time zone NOT NULL,
    "stateAt" timestamp with time zone NOT NULL,
    archived boolean DEFAULT false NOT NULL,
    state jsonb,
    CONSTRAINT "CK_kobo_sync_items_kind" CHECK ((kind = ANY (ARRAY['item'::text, 'shelf'::text])))
);


--
-- Name: kosync_progress; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kosync_progress (
    "userId" integer NOT NULL,
    document text NOT NULL,
    "mediaFileId" integer NOT NULL,
    progress text NOT NULL,
    percentage double precision NOT NULL,
    device text NOT NULL,
    "deviceId" text,
    "syncedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "stateAt" timestamp with time zone,
    CONSTRAINT "CK_kosync_progress_document" CHECK ((document ~ '^[0-9a-f]{32}$'::text))
);


--
-- Name: language_profiles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.language_profiles (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    "audioLanguages" jsonb DEFAULT '[]'::jsonb NOT NULL,
    "subtitleLanguages" jsonb DEFAULT '[]'::jsonb NOT NULL
);


--
-- Name: language_profiles_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.language_profiles_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: language_profiles_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.language_profiles_id_seq OWNED BY public.language_profiles.id;


--
-- Name: libraries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.libraries (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    icon character varying(48) DEFAULT 'library'::character varying NOT NULL,
    color character varying(32) DEFAULT 'primary'::character varying NOT NULL,
    "mediaTypes" jsonb DEFAULT '["movie", "series"]'::jsonb NOT NULL,
    "preferredProvider" character varying,
    "defaultQualityProfileId" integer,
    "defaultLanguageProfileId" integer,
    "metadataLanguage" character varying(8),
    "metadataRegion" character varying(8),
    "mergeM4b" boolean DEFAULT false NOT NULL,
    "mergeM4bReplace" boolean DEFAULT false NOT NULL,
    "mergeM4bBackfill" integer DEFAULT 0 NOT NULL,
    "optimizeProfileId" integer,
    "optimizeNewFiles" boolean DEFAULT false NOT NULL,
    "allowRename" boolean DEFAULT false NOT NULL,
    "optimizeNewFilesSince" timestamp with time zone DEFAULT now() NOT NULL,
    "metadataProfile" jsonb,
    CONSTRAINT "CK_libraries_metadataProfile" CHECK ((("metadataProfile" IS NULL) OR (jsonb_typeof("metadataProfile") = 'object'::text)))
);


--
-- Name: libraries_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.libraries_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: libraries_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.libraries_id_seq OWNED BY public.libraries.id;


--
-- Name: library_folders; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.library_folders (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "libraryId" integer NOT NULL,
    path text NOT NULL,
    "position" integer DEFAULT 0 NOT NULL,
    CONSTRAINT "CK_library_folders_path" CHECK ((path <> ''::text)),
    CONSTRAINT "CK_library_folders_position" CHECK (("position" >= 0))
);


--
-- Name: library_default_folders; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.library_default_folders AS
 SELECT DISTINCT ON ("libraryId") "libraryId",
    id AS "folderId",
    path
   FROM public.library_folders
  ORDER BY "libraryId", "position", id;


--
-- Name: library_folders_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.library_folders_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: library_folders_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.library_folders_id_seq OWNED BY public.library_folders.id;


--
-- Name: library_user_access; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.library_user_access (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "libraryId" integer NOT NULL,
    "userId" integer NOT NULL
);


--
-- Name: library_user_access_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.library_user_access_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: library_user_access_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.library_user_access_id_seq OWNED BY public.library_user_access.id;


--
-- Name: likes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.likes (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "userId" integer NOT NULL,
    "mediaId" integer NOT NULL,
    "groupId" integer,
    "itemId" integer
);


--
-- Name: likes_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.likes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: likes_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.likes_id_seq OWNED BY public.likes.id;


--
-- Name: livetv_channel_streams; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.livetv_channel_streams (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "externalId" character varying NOT NULL,
    url text NOT NULL,
    priority integer DEFAULT 0 NOT NULL,
    "qualityLabel" character varying,
    "providerName" character varying NOT NULL,
    "userAgent" character varying,
    referer character varying,
    "lastSeenAt" timestamp with time zone,
    "probedVideoCodec" character varying(32),
    "probedAudioCodec" character varying(32),
    "probedContainer" character varying(64),
    "lastOkAt" timestamp with time zone,
    "lastError" text,
    "channelId" integer NOT NULL,
    "sourceId" integer NOT NULL,
    "probedFieldOrder" character varying(16),
    "probedBitDepth" integer
);


--
-- Name: livetv_channel_streams_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.livetv_channel_streams_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: livetv_channel_streams_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.livetv_channel_streams_id_seq OWNED BY public.livetv_channel_streams.id;


--
-- Name: livetv_channels; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.livetv_channels (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    number integer,
    "logoPath" text,
    "groupName" character varying,
    enabled boolean DEFAULT false NOT NULL,
    "sortIndex" integer DEFAULT 0 NOT NULL,
    "guideChannelId" character varying,
    "guideMatchKind" character varying(16),
    "guideShiftMinutes" integer DEFAULT 0 NOT NULL,
    "lastPlayedAt" timestamp with time zone,
    "lastErrorAt" timestamp with time zone,
    "consecutiveFailures" integer DEFAULT 0 NOT NULL,
    "groupNameSource" character varying(16) DEFAULT 'provider'::character varying NOT NULL
);


--
-- Name: livetv_channels_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.livetv_channels_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: livetv_channels_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.livetv_channels_id_seq OWNED BY public.livetv_channels.id;


--
-- Name: livetv_group_access; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.livetv_group_access (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "groupName" character varying NOT NULL,
    "userId" integer NOT NULL
);


--
-- Name: livetv_group_access_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.livetv_group_access_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: livetv_group_access_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.livetv_group_access_id_seq OWNED BY public.livetv_group_access.id;


--
-- Name: livetv_guide_channels; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.livetv_guide_channels (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "channelId" character varying NOT NULL,
    "displayNames" jsonb DEFAULT '[]'::jsonb NOT NULL,
    "iconUrl" text,
    "guideSourceId" integer NOT NULL
);


--
-- Name: livetv_guide_channels_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.livetv_guide_channels_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: livetv_guide_channels_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.livetv_guide_channels_id_seq OWNED BY public.livetv_guide_channels.id;


--
-- Name: livetv_guide_sources; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.livetv_guide_sources (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    kind character varying(16) DEFAULT 'xmltv'::character varying NOT NULL,
    url text,
    "refreshIntervalHours" integer DEFAULT 12 NOT NULL,
    "timezoneOffsetMinutes" integer DEFAULT 0 NOT NULL,
    language character varying(16),
    priority integer DEFAULT 0 NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    "lastSyncAt" timestamp with time zone,
    "lastSyncStatus" character varying(16) DEFAULT 'never'::character varying NOT NULL,
    "lastSyncError" text,
    "programCount" integer DEFAULT 0 NOT NULL,
    etag character varying,
    "lastModified" character varying,
    "sourceId" integer
);


--
-- Name: livetv_guide_sources_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.livetv_guide_sources_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: livetv_guide_sources_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.livetv_guide_sources_id_seq OWNED BY public.livetv_guide_sources.id;


--
-- Name: livetv_programs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.livetv_programs (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "guideChannelId" character varying NOT NULL,
    "startsAt" timestamp with time zone NOT NULL,
    "endsAt" timestamp with time zone NOT NULL,
    title character varying NOT NULL,
    subtitle character varying,
    description text,
    categories jsonb DEFAULT '[]'::jsonb NOT NULL,
    "iconUrl" text,
    "seasonNumber" integer,
    "episodeNumber" integer,
    "seriesId" character varying,
    "isNew" boolean DEFAULT false NOT NULL,
    "isLive" boolean DEFAULT false NOT NULL,
    rating character varying(32),
    year integer,
    "guideSourceId" integer NOT NULL
);


--
-- Name: livetv_programs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.livetv_programs_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: livetv_programs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.livetv_programs_id_seq OWNED BY public.livetv_programs.id;


--
-- Name: livetv_sources; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.livetv_sources (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    kind character varying(16) DEFAULT 'm3u'::character varying NOT NULL,
    url text NOT NULL,
    username character varying,
    password character varying,
    "userAgent" character varying,
    referer character varying,
    "maxStreams" integer DEFAULT 0 NOT NULL,
    "maxStreamsIsManual" boolean DEFAULT false NOT NULL,
    "refreshIntervalHours" integer DEFAULT 12 NOT NULL,
    "includeGroupsPattern" text,
    "excludeGroupsPattern" text,
    "expiresAt" timestamp with time zone,
    "accountStatus" character varying,
    "guideUrls" jsonb DEFAULT '[]'::jsonb NOT NULL,
    "playlistEtag" character varying,
    "playlistLastModified" character varying,
    enabled boolean DEFAULT true NOT NULL,
    priority integer DEFAULT 0 NOT NULL,
    "lastSyncAt" timestamp with time zone,
    "lastSyncStatus" character varying(16) DEFAULT 'never'::character varying NOT NULL,
    "lastSyncError" text,
    "channelCount" integer DEFAULT 0 NOT NULL,
    "lastAdultGuardError" text
);


--
-- Name: livetv_sources_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.livetv_sources_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: livetv_sources_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.livetv_sources_id_seq OWNED BY public.livetv_sources.id;


--
-- Name: livetv_user_channel_prefs; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.livetv_user_channel_prefs (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    favorite boolean DEFAULT false NOT NULL,
    hidden boolean DEFAULT false NOT NULL,
    "lastPlayedAt" timestamp with time zone,
    "userId" integer NOT NULL,
    "channelId" integer NOT NULL
);


--
-- Name: livetv_user_channel_prefs_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.livetv_user_channel_prefs_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: livetv_user_channel_prefs_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.livetv_user_channel_prefs_id_seq OWNED BY public.livetv_user_channel_prefs.id;


--
-- Name: lyrics; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.lyrics (
    id integer NOT NULL,
    "itemId" integer NOT NULL,
    "mediaFileId" integer,
    kind text DEFAULT 'main'::text NOT NULL,
    lang text DEFAULT 'und'::text NOT NULL,
    sync text NOT NULL,
    source text NOT NULL,
    "sourceRef" text,
    "offsetMs" integer DEFAULT 0 NOT NULL,
    "audioDurationMs" integer,
    doc jsonb NOT NULL,
    raw text,
    reviewed boolean DEFAULT false NOT NULL,
    preferred boolean DEFAULT false NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "alignedBy" jsonb,
    "pitchedBy" jsonb,
    CONSTRAINT "CK_lyrics_doc" CHECK ((jsonb_typeof(doc) = 'object'::text)),
    CONSTRAINT "CK_lyrics_kind" CHECK ((kind = ANY (ARRAY['main'::text, 'translation'::text, 'pronunciation'::text]))),
    CONSTRAINT "CK_lyrics_lang" CHECK ((lang ~ '^[a-z0-9]{1,8}$'::text)),
    CONSTRAINT "CK_lyrics_offset" CHECK ((("offsetMs" >= '-60000'::integer) AND ("offsetMs" <= 60000))),
    CONSTRAINT "CK_lyrics_source" CHECK (((length(source) <= 93) AND (source ~ '^(embedded|sidecar|user|generated|provider:([a-z][a-z0-9]{1,31}|[a-z][a-z0-9]*(\.[a-z0-9]+)*:[a-z][a-z0-9-]{0,31}))$'::text))),
    CONSTRAINT "CK_lyrics_sync" CHECK ((sync = ANY (ARRAY['none'::text, 'line'::text, 'word'::text])))
);


--
-- Name: lyrics_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.lyrics_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: lyrics_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.lyrics_id_seq OWNED BY public.lyrics.id;


--
-- Name: lyrics_lookups; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.lyrics_lookups (
    "itemId" integer NOT NULL,
    provider text NOT NULL,
    status text NOT NULL,
    "checkedAt" timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT "CK_lyrics_lookups_status" CHECK ((status = ANY (ARRAY['found'::text, 'miss'::text, 'instrumental'::text])))
);


--
-- Name: media; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    title character varying NOT NULL,
    "originalTitle" character varying,
    year integer,
    type text NOT NULL,
    overview text,
    status public.media_status_enum DEFAULT 'tba'::public.media_status_enum NOT NULL,
    monitored boolean DEFAULT true NOT NULL,
    "preferredProvider" text,
    "folderName" character varying,
    "posterUrl" character varying,
    "metadataRefreshedAt" timestamp with time zone,
    "fanartUrl" character varying,
    rating double precision,
    genres jsonb,
    runtime integer,
    "searchVector" tsvector,
    "libraryId" integer,
    "languageProfileId" integer,
    "addedById" integer,
    "alternativeTitles" jsonb DEFAULT '[]'::jsonb NOT NULL,
    "additionalFanartUrls" text[] DEFAULT '{}'::text[] NOT NULL,
    "logoUrl" character varying,
    "sortCreator" text,
    "lastFileAddedAt" timestamp with time zone,
    "settledAt" timestamp with time zone,
    "monitorNewSeasons" boolean DEFAULT true NOT NULL,
    "ageRating" smallint,
    "contentRating" text,
    CONSTRAINT "CHK_media_additionalFanartUrls_unkeyed" CHECK ((NOT public.image_any_keyed("additionalFanartUrls"))),
    CONSTRAINT "CHK_media_fanartUrl_unkeyed" CHECK ((NOT public.image_is_keyed(("fanartUrl")::text))),
    CONSTRAINT "CHK_media_logoUrl_unkeyed" CHECK ((NOT public.image_is_keyed(("logoUrl")::text))),
    CONSTRAINT "CHK_media_posterUrl_unkeyed" CHECK ((NOT public.image_is_keyed(("posterUrl")::text))),
    CONSTRAINT "CK_media_type" CHECK ((type = ANY (ARRAY['movie'::text, 'series'::text, 'book'::text, 'comic'::text, 'album'::text, 'podcast'::text])))
);


--
-- Name: media_credits; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_credits (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "mediaId" integer NOT NULL,
    "editionId" integer,
    "personId" integer NOT NULL,
    role text NOT NULL,
    "position" integer DEFAULT 0 NOT NULL,
    "character" text,
    job text,
    department text,
    CONSTRAINT "CK_media_credits_cast" CHECK (((role <> 'cast'::text) OR ("character" IS NOT NULL))),
    CONSTRAINT "CK_media_credits_crew" CHECK (((role <> 'crew'::text) OR ((job IS NOT NULL) AND (department IS NOT NULL)))),
    CONSTRAINT "CK_media_credits_role" CHECK ((role = ANY (ARRAY['cast'::text, 'crew'::text, 'author'::text, 'narrator'::text, 'translator'::text, 'artist'::text])))
);


--
-- Name: media_credits_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.media_credits_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: media_credits_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.media_credits_id_seq OWNED BY public.media_credits.id;


--
-- Name: media_external_id_aliases; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_external_id_aliases (
    "mediaId" integer NOT NULL,
    kind text NOT NULL,
    provider text NOT NULL,
    value text NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: media_external_ids; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_external_ids (
    "mediaId" integer NOT NULL,
    kind text NOT NULL,
    provider text NOT NULL,
    value text NOT NULL,
    CONSTRAINT "CK_media_external_ids_musicbrainz" CHECK (((provider <> 'musicbrainz'::text) OR (value ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'::text))),
    CONSTRAINT "CK_media_external_ids_openlibrary" CHECK (((provider <> 'openlibrary'::text) OR (value ~ '^OL[1-9][0-9]*W$'::text))),
    CONSTRAINT "CK_media_external_ids_plugin_value" CHECK (((provider !~~ '%:%'::text) OR ((char_length(value) >= 1) AND (char_length(value) <= 128)))),
    CONSTRAINT "CK_media_external_ids_provider" CHECK (((octet_length(provider) <= 84) AND ((provider ~ '^[a-z][a-z0-9]{1,31}$'::text) OR (provider ~ '^[a-z][a-z0-9]*(\.[a-z0-9]+)*:[a-z][a-z0-9-]{0,31}$'::text)))),
    CONSTRAINT "CK_media_external_ids_value" CHECK (((value <> ''::text) AND ((provider <> ALL (ARRAY['tmdb'::text, 'tvdb'::text])) OR (value ~ '^[1-9][0-9]{0,8}$'::text))))
);


--
-- Name: media_field_sources; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_field_sources (
    "mediaId" integer NOT NULL,
    field text NOT NULL,
    provider text,
    locked boolean DEFAULT false NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: media_file_hashes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_file_hashes (
    "mediaFileId" integer NOT NULL,
    kind text NOT NULL,
    hash text NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT "CK_media_file_hashes_hash" CHECK ((hash ~ '^[0-9a-f]{32}$'::text)),
    CONSTRAINT "CK_media_file_hashes_kind" CHECK ((kind = 'koreader'::text))
);


--
-- Name: media_file_items; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.media_file_items AS
 SELECT DISTINCT ON (p."mediaFileId") p."mediaFileId",
    p."itemId",
        CASE
            WHEN (i."groupId" IS NOT NULL) THEN i.id
            ELSE NULL::integer
        END AS "episodeId"
   FROM (public.item_parts p
     JOIN public.items i ON ((i.id = p."itemId")))
  ORDER BY p."mediaFileId", i.number NULLS FIRST, i.id;


--
-- Name: media_file_scans; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_file_scans (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "mediaFileId" integer NOT NULL,
    size bigint NOT NULL,
    "mtimeMs" double precision NOT NULL,
    scan jsonb NOT NULL
);


--
-- Name: media_file_scans_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.media_file_scans_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: media_file_scans_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.media_file_scans_id_seq OWNED BY public.media_file_scans.id;


--
-- Name: media_files; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_files (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "relativePath" character varying NOT NULL,
    size bigint NOT NULL,
    quality character varying NOT NULL,
    language character varying,
    "streamInfo" jsonb,
    "mediaId" integer NOT NULL,
    "osdbHash" character varying(16),
    "osdbBytesize" bigint,
    "mtimeMs" bigint,
    "probeVersion" integer,
    "folderId" integer NOT NULL,
    "enrichedAt" timestamp with time zone,
    CONSTRAINT "CK_media_files_relative_path" CHECK (((("relativePath")::text <> ''::text) AND (("relativePath")::text !~ '(^/|(^|/)\.{1,2}(/|$)|//)'::text)))
);


--
-- Name: media_files_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.media_files_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: media_files_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.media_files_id_seq OWNED BY public.media_files.id;


--
-- Name: media_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.media_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: media_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.media_id_seq OWNED BY public.media.id;


--
-- Name: media_issue_comments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_issue_comments (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "issueId" integer NOT NULL,
    "userId" integer,
    message text NOT NULL
);


--
-- Name: media_issue_comments_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.media_issue_comments_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: media_issue_comments_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.media_issue_comments_id_seq OWNED BY public.media_issue_comments.id;


--
-- Name: media_issues; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_issues (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "userId" integer,
    "mediaId" integer NOT NULL,
    "itemId" integer,
    "seasonNumber" integer,
    "episodeNumber" integer,
    "mediaFileId" integer,
    "fileSize" bigint,
    "issueKind" text NOT NULL,
    status text DEFAULT 'open'::text NOT NULL,
    "autoResolved" boolean DEFAULT false NOT NULL,
    "resolvedById" integer,
    "resolvedAt" timestamp with time zone,
    source text DEFAULT 'user'::text NOT NULL,
    CONSTRAINT "CHK_media_issues_reporter" CHECK (((source = 'health'::text) OR ("userId" IS NOT NULL))),
    CONSTRAINT "media_issues_issueKind_check" CHECK (("issueKind" = ANY (ARRAY['video'::text, 'audio'::text, 'subtitles'::text, 'playback'::text, 'other'::text]))),
    CONSTRAINT media_issues_source_check CHECK ((source = ANY (ARRAY['user'::text, 'health'::text]))),
    CONSTRAINT media_issues_status_check CHECK ((status = ANY (ARRAY['open'::text, 'acknowledged'::text, 'resolved'::text, 'closed'::text])))
);


--
-- Name: media_issues_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.media_issues_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: media_issues_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.media_issues_id_seq OWNED BY public.media_issues.id;


--
-- Name: media_moves; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_moves (
    "mediaId" integer NOT NULL,
    plan jsonb NOT NULL,
    committed boolean DEFAULT false NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: media_release_dates; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_release_dates (
    "mediaId" integer NOT NULL,
    kind text NOT NULL,
    date date NOT NULL,
    "editionId" integer,
    CONSTRAINT "CK_media_release_dates_kind" CHECK ((kind = ANY (ARRAY['release'::text, 'cinema'::text, 'digital'::text, 'physical'::text])))
);


--
-- Name: media_servers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.media_servers (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    type public.media_servers_type_enum NOT NULL,
    url character varying NOT NULL,
    "apiKey" character varying,
    events jsonb DEFAULT '[]'::jsonb NOT NULL,
    enabled boolean DEFAULT true NOT NULL
);


--
-- Name: media_servers_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.media_servers_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: media_servers_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.media_servers_id_seq OWNED BY public.media_servers.id;


--
-- Name: wants; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.wants (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "mediaId" integer NOT NULL,
    family text NOT NULL,
    language text,
    "qualityProfileId" integer,
    "minimumAvailability" text DEFAULT 'released'::text NOT NULL,
    "folderId" integer,
    CONSTRAINT "CK_wants_family" CHECK ((family = ANY (ARRAY['video'::text, 'audio'::text, 'text'::text, 'image'::text]))),
    CONSTRAINT "CK_wants_video_language" CHECK (((family <> 'video'::text) OR (language IS NULL)))
);


--
-- Name: media_target_folders; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.media_target_folders AS
 SELECT m.id AS "mediaId",
    COALESCE(wf.id, df."folderId") AS "folderId",
    COALESCE(wf.path, df.path) AS path
   FROM (((public.media m
     LEFT JOIN public.wants w ON (((w."mediaId" = m.id) AND (w.family = 'video'::text) AND (w.language IS NULL))))
     LEFT JOIN public.library_folders wf ON (((wf.id = w."folderId") AND (wf."libraryId" = m."libraryId"))))
     LEFT JOIN public.library_default_folders df ON ((df."libraryId" = m."libraryId")));


--
-- Name: metadata_snapshots; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.metadata_snapshots (
    provider text NOT NULL,
    resource text NOT NULL,
    kind text NOT NULL,
    "externalId" text NOT NULL,
    language text DEFAULT ''::text NOT NULL,
    body jsonb NOT NULL,
    "fetchedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "expiresAt" timestamp with time zone
);


--
-- Name: notification_connections; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.notification_connections (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    type character varying NOT NULL,
    settings jsonb DEFAULT '{}'::jsonb NOT NULL,
    events jsonb DEFAULT '[]'::jsonb NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    "lastSentAt" timestamp with time zone,
    "lastError" text,
    "lastErrorAt" timestamp with time zone
);


--
-- Name: notification_connections_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.notification_connections_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: notification_connections_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.notification_connections_id_seq OWNED BY public.notification_connections.id;


--
-- Name: oidc_logins; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.oidc_logins (
    id integer NOT NULL,
    "providerId" integer NOT NULL,
    state text NOT NULL,
    nonce text NOT NULL,
    "returnTo" text NOT NULL,
    "linkUserId" integer,
    "expectUserId" integer,
    "expiresAt" timestamp with time zone NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: oidc_logins_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.oidc_logins_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: oidc_logins_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.oidc_logins_id_seq OWNED BY public.oidc_logins.id;


--
-- Name: oidc_providers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.oidc_providers (
    id integer NOT NULL,
    name text NOT NULL,
    issuer text NOT NULL,
    "clientId" text NOT NULL,
    "clientSecret" text,
    "caPem" text,
    scope text DEFAULT 'openid profile email'::text NOT NULL,
    prompt text,
    "usernameClaim" text DEFAULT 'preferred_username'::text NOT NULL,
    "groupsClaim" text,
    "allowedGroups" text[] DEFAULT '{}'::text[] NOT NULL,
    "adminGroups" text[] DEFAULT '{}'::text[] NOT NULL,
    "autoRegister" boolean DEFAULT false NOT NULL,
    "matchByEmail" boolean DEFAULT false NOT NULL,
    "endSessionAtProvider" boolean DEFAULT false NOT NULL,
    "accountUrl" text,
    enabled boolean DEFAULT true NOT NULL,
    "position" integer DEFAULT 0 NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: oidc_providers_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.oidc_providers_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: oidc_providers_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.oidc_providers_id_seq OWNED BY public.oidc_providers.id;


--
-- Name: oidc_role_mappings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.oidc_role_mappings (
    "providerId" integer NOT NULL,
    "group" text NOT NULL,
    "roleId" integer NOT NULL,
    "position" integer NOT NULL
);


--
-- Name: optimize_profiles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.optimize_profiles (
    id integer NOT NULL,
    name text NOT NULL,
    document jsonb NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: optimize_profiles_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.optimize_profiles_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: optimize_profiles_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.optimize_profiles_id_seq OWNED BY public.optimize_profiles.id;


--
-- Name: pairing_requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.pairing_requests (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "publicId" character varying NOT NULL,
    "userId" integer,
    "deviceId" character varying NOT NULL,
    "deviceName" character varying NOT NULL,
    status character varying DEFAULT 'pending'::character varying NOT NULL,
    "approvedByUserId" integer,
    "accessToken" text,
    "expiresAt" timestamp with time zone NOT NULL,
    "systemName" character varying(60),
    code character varying(6) NOT NULL,
    "clientIp" text,
    "clientNet" text,
    "legacyClient" boolean DEFAULT false NOT NULL
);


--
-- Name: pairing_requests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.pairing_requests_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: pairing_requests_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.pairing_requests_id_seq OWNED BY public.pairing_requests.id;


--
-- Name: person_external_id_aliases; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.person_external_id_aliases (
    "personId" integer NOT NULL,
    provider text NOT NULL,
    value text NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: person_external_ids; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.person_external_ids (
    "personId" integer NOT NULL,
    provider text NOT NULL,
    value text NOT NULL,
    CONSTRAINT "CK_person_external_ids_plugin_value" CHECK (((provider !~~ '%:%'::text) OR ((char_length(value) >= 1) AND (char_length(value) <= 128)))),
    CONSTRAINT "CK_person_external_ids_provider" CHECK (((octet_length(provider) <= 84) AND ((provider ~ '^[a-z][a-z0-9]{1,31}$'::text) OR (provider ~ '^[a-z][a-z0-9]*(\.[a-z0-9]+)*:[a-z][a-z0-9-]{0,31}$'::text)))),
    CONSTRAINT "CK_person_external_ids_value" CHECK ((((provider <> ALL (ARRAY['tmdb'::text, 'tvdb'::text])) OR (value ~ '^[1-9][0-9]{0,8}$'::text)) AND ((provider <> 'openlibrary'::text) OR (value ~ '^OL[1-9][0-9]*A$'::text)) AND ((provider <> 'asin'::text) OR (value ~ '^[0-9A-Z]{10}$'::text)) AND ((provider <> 'bnf'::text) OR (value ~ '^[0-9]{6,12}$'::text)) AND ((provider <> 'musicbrainz'::text) OR (value ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'::text))))
);


--
-- Name: person_follows; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.person_follows (
    "userId" integer NOT NULL,
    "personId" integer NOT NULL,
    role text NOT NULL,
    "newReleases" boolean DEFAULT true NOT NULL,
    "libraryId" integer NOT NULL,
    wants jsonb NOT NULL,
    since date DEFAULT CURRENT_DATE NOT NULL,
    "refreshedAt" timestamp with time zone,
    "failedAdds" integer DEFAULT 0 NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT "CK_person_follows_role" CHECK ((role = ANY (ARRAY['author'::text, 'artist'::text])))
);


--
-- Name: person_ids; Type: VIEW; Schema: public; Owner: -
--

CREATE VIEW public.person_ids AS
 SELECT DISTINCT ON ("personId") "personId",
    provider,
    value
   FROM public.person_external_ids
  WHERE (provider = ANY (ARRAY['tmdb'::text, 'tvdb'::text]))
  ORDER BY "personId", (provider = 'tmdb'::text) DESC, provider;


--
-- Name: persons; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.persons (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    "avatarUrl" character varying,
    biography text,
    birthday date,
    deathday date,
    "placeOfBirth" character varying,
    "knownForDepartment" character varying,
    departments jsonb DEFAULT '[]'::jsonb NOT NULL,
    "metadataRefreshedAt" timestamp with time zone,
    "searchVector" tsvector,
    "sortName" text,
    disambiguation text,
    "artistType" text,
    "lockedFields" text[] DEFAULT '{}'::text[] NOT NULL,
    CONSTRAINT "CHK_persons_avatarUrl_unkeyed" CHECK ((NOT public.image_is_keyed(("avatarUrl")::text))),
    CONSTRAINT "CK_persons_artistType" CHECK (("artistType" = ANY (ARRAY['person'::text, 'group'::text, 'orchestra'::text, 'choir'::text, 'character'::text, 'other'::text]))),
    CONSTRAINT "CK_persons_disambiguation" CHECK ((disambiguation <> ''::text)),
    CONSTRAINT "CK_persons_lockedFields" CHECK (("lockedFields" <@ ARRAY['name'::text, 'sortName'::text, 'biography'::text, 'avatarUrl'::text]))
);


--
-- Name: persons_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.persons_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: persons_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.persons_id_seq OWNED BY public.persons.id;


--
-- Name: playback_history; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.playback_history (
    id integer NOT NULL,
    "userId" integer NOT NULL,
    "playedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "itemId" integer NOT NULL,
    source text,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: playback_history_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.playback_history_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: playback_history_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.playback_history_id_seq OWNED BY public.playback_history.id;


--
-- Name: playback_qoe_events; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.playback_qoe_events (
    id integer NOT NULL,
    "sessionId" character varying(64) NOT NULL,
    at timestamp with time zone NOT NULL,
    type character varying NOT NULL,
    data jsonb DEFAULT '{}'::jsonb NOT NULL
);


--
-- Name: playback_qoe_events_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.playback_qoe_events_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: playback_qoe_events_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.playback_qoe_events_id_seq OWNED BY public.playback_qoe_events.id;


--
-- Name: playback_qoe_sessions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.playback_qoe_sessions (
    "sessionId" character varying(64) NOT NULL,
    "playbackId" character varying(64),
    "userId" integer,
    "mediaFileId" integer,
    "mediaTitle" character varying,
    "startedAt" timestamp with time zone NOT NULL,
    "lastSeenAt" timestamp with time zone NOT NULL,
    "endedAt" timestamp with time zone,
    "deviceLabel" character varying,
    "systemName" character varying,
    "appVersion" character varying,
    engine character varying,
    cmcd boolean DEFAULT false NOT NULL,
    "cmcdClaimed" boolean DEFAULT false NOT NULL,
    "playMethod" character varying,
    quality character varying,
    "transcodeReasons" jsonb DEFAULT '[]'::jsonb NOT NULL,
    "videoCodec" character varying,
    width integer,
    height integer,
    "decoderName" character varying,
    "hwDecoder" boolean,
    "watchedMs" integer DEFAULT 0 NOT NULL,
    "stallCount" integer DEFAULT 0 NOT NULL,
    "stallMs" integer DEFAULT 0 NOT NULL,
    "droppedFrames" integer,
    "decodedFrames" integer,
    "avgBandwidthBps" double precision,
    "minBandwidthBps" double precision,
    "avgVariantBitrate" double precision,
    "recoveryReloads" integer DEFAULT 0 NOT NULL,
    "errorCount" integer DEFAULT 0 NOT NULL,
    "medianTranscodeSpeed" double precision,
    "stallBufferAheadS" double precision,
    "stallBandwidthBps" double precision,
    "cmcdThroughputBps" double precision,
    "unrecoveredError" boolean DEFAULT false NOT NULL,
    "sampleCount" integer DEFAULT 0 NOT NULL,
    "stallCauseMs" jsonb,
    "stallReasonMs" jsonb,
    pipeline jsonb,
    verdict character varying DEFAULT 'ok'::character varying NOT NULL,
    confidence character varying DEFAULT 'low'::character varying NOT NULL,
    reasons jsonb DEFAULT '[]'::jsonb NOT NULL,
    "playbackVerdict" character varying DEFAULT 'ok'::character varying NOT NULL,
    "playbackConfidence" character varying DEFAULT 'low'::character varying NOT NULL,
    "startupMs" integer,
    "startupCause" character varying,
    "fallbackReloads" integer DEFAULT 0 NOT NULL
);


--
-- Name: playback_states; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.playback_states (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "positionSeconds" double precision DEFAULT '0'::double precision NOT NULL,
    "durationSeconds" double precision DEFAULT '0'::double precision,
    completed boolean DEFAULT false NOT NULL,
    "hiddenFromContinueWatching" boolean DEFAULT false NOT NULL,
    "lastPlayedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "playedAt" timestamp with time zone,
    "userId" integer NOT NULL,
    "mediaFileId" integer,
    "itemId" integer NOT NULL,
    version integer,
    progression double precision,
    locator jsonb,
    CONSTRAINT "CK_playback_states_progression" CHECK (((progression IS NULL) OR ((progression >= (0)::double precision) AND (progression <= (1)::double precision))))
);


--
-- Name: playback_states_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.playback_states_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: playback_states_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.playback_states_id_seq OWNED BY public.playback_states.id;


--
-- Name: playlist_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.playlist_items (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "playlistId" integer NOT NULL,
    "position" integer NOT NULL,
    "addedById" integer,
    "itemId" integer NOT NULL,
    "syncedBy" character varying(255)
);


--
-- Name: playlist_items_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.playlist_items_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: playlist_items_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.playlist_items_id_seq OWNED BY public.playlist_items.id;


--
-- Name: playlist_saves; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.playlist_saves (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "userId" integer NOT NULL,
    "playlistId" integer NOT NULL
);


--
-- Name: playlist_saves_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.playlist_saves_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: playlist_saves_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.playlist_saves_id_seq OWNED BY public.playlist_saves.id;


--
-- Name: playlist_shares; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.playlist_shares (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "playlistId" integer NOT NULL,
    "userId" integer NOT NULL,
    role public.playlist_shares_role_enum DEFAULT 'viewer'::public.playlist_shares_role_enum NOT NULL
);


--
-- Name: playlist_shares_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.playlist_shares_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: playlist_shares_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.playlist_shares_id_seq OWNED BY public.playlist_shares.id;


--
-- Name: playlists; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.playlists (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying(255) NOT NULL,
    "ownerId" integer NOT NULL,
    "autoRemoveWatched" boolean DEFAULT false NOT NULL,
    "autoDownload" boolean DEFAULT false NOT NULL,
    "coverImageUrl" character varying(512),
    "autoPlay" boolean DEFAULT false NOT NULL,
    visibility public.playlists_visibility_enum DEFAULT 'private'::public.playlists_visibility_enum NOT NULL,
    rules jsonb,
    "pluginId" character varying(255),
    CONSTRAINT "CHK_playlists_coverImageUrl_unkeyed" CHECK ((NOT public.image_is_keyed(("coverImageUrl")::text))),
    CONSTRAINT "CK_playlists_rules" CHECK ((jsonb_typeof(rules) = 'object'::text))
);


--
-- Name: playlists_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.playlists_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: playlists_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.playlists_id_seq OWNED BY public.playlists.id;


--
-- Name: plugin_kept_data; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.plugin_kept_data (
    "pluginId" text NOT NULL,
    "signerKeyId" text
);


--
-- Name: plugin_packages; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.plugin_packages (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "pluginId" character varying NOT NULL,
    version character varying NOT NULL,
    archive bytea NOT NULL,
    origin public.plugin_packages_origin_enum NOT NULL,
    signature character varying NOT NULL,
    "verifiedByKeyId" character varying,
    manifest jsonb NOT NULL,
    status public.plugin_packages_status_enum DEFAULT 'active'::public.plugin_packages_status_enum NOT NULL,
    "statusReason" text,
    enabled boolean DEFAULT true NOT NULL,
    "networkInternal" boolean DEFAULT false NOT NULL,
    "cwasmSha256" text,
    "cwasmEngine" text,
    "heldUpdate" jsonb,
    "updatePolicy" public.plugin_packages_update_policy_enum DEFAULT 'auto'::public.plugin_packages_update_policy_enum NOT NULL
);


--
-- Name: plugin_packages_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.plugin_packages_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: plugin_packages_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.plugin_packages_id_seq OWNED BY public.plugin_packages.id;


--
-- Name: plugin_registrations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.plugin_registrations (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "pluginId" character varying NOT NULL,
    "ingestRoots" text[] DEFAULT '{}'::text[] NOT NULL,
    scopes text[] DEFAULT '{}'::text[] NOT NULL,
    manifest jsonb NOT NULL
);


--
-- Name: plugin_registrations_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.plugin_registrations_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: plugin_registrations_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.plugin_registrations_id_seq OWNED BY public.plugin_registrations.id;


--
-- Name: plugin_scheduled_calls; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.plugin_scheduled_calls (
    "pluginId" text NOT NULL,
    key text NOT NULL,
    "runAt" timestamp with time zone NOT NULL,
    payload text NOT NULL,
    attempt integer DEFAULT 0 NOT NULL,
    version bigint NOT NULL
);


--
-- Name: plugin_scheduled_calls_version_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.plugin_scheduled_calls_version_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: plugin_sources; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.plugin_sources (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    url character varying NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    "publicKey" bytea,
    "lastRefreshedAt" timestamp with time zone,
    "lastRefreshError" text,
    "cachedCatalog" jsonb
);


--
-- Name: plugin_sources_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.plugin_sources_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: plugin_sources_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.plugin_sources_id_seq OWNED BY public.plugin_sources.id;


--
-- Name: plugin_user_links; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.plugin_user_links (
    "pluginId" text NOT NULL,
    "userId" integer NOT NULL,
    "linkedAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: podcast_details; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.podcast_details (
    id integer DEFAULT nextval('public.media_details_id_seq'::regclass) NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "mediaId" integer NOT NULL,
    kind text DEFAULT 'podcast'::text NOT NULL,
    "originalLanguage" text,
    author text,
    "feedUrl" text,
    "keepLast" integer,
    "deletePlayed" boolean DEFAULT false NOT NULL,
    "refreshedAt" timestamp with time zone,
    CONSTRAINT "CK_podcast_details_keepLast" CHECK ((("keepLast" >= 1) AND ("keepLast" <= 10000))),
    CONSTRAINT "CK_podcast_details_kind" CHECK ((kind = 'podcast'::text))
);


--
-- Name: podcast_episodes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.podcast_episodes (
    "itemId" integer NOT NULL,
    "mediaId" integer NOT NULL,
    guid text,
    number integer,
    "publishedAt" timestamp with time zone,
    "durationSeconds" integer,
    "enclosureUrl" text,
    CONSTRAINT "CK_podcast_episodes_duration" CHECK (("durationSeconds" > 0)),
    CONSTRAINT "CK_podcast_episodes_guid" CHECK ((guid <> ''::text)),
    CONSTRAINT "CK_podcast_episodes_number" CHECK ((number >= 0))
);


--
-- Name: provider_namespace_generation; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.provider_namespace_generation
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: provider_namespaces; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.provider_namespaces (
    name text NOT NULL,
    "pluginId" text NOT NULL,
    "signerKeyId" text,
    "idPattern" text NOT NULL,
    "case" text NOT NULL,
    label text NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    generation bigint DEFAULT nextval('public.provider_namespace_generation'::regclass) NOT NULL,
    CONSTRAINT "CK_provider_namespaces_case" CHECK (("case" = ANY (ARRAY['preserve'::text, 'lower'::text, 'upper'::text]))),
    CONSTRAINT "CK_provider_namespaces_idPattern" CHECK (((char_length("idPattern") >= 1) AND (char_length("idPattern") <= 256))),
    CONSTRAINT "CK_provider_namespaces_label" CHECK (((char_length(label) >= 1) AND (char_length(label) <= 64))),
    CONSTRAINT "CK_provider_namespaces_name" CHECK (((octet_length(name) <= 84) AND (name ~ '^[a-z][a-z0-9]*(\.[a-z0-9]+)*:[a-z][a-z0-9-]{0,31}$'::text) AND (split_part(name, ':'::text, 1) = "pluginId")))
);


--
-- Name: push_subscriptions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.push_subscriptions (
    id integer NOT NULL,
    "sessionId" integer NOT NULL,
    platform text NOT NULL,
    sub text,
    endpoint text,
    p256dh text NOT NULL,
    auth text NOT NULL,
    locale text DEFAULT 'en'::text NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT "CHK_push_subscriptions_kind" CHECK (((platform = 'web'::text) = ((endpoint IS NOT NULL) AND (sub IS NULL)))),
    CONSTRAINT push_subscriptions_platform_check CHECK ((platform = ANY (ARRAY['apns'::text, 'fcm'::text, 'web'::text])))
);


--
-- Name: push_subscriptions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.push_subscriptions_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: push_subscriptions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.push_subscriptions_id_seq OWNED BY public.push_subscriptions.id;


--
-- Name: quality_definitions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.quality_definitions (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "qualityId" integer NOT NULL,
    title character varying NOT NULL,
    "minSize" double precision DEFAULT '0'::double precision NOT NULL,
    "preferredSize" double precision DEFAULT '0'::double precision NOT NULL,
    "maxSize" double precision DEFAULT '0'::double precision NOT NULL,
    family text DEFAULT 'video'::text NOT NULL,
    CONSTRAINT "CK_quality_definitions_family" CHECK ((family = ANY (ARRAY['video'::text, 'audio'::text, 'text'::text, 'image'::text])))
);


--
-- Name: quality_definitions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.quality_definitions_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: quality_definitions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.quality_definitions_id_seq OWNED BY public.quality_definitions.id;


--
-- Name: quality_profiles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.quality_profiles (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    cutoff integer NOT NULL,
    items jsonb NOT NULL,
    "upgradeAllowed" boolean DEFAULT false NOT NULL,
    "resolutionUpgradeOnly" boolean DEFAULT false NOT NULL,
    "minCustomFormatScore" integer DEFAULT 0 NOT NULL,
    family text DEFAULT 'video'::text NOT NULL,
    CONSTRAINT "CK_quality_profiles_family" CHECK ((family = ANY (ARRAY['video'::text, 'audio'::text, 'text'::text, 'image'::text])))
);


--
-- Name: quality_profiles_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.quality_profiles_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: quality_profiles_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.quality_profiles_id_seq OWNED BY public.quality_profiles.id;


--
-- Name: recommendation_dismissals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.recommendation_dismissals (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "userId" integer NOT NULL,
    "mediaId" integer NOT NULL
);


--
-- Name: recommendation_dismissals_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.recommendation_dismissals_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: recommendation_dismissals_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.recommendation_dismissals_id_seq OWNED BY public.recommendation_dismissals.id;


--
-- Name: refresh_tokens; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.refresh_tokens (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "userId" integer NOT NULL,
    "tokenHash" character varying(64) NOT NULL,
    "expiresAt" timestamp with time zone NOT NULL,
    "revokedAt" timestamp with time zone,
    "userAgent" character varying(255),
    "lastUsedAt" timestamp with time zone,
    "sessionId" integer CONSTRAINT "refresh_tokens_familyId_not_null" NOT NULL,
    "parentId" integer
);


--
-- Name: refresh_tokens_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.refresh_tokens_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: refresh_tokens_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.refresh_tokens_id_seq OWNED BY public.refresh_tokens.id;


--
-- Name: remote_control_grants; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.remote_control_grants (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    code character varying(12),
    "deviceId" character varying NOT NULL,
    "ownerUserId" integer NOT NULL,
    "granteeUserId" integer,
    "deviceName" character varying NOT NULL,
    "codeExpiresAt" timestamp with time zone NOT NULL
);


--
-- Name: remote_control_grants_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.remote_control_grants_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: remote_control_grants_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.remote_control_grants_id_seq OWNED BY public.remote_control_grants.id;


--
-- Name: request_comments; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.request_comments (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    message text NOT NULL,
    "requestId" integer NOT NULL,
    "userId" integer NOT NULL
);


--
-- Name: request_comments_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.request_comments_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: request_comments_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.request_comments_id_seq OWNED BY public.request_comments.id;


--
-- Name: request_watchers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.request_watchers (
    "requestId" integer NOT NULL,
    "userId" integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: requests; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.requests (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "mediaType" text NOT NULL,
    title character varying NOT NULL,
    status public.requests_status_enum DEFAULT 'pending'::public.requests_status_enum NOT NULL,
    "declinedReason" text,
    seasons jsonb,
    "userId" integer NOT NULL,
    "approvedById" integer,
    "qualityProfileId" integer,
    "languageProfileId" integer,
    "libraryId" integer,
    "mediaId" integer,
    "posterUrl" text,
    "fanartUrl" text,
    kind public.requests_kind_enum DEFAULT 'add'::public.requests_kind_enum NOT NULL,
    provider text NOT NULL,
    "externalId" text NOT NULL,
    "folderId" integer,
    wants jsonb,
    "namespaceGeneration" bigint,
    recordings text[],
    "trackCount" integer,
    "monitorNewSeasons" boolean,
    "decidedAt" timestamp with time zone,
    "parentId" integer,
    attempts smallint DEFAULT 0 NOT NULL,
    CONSTRAINT "CHK_requests_fanartUrl_unkeyed" CHECK ((NOT public.image_is_keyed("fanartUrl"))),
    CONSTRAINT "CHK_requests_posterUrl_unkeyed" CHECK ((NOT public.image_is_keyed("posterUrl"))),
    CONSTRAINT "CK_requests_externalId" CHECK ((("externalId" <> ''::text) AND ((provider <> ALL (ARRAY['tmdb'::text, 'tvdb'::text])) OR ("externalId" ~ '^[1-9][0-9]{0,8}$'::text)) AND ((provider <> 'openlibrary'::text) OR ("externalId" ~ '^OL[1-9][0-9]*W$'::text)) AND ((provider <> 'musicbrainz'::text) OR ("externalId" ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'::text)))),
    CONSTRAINT "CK_requests_mediaType" CHECK (("mediaType" = ANY (ARRAY['movie'::text, 'series'::text, 'book'::text, 'comic'::text, 'album'::text, 'podcast'::text]))),
    CONSTRAINT "CK_requests_monitorNewSeasons" CHECK ((("monitorNewSeasons" IS NULL) OR ("mediaType" = 'series'::text) OR (("mediaType" = 'book'::text) AND ("parentId" IS NULL)))),
    CONSTRAINT "CK_requests_plugin_externalId" CHECK (((provider !~~ '%:%'::text) OR ((char_length("externalId") >= 1) AND (char_length("externalId") <= 128)))),
    CONSTRAINT "CK_requests_provider" CHECK (((octet_length(provider) <= 84) AND ((provider ~ '^[a-z][a-z0-9]{1,31}$'::text) OR (provider ~ '^[a-z][a-z0-9]*(\.[a-z0-9]+)*:[a-z][a-z0-9-]{0,31}$'::text)))),
    CONSTRAINT "CK_requests_recordings" CHECK (((recordings IS NULL) OR (("mediaType" = 'album'::text) AND (kind = 'add'::public.requests_kind_enum) AND (cardinality(recordings) > 0)))),
    CONSTRAINT "CK_requests_trackCount" CHECK ((("trackCount" IS NULL) OR (recordings IS NOT NULL))),
    CONSTRAINT "CK_requests_wants" CHECK (((("mediaType" = ANY (ARRAY['book'::text, 'album'::text])) AND (kind = 'add'::public.requests_kind_enum)) = (wants IS NOT NULL)))
);


--
-- Name: requests_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.requests_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: requests_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.requests_id_seq OWNED BY public.requests.id;


--
-- Name: role_default_libraries; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.role_default_libraries (
    "roleId" integer NOT NULL,
    "libraryId" integer NOT NULL
);


--
-- Name: roles; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.roles (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    permissions jsonb DEFAULT '[]'::jsonb NOT NULL,
    "isDefault" boolean DEFAULT false NOT NULL,
    "maxStreams" integer,
    "maxTranscodes" integer,
    "maxBitrateKbps" integer,
    "maxHeight" integer,
    "maxAge" smallint,
    "downloadsConcurrent" integer,
    "downloadsPerPeriod" integer,
    "downloadPeriodDays" integer,
    "downloadRateKbps" integer,
    "unratedVisible" boolean DEFAULT false NOT NULL,
    "downloadsAllowed" boolean DEFAULT true NOT NULL,
    CONSTRAINT "CK_roles_permissions" CHECK ((jsonb_typeof(permissions) = 'array'::text)),
    CONSTRAINT "roles_downloadPeriodDays_check" CHECK (("downloadPeriodDays" >= 1)),
    CONSTRAINT "roles_downloadRateKbps_check" CHECK (("downloadRateKbps" >= 1)),
    CONSTRAINT "roles_downloadsConcurrent_check" CHECK (("downloadsConcurrent" >= 1)),
    CONSTRAINT "roles_downloadsPerPeriod_check" CHECK (("downloadsPerPeriod" >= 1)),
    CONSTRAINT "roles_maxAge_check" CHECK ((("maxAge" >= 0) AND ("maxAge" <= 99))),
    CONSTRAINT "roles_maxBitrateKbps_check" CHECK (("maxBitrateKbps" >= 1)),
    CONSTRAINT "roles_maxHeight_check" CHECK (("maxHeight" >= 1)),
    CONSTRAINT "roles_maxStreams_check" CHECK (("maxStreams" >= 1)),
    CONSTRAINT "roles_maxTranscodes_check" CHECK (("maxTranscodes" >= 1))
);


--
-- Name: roles_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.roles_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: roles_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.roles_id_seq OWNED BY public.roles.id;


--
-- Name: scene_mappings; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.scene_mappings (
    "tvdbId" integer NOT NULL,
    entries jsonb,
    "fetchedAt" timestamp with time zone
);


--
-- Name: series_details; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.series_details (
    id integer DEFAULT nextval('public.media_details_id_seq'::regclass) NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "mediaId" integer NOT NULL,
    kind text DEFAULT 'series'::text NOT NULL,
    tagline character varying,
    popularity double precision,
    "voteCount" integer,
    "originalLanguage" character varying,
    "productionCountries" jsonb,
    "productionCompanies" jsonb,
    videos jsonb,
    keywords jsonb,
    CONSTRAINT "CK_series_details_kind" CHECK ((kind = 'series'::text))
);


--
-- Name: series_watches; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.series_watches (
    "userId" integer NOT NULL,
    "collectionId" integer NOT NULL,
    "libraryId" integer NOT NULL,
    wants jsonb NOT NULL,
    since date DEFAULT CURRENT_DATE NOT NULL,
    "refreshedAt" timestamp with time zone,
    "failedAdds" integer DEFAULT 0 NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "requestId" integer
);


--
-- Name: sessions; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sessions (
    id integer NOT NULL,
    "userId" integer NOT NULL,
    method text,
    "userAgent" character varying(255),
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "lastSeenAt" timestamp with time zone DEFAULT now() NOT NULL,
    "revokedAt" timestamp with time zone,
    "providerId" integer,
    subject text,
    sid text,
    "idToken" text,
    client text
);


--
-- Name: sessions_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.sessions_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: sessions_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.sessions_id_seq OWNED BY public.sessions.id;


--
-- Name: subtitle_blacklist; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.subtitle_blacklist (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "providerType" character varying NOT NULL,
    "providerFileId" character varying NOT NULL,
    language character varying,
    "sourceTitle" character varying,
    reason character varying,
    "mediaId" integer
);


--
-- Name: subtitle_blacklist_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.subtitle_blacklist_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: subtitle_blacklist_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.subtitle_blacklist_id_seq OWNED BY public.subtitle_blacklist.id;


--
-- Name: subtitle_files; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.subtitle_files (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    language character varying NOT NULL,
    forced boolean DEFAULT false NOT NULL,
    "hearingImpaired" boolean DEFAULT false NOT NULL,
    "providerType" public.subtitle_files_providertype_enum NOT NULL,
    "providerFileId" character varying,
    "filePath" character varying,
    status public.subtitle_files_status_enum DEFAULT 'downloaded'::public.subtitle_files_status_enum NOT NULL,
    "streamIndex" integer,
    codec character varying,
    score integer DEFAULT 0 NOT NULL,
    synced boolean DEFAULT false NOT NULL,
    "syncOffset" integer,
    locked boolean DEFAULT false NOT NULL,
    tags jsonb DEFAULT '[]'::jsonb NOT NULL,
    "mediaId" integer NOT NULL,
    "itemId" integer,
    "mediaFileId" integer,
    "hashMatched" boolean DEFAULT false NOT NULL,
    "sourceStreamIndex" integer,
    "translationProviderId" integer,
    "translationEngine" character varying,
    "translationModel" character varying,
    "translationProviderName" character varying,
    "errorMessage" text,
    "syncFailed" boolean DEFAULT false NOT NULL,
    CONSTRAINT "CK_subtitle_files_tags" CHECK ((jsonb_typeof(tags) = 'array'::text))
);


--
-- Name: subtitle_files_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.subtitle_files_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: subtitle_files_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.subtitle_files_id_seq OWNED BY public.subtitle_files.id;


--
-- Name: subtitle_provider_stats; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.subtitle_provider_stats (
    id integer NOT NULL,
    "queryDate" timestamp with time zone DEFAULT now() NOT NULL,
    "queryType" character varying DEFAULT 'search'::character varying NOT NULL,
    "responseTimeMs" integer DEFAULT 0 NOT NULL,
    "resultCount" integer DEFAULT 0 NOT NULL,
    "errorMessage" text,
    "providerId" integer
);


--
-- Name: subtitle_provider_stats_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.subtitle_provider_stats_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: subtitle_provider_stats_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.subtitle_provider_stats_id_seq OWNED BY public.subtitle_provider_stats.id;


--
-- Name: subtitle_providers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.subtitle_providers (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    type public.subtitle_providers_type_enum NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    settings jsonb DEFAULT '{}'::jsonb NOT NULL,
    priority integer DEFAULT 25 NOT NULL
);


--
-- Name: subtitle_providers_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.subtitle_providers_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: subtitle_providers_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.subtitle_providers_id_seq OWNED BY public.subtitle_providers.id;


--
-- Name: track_details; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.track_details (
    "itemId" integer NOT NULL,
    "mediaId" integer NOT NULL,
    "discNumber" integer DEFAULT 1 NOT NULL,
    "discTitle" text,
    "position" integer NOT NULL,
    "trackNumber" integer,
    label text,
    "recordingMbid" uuid,
    "releaseTrackMbid" uuid,
    isrc text,
    "durationMs" integer,
    explicit boolean DEFAULT false NOT NULL,
    gain real,
    peak real,
    popularity double precision,
    "orphanedAt" timestamp with time zone,
    "searchText" text,
    CONSTRAINT "CK_track_details_disc" CHECK ((("discNumber" >= 1) AND ("discNumber" <= 999))),
    CONSTRAINT "CK_track_details_discTitle" CHECK (("discTitle" <> ''::text)),
    CONSTRAINT "CK_track_details_duration" CHECK (("durationMs" > 0)),
    CONSTRAINT "CK_track_details_gain" CHECK (((gain >= ('-100'::integer)::double precision) AND (gain <= (100)::double precision))),
    CONSTRAINT "CK_track_details_isrc" CHECK ((isrc ~ '^[A-Z]{2}[A-Z0-9]{3}[0-9]{7}$'::text)),
    CONSTRAINT "CK_track_details_label" CHECK ((label <> ''::text)),
    CONSTRAINT "CK_track_details_number" CHECK ((("trackNumber" >= 0) AND ("trackNumber" <= 9999))),
    CONSTRAINT "CK_track_details_peak" CHECK ((peak > (0)::double precision)),
    CONSTRAINT "CK_track_details_popularity" CHECK ((popularity >= (0)::double precision)),
    CONSTRAINT "CK_track_details_position" CHECK (("position" >= 1))
);


--
-- Name: translation_providers; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.translation_providers (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    name character varying NOT NULL,
    engine public.translation_providers_engine_enum NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    "isDefault" boolean DEFAULT false NOT NULL,
    settings jsonb DEFAULT '{}'::jsonb NOT NULL
);


--
-- Name: translation_providers_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.translation_providers_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: translation_providers_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.translation_providers_id_seq OWNED BY public.translation_providers.id;


--
-- Name: user_external_ids; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_external_ids (
    provider text NOT NULL,
    "externalId" text NOT NULL,
    "userId" integer NOT NULL
);


--
-- Name: user_follows; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_follows (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    "followerId" integer NOT NULL,
    "followingId" integer NOT NULL,
    status public.user_follows_status_enum DEFAULT 'accepted'::public.user_follows_status_enum NOT NULL
);


--
-- Name: user_follows_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.user_follows_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: user_follows_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.user_follows_id_seq OWNED BY public.user_follows.id;


--
-- Name: user_identities; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_identities (
    id integer NOT NULL,
    "userId" integer NOT NULL,
    "providerId" integer NOT NULL,
    subject text NOT NULL,
    email text,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "lastLoginAt" timestamp with time zone
);


--
-- Name: user_identities_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.user_identities_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: user_identities_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.user_identities_id_seq OWNED BY public.user_identities.id;


--
-- Name: user_quotas; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.user_quotas (
    "userId" integer NOT NULL,
    kind text NOT NULL,
    "limit" integer NOT NULL,
    CONSTRAINT "CK_user_quotas_kind" CHECK ((kind = ANY (ARRAY['movie'::text, 'series'::text, 'book'::text, 'comic'::text, 'album'::text, 'podcast'::text]))),
    CONSTRAINT "CK_user_quotas_limit" CHECK (("limit" <> 0))
);


--
-- Name: users; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.users (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    username character varying NOT NULL,
    email character varying,
    "passwordHash" character varying,
    "roleId" integer,
    "mediaServerType" public.users_mediaservertype_enum DEFAULT 'local'::public.users_mediaservertype_enum NOT NULL,
    "mediaServerId" character varying,
    avatar character varying,
    "lastLogin" timestamp with time zone,
    "isAdmin" boolean DEFAULT false NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    "requirePasswordChange" boolean DEFAULT false NOT NULL,
    "quotaPeriodDays" integer DEFAULT 7 NOT NULL,
    "libraryOrder" jsonb DEFAULT '[]'::jsonb NOT NULL,
    "hiddenLibraryIds" jsonb DEFAULT '[]'::jsonb NOT NULL,
    "profileVisibility" public.users_profilevisibility_enum DEFAULT 'private'::public.users_profilevisibility_enum NOT NULL,
    "shareTastes" boolean DEFAULT false NOT NULL,
    "shareRecommendations" boolean DEFAULT false NOT NULL,
    "shareWatchHistory" boolean DEFAULT false NOT NULL,
    "shareLikes" boolean DEFAULT false NOT NULL,
    "shareDisabled" boolean DEFAULT false NOT NULL,
    "shareStats" boolean DEFAULT false NOT NULL,
    "hideSpoilers" boolean DEFAULT false NOT NULL,
    "spoilerHideStills" boolean DEFAULT true NOT NULL,
    "spoilerHideOverviews" boolean DEFAULT true NOT NULL,
    "spoilerHideTitles" boolean DEFAULT true NOT NULL,
    "edlEnabled" boolean DEFAULT true NOT NULL,
    "edlAutoSkipCommercials" boolean DEFAULT true NOT NULL,
    "sessionSync" boolean DEFAULT false NOT NULL,
    "sessionKinds" text[],
    "whatsNewEnabled" boolean DEFAULT true NOT NULL,
    "whatsNewSeen" text,
    "pushMuted" text[] DEFAULT '{}'::text[] NOT NULL,
    "maxStreams" integer,
    "maxTranscodes" integer,
    "maxBitrateKbps" integer,
    "maxHeight" integer,
    "maxAge" smallint,
    "downloadsConcurrent" integer,
    "downloadsPerPeriod" integer,
    "downloadPeriodDays" integer,
    "downloadRateKbps" integer,
    "unratedVisible" boolean,
    "downloadsAllowed" boolean,
    CONSTRAINT "CHK_users_avatar_unkeyed" CHECK ((NOT public.image_is_keyed((avatar)::text))),
    CONSTRAINT "users_downloadPeriodDays_check" CHECK (("downloadPeriodDays" >= 1)),
    CONSTRAINT "users_downloadRateKbps_check" CHECK (("downloadRateKbps" >= 1)),
    CONSTRAINT "users_downloadsConcurrent_check" CHECK (("downloadsConcurrent" >= 1)),
    CONSTRAINT "users_downloadsPerPeriod_check" CHECK (("downloadsPerPeriod" >= 1)),
    CONSTRAINT "users_maxAge_check" CHECK ((("maxAge" >= 0) AND ("maxAge" <= 99))),
    CONSTRAINT "users_maxBitrateKbps_check" CHECK (("maxBitrateKbps" >= 1)),
    CONSTRAINT "users_maxHeight_check" CHECK (("maxHeight" >= 1)),
    CONSTRAINT "users_maxStreams_check" CHECK (("maxStreams" >= 1)),
    CONSTRAINT "users_maxTranscodes_check" CHECK (("maxTranscodes" >= 1)),
    CONSTRAINT "users_sessionKinds_check" CHECK (("sessionKinds" <@ ARRAY['movie'::text, 'series'::text, 'book'::text, 'comic'::text, 'album'::text, 'podcast'::text]))
);


--
-- Name: users_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.users_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: users_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.users_id_seq OWNED BY public.users.id;


--
-- Name: wants_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.wants_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: wants_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.wants_id_seq OWNED BY public.wants.id;


--
-- Name: watch_parties; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.watch_parties (
    id integer NOT NULL,
    name text NOT NULL,
    "ownerId" integer NOT NULL,
    "mediaFileId" integer,
    "inviteToken" text NOT NULL,
    policy text DEFAULT 'everyone'::text NOT NULL,
    "scheduledAt" timestamp with time zone,
    status text NOT NULL,
    "position" double precision DEFAULT 0 NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "startedAt" timestamp with time zone,
    "endedAt" timestamp with time zone,
    "reactionsEnabled" boolean DEFAULT true NOT NULL,
    "chatEnabled" boolean DEFAULT true NOT NULL,
    "linkSharing" boolean DEFAULT true NOT NULL,
    "playlistId" integer,
    public boolean DEFAULT false NOT NULL,
    cover jsonb,
    "hostId" integer,
    "itemId" integer,
    rotation boolean DEFAULT false NOT NULL,
    CONSTRAINT "CHK_watch_parties_item_file" CHECK ((("itemId" IS NOT NULL) OR ("mediaFileId" IS NULL))),
    CONSTRAINT "CHK_watch_parties_item_started" CHECK (((status <> 'live'::text) OR ("itemId" IS NOT NULL))),
    CONSTRAINT "CHK_watch_parties_name" CHECK (((char_length(name) >= 1) AND (char_length(name) <= 80))),
    CONSTRAINT "CHK_watch_parties_policy" CHECK ((policy = ANY (ARRAY['everyone'::text, 'host_only'::text]))),
    CONSTRAINT "CHK_watch_parties_status" CHECK ((status = ANY (ARRAY['scheduled'::text, 'live'::text, 'ended'::text])))
);


--
-- Name: watch_parties_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.watch_parties_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: watch_parties_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.watch_parties_id_seq OWNED BY public.watch_parties.id;


--
-- Name: watch_party_invitees; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.watch_party_invitees (
    "partyId" integer NOT NULL,
    "userId" integer NOT NULL,
    source text DEFAULT 'invite'::text NOT NULL,
    CONSTRAINT "CHK_watch_party_invitees_source" CHECK ((source = ANY (ARRAY['invite'::text, 'link'::text, 'public'::text, 'kicked'::text])))
);


--
-- Name: watch_party_items; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.watch_party_items (
    "partyId" integer NOT NULL,
    "position" integer NOT NULL,
    "mediaFileId" integer,
    "itemId" integer NOT NULL,
    "addedBy" integer
);


--
-- Name: watch_party_messages; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.watch_party_messages (
    "partyId" integer NOT NULL,
    id bigint NOT NULL,
    "userId" integer,
    username text,
    text text NOT NULL,
    system jsonb,
    "sentAt" timestamp with time zone NOT NULL
);


--
-- Name: watch_party_proposals; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.watch_party_proposals (
    id integer NOT NULL,
    "partyId" integer NOT NULL,
    "proposedBy" integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "itemId" integer NOT NULL
);


--
-- Name: watch_party_proposals_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.watch_party_proposals_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: watch_party_proposals_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.watch_party_proposals_id_seq OWNED BY public.watch_party_proposals.id;


--
-- Name: watch_party_votes; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.watch_party_votes (
    "proposalId" integer NOT NULL,
    "userId" integer NOT NULL,
    value smallint DEFAULT 1 NOT NULL,
    CONSTRAINT "CHK_watch_party_votes_value" CHECK ((value = ANY (ARRAY['-1'::integer, 1])))
);


--
-- Name: worker_tokens; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.worker_tokens (
    id integer NOT NULL,
    name text NOT NULL,
    "tokenHash" text NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "lastSeenAt" timestamp with time zone,
    "revokedAt" timestamp with time zone,
    "pathAccess" text DEFAULT 'none'::text NOT NULL,
    "pathMappings" jsonb DEFAULT '[]'::jsonb NOT NULL,
    CONSTRAINT "worker_tokens_pathAccess_check" CHECK (("pathAccess" = ANY (ARRAY['none'::text, 'shared'::text])))
);


--
-- Name: worker_tokens_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.worker_tokens_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: worker_tokens_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.worker_tokens_id_seq OWNED BY public.worker_tokens.id;


--
-- Name: works; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.works (
    id integer NOT NULL,
    "createdAt" timestamp with time zone DEFAULT now() NOT NULL,
    "updatedAt" timestamp with time zone DEFAULT now() NOT NULL,
    mbid uuid,
    title text NOT NULL,
    "parentWorkId" integer,
    "composerPersonId" integer,
    "searchVector" tsvector,
    CONSTRAINT "CK_works_parent" CHECK (("parentWorkId" IS DISTINCT FROM id)),
    CONSTRAINT "CK_works_title" CHECK ((title <> ''::text))
);


--
-- Name: works_id_seq; Type: SEQUENCE; Schema: public; Owner: -
--

CREATE SEQUENCE public.works_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


--
-- Name: works_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: -
--

ALTER SEQUENCE public.works_id_seq OWNED BY public.works.id;


--
-- Name: acquisition_events id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.acquisition_events ALTER COLUMN id SET DEFAULT nextval('public.acquisition_events_id_seq'::regclass);


--
-- Name: acquisition_queue id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.acquisition_queue ALTER COLUMN id SET DEFAULT nextval('public.acquisition_queue_id_seq'::regclass);


--
-- Name: annotations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.annotations ALTER COLUMN id SET DEFAULT nextval('public.annotations_id_seq'::regclass);


--
-- Name: api_keys id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.api_keys ALTER COLUMN id SET DEFAULT nextval('public.api_keys_id_seq'::regclass);


--
-- Name: app_settings id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.app_settings ALTER COLUMN id SET DEFAULT nextval('public.app_settings_id_seq'::regclass);


--
-- Name: auto_approval_rules id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.auto_approval_rules ALTER COLUMN id SET DEFAULT nextval('public.auto_approval_rules_id_seq'::regclass);


--
-- Name: book_sends id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_sends ALTER COLUMN id SET DEFAULT nextval('public.book_sends_id_seq'::regclass);


--
-- Name: cleanup_candidates id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_candidates ALTER COLUMN id SET DEFAULT nextval('public.cleanup_candidates_id_seq'::regclass);


--
-- Name: cleanup_exclusions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_exclusions ALTER COLUMN id SET DEFAULT nextval('public.cleanup_exclusions_id_seq'::regclass);


--
-- Name: cleanup_rules id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_rules ALTER COLUMN id SET DEFAULT nextval('public.cleanup_rules_id_seq'::regclass);


--
-- Name: client_codecs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_codecs ALTER COLUMN id SET DEFAULT nextval('public.client_codecs_id_seq'::regclass);


--
-- Name: collection_entries id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_entries ALTER COLUMN id SET DEFAULT nextval('public.collection_entries_id_seq'::regclass);


--
-- Name: collections id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collections ALTER COLUMN id SET DEFAULT nextval('public.collections_id_seq'::regclass);


--
-- Name: commands id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.commands ALTER COLUMN id SET DEFAULT nextval('public.commands_id_seq'::regclass);


--
-- Name: content_recommendations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.content_recommendations ALTER COLUMN id SET DEFAULT nextval('public.content_recommendations_id_seq'::regclass);


--
-- Name: custom_formats id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.custom_formats ALTER COLUMN id SET DEFAULT nextval('public.custom_formats_id_seq'::regclass);


--
-- Name: derived_audio id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.derived_audio ALTER COLUMN id SET DEFAULT nextval('public.derived_audio_id_seq'::regclass);


--
-- Name: device_tokens id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.device_tokens ALTER COLUMN id SET DEFAULT nextval('public.device_tokens_id_seq'::regclass);


--
-- Name: editions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.editions ALTER COLUMN id SET DEFAULT nextval('public.editions_id_seq'::regclass);


--
-- Name: email_devices id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_devices ALTER COLUMN id SET DEFAULT nextval('public.email_devices_id_seq'::regclass);


--
-- Name: item_credits id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_credits ALTER COLUMN id SET DEFAULT nextval('public.item_credits_id_seq'::regclass);


--
-- Name: item_groups id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_groups ALTER COLUMN id SET DEFAULT nextval('public.item_groups_id_seq'::regclass);


--
-- Name: item_markers id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_markers ALTER COLUMN id SET DEFAULT nextval('public.item_markers_id_seq'::regclass);


--
-- Name: items id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.items ALTER COLUMN id SET DEFAULT nextval('public.items_id_seq'::regclass);


--
-- Name: jobs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.jobs ALTER COLUMN id SET DEFAULT nextval('public.jobs_id_seq'::regclass);


--
-- Name: language_profiles id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.language_profiles ALTER COLUMN id SET DEFAULT nextval('public.language_profiles_id_seq'::regclass);


--
-- Name: libraries id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.libraries ALTER COLUMN id SET DEFAULT nextval('public.libraries_id_seq'::regclass);


--
-- Name: library_folders id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.library_folders ALTER COLUMN id SET DEFAULT nextval('public.library_folders_id_seq'::regclass);


--
-- Name: library_user_access id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.library_user_access ALTER COLUMN id SET DEFAULT nextval('public.library_user_access_id_seq'::regclass);


--
-- Name: likes id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes ALTER COLUMN id SET DEFAULT nextval('public.likes_id_seq'::regclass);


--
-- Name: livetv_channel_streams id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_channel_streams ALTER COLUMN id SET DEFAULT nextval('public.livetv_channel_streams_id_seq'::regclass);


--
-- Name: livetv_channels id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_channels ALTER COLUMN id SET DEFAULT nextval('public.livetv_channels_id_seq'::regclass);


--
-- Name: livetv_group_access id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_group_access ALTER COLUMN id SET DEFAULT nextval('public.livetv_group_access_id_seq'::regclass);


--
-- Name: livetv_guide_channels id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_guide_channels ALTER COLUMN id SET DEFAULT nextval('public.livetv_guide_channels_id_seq'::regclass);


--
-- Name: livetv_guide_sources id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_guide_sources ALTER COLUMN id SET DEFAULT nextval('public.livetv_guide_sources_id_seq'::regclass);


--
-- Name: livetv_programs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_programs ALTER COLUMN id SET DEFAULT nextval('public.livetv_programs_id_seq'::regclass);


--
-- Name: livetv_sources id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_sources ALTER COLUMN id SET DEFAULT nextval('public.livetv_sources_id_seq'::regclass);


--
-- Name: livetv_user_channel_prefs id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_user_channel_prefs ALTER COLUMN id SET DEFAULT nextval('public.livetv_user_channel_prefs_id_seq'::regclass);


--
-- Name: lyrics id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lyrics ALTER COLUMN id SET DEFAULT nextval('public.lyrics_id_seq'::regclass);


--
-- Name: media id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media ALTER COLUMN id SET DEFAULT nextval('public.media_id_seq'::regclass);


--
-- Name: media_credits id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_credits ALTER COLUMN id SET DEFAULT nextval('public.media_credits_id_seq'::regclass);


--
-- Name: media_file_scans id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_file_scans ALTER COLUMN id SET DEFAULT nextval('public.media_file_scans_id_seq'::regclass);


--
-- Name: media_files id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_files ALTER COLUMN id SET DEFAULT nextval('public.media_files_id_seq'::regclass);


--
-- Name: media_issue_comments id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issue_comments ALTER COLUMN id SET DEFAULT nextval('public.media_issue_comments_id_seq'::regclass);


--
-- Name: media_issues id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issues ALTER COLUMN id SET DEFAULT nextval('public.media_issues_id_seq'::regclass);


--
-- Name: media_servers id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_servers ALTER COLUMN id SET DEFAULT nextval('public.media_servers_id_seq'::regclass);


--
-- Name: movie_details id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.movie_details ALTER COLUMN id SET DEFAULT nextval('public.media_details_id_seq'::regclass);


--
-- Name: notification_connections id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notification_connections ALTER COLUMN id SET DEFAULT nextval('public.notification_connections_id_seq'::regclass);


--
-- Name: oidc_logins id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oidc_logins ALTER COLUMN id SET DEFAULT nextval('public.oidc_logins_id_seq'::regclass);


--
-- Name: oidc_providers id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oidc_providers ALTER COLUMN id SET DEFAULT nextval('public.oidc_providers_id_seq'::regclass);


--
-- Name: optimize_profiles id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.optimize_profiles ALTER COLUMN id SET DEFAULT nextval('public.optimize_profiles_id_seq'::regclass);


--
-- Name: pairing_requests id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.pairing_requests ALTER COLUMN id SET DEFAULT nextval('public.pairing_requests_id_seq'::regclass);


--
-- Name: persons id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.persons ALTER COLUMN id SET DEFAULT nextval('public.persons_id_seq'::regclass);


--
-- Name: playback_history id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_history ALTER COLUMN id SET DEFAULT nextval('public.playback_history_id_seq'::regclass);


--
-- Name: playback_qoe_events id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_qoe_events ALTER COLUMN id SET DEFAULT nextval('public.playback_qoe_events_id_seq'::regclass);


--
-- Name: playback_states id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_states ALTER COLUMN id SET DEFAULT nextval('public.playback_states_id_seq'::regclass);


--
-- Name: playlist_items id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_items ALTER COLUMN id SET DEFAULT nextval('public.playlist_items_id_seq'::regclass);


--
-- Name: playlist_saves id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_saves ALTER COLUMN id SET DEFAULT nextval('public.playlist_saves_id_seq'::regclass);


--
-- Name: playlist_shares id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_shares ALTER COLUMN id SET DEFAULT nextval('public.playlist_shares_id_seq'::regclass);


--
-- Name: playlists id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlists ALTER COLUMN id SET DEFAULT nextval('public.playlists_id_seq'::regclass);


--
-- Name: plugin_packages id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_packages ALTER COLUMN id SET DEFAULT nextval('public.plugin_packages_id_seq'::regclass);


--
-- Name: plugin_registrations id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_registrations ALTER COLUMN id SET DEFAULT nextval('public.plugin_registrations_id_seq'::regclass);


--
-- Name: plugin_sources id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_sources ALTER COLUMN id SET DEFAULT nextval('public.plugin_sources_id_seq'::regclass);


--
-- Name: push_subscriptions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.push_subscriptions ALTER COLUMN id SET DEFAULT nextval('public.push_subscriptions_id_seq'::regclass);


--
-- Name: quality_definitions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.quality_definitions ALTER COLUMN id SET DEFAULT nextval('public.quality_definitions_id_seq'::regclass);


--
-- Name: quality_profiles id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.quality_profiles ALTER COLUMN id SET DEFAULT nextval('public.quality_profiles_id_seq'::regclass);


--
-- Name: recommendation_dismissals id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.recommendation_dismissals ALTER COLUMN id SET DEFAULT nextval('public.recommendation_dismissals_id_seq'::regclass);


--
-- Name: refresh_tokens id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_tokens ALTER COLUMN id SET DEFAULT nextval('public.refresh_tokens_id_seq'::regclass);


--
-- Name: remote_control_grants id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.remote_control_grants ALTER COLUMN id SET DEFAULT nextval('public.remote_control_grants_id_seq'::regclass);


--
-- Name: request_comments id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.request_comments ALTER COLUMN id SET DEFAULT nextval('public.request_comments_id_seq'::regclass);


--
-- Name: requests id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.requests ALTER COLUMN id SET DEFAULT nextval('public.requests_id_seq'::regclass);


--
-- Name: roles id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.roles ALTER COLUMN id SET DEFAULT nextval('public.roles_id_seq'::regclass);


--
-- Name: sessions id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sessions ALTER COLUMN id SET DEFAULT nextval('public.sessions_id_seq'::regclass);


--
-- Name: subtitle_blacklist id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_blacklist ALTER COLUMN id SET DEFAULT nextval('public.subtitle_blacklist_id_seq'::regclass);


--
-- Name: subtitle_files id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_files ALTER COLUMN id SET DEFAULT nextval('public.subtitle_files_id_seq'::regclass);


--
-- Name: subtitle_provider_stats id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_provider_stats ALTER COLUMN id SET DEFAULT nextval('public.subtitle_provider_stats_id_seq'::regclass);


--
-- Name: subtitle_providers id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_providers ALTER COLUMN id SET DEFAULT nextval('public.subtitle_providers_id_seq'::regclass);


--
-- Name: translation_providers id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.translation_providers ALTER COLUMN id SET DEFAULT nextval('public.translation_providers_id_seq'::regclass);


--
-- Name: user_follows id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_follows ALTER COLUMN id SET DEFAULT nextval('public.user_follows_id_seq'::regclass);


--
-- Name: user_identities id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_identities ALTER COLUMN id SET DEFAULT nextval('public.user_identities_id_seq'::regclass);


--
-- Name: users id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users ALTER COLUMN id SET DEFAULT nextval('public.users_id_seq'::regclass);


--
-- Name: wants id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wants ALTER COLUMN id SET DEFAULT nextval('public.wants_id_seq'::regclass);


--
-- Name: watch_parties id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_parties ALTER COLUMN id SET DEFAULT nextval('public.watch_parties_id_seq'::regclass);


--
-- Name: watch_party_proposals id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_proposals ALTER COLUMN id SET DEFAULT nextval('public.watch_party_proposals_id_seq'::regclass);


--
-- Name: worker_tokens id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.worker_tokens ALTER COLUMN id SET DEFAULT nextval('public.worker_tokens_id_seq'::regclass);


--
-- Name: works id; Type: DEFAULT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.works ALTER COLUMN id SET DEFAULT nextval('public.works_id_seq'::regclass);


--
-- Data for Name: _sqlx_migrations; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public._sqlx_migrations (version, description, installed_on, success, checksum, execution_time) FROM stdin;
1777816212948	baseline	2026-01-01 00:00:00+00	t	\\xcd5d6b74ee0dec4f85a232a30eafffab05e89b7bbf4a9efc8cc74715ca30691777f4437f39e373087c2d3911d0bf50f6	0
1777886651743	drop-provider-key-settings	2026-01-01 00:00:00+00	t	\\x7fd66b6f233ea62482a14a12afaef1cf07c59bb6d4f7f301e24c5465a33ae5c612bb1914d39194ebc833ef2f373bad99	0
1777887905078	delete-orphan-series-media-files	2026-01-01 00:00:00+00	t	\\x990034eb7bcb80a8ff0d40d070b222298b78876424335366993d15da0168d484173b943e2f161d24d0b5734403665d9a	0
1778011000000	drop-streaming-segment-format	2026-01-01 00:00:00+00	t	\\x132c25c9d71f67762fc53be743d53f0445cc6d9f8d9b68a61bd8e3651289106e37329aafebee042483b185af5c906528	0
1778115000000	drop-streaming-qsv-tuning-knobs	2026-01-01 00:00:00+00	t	\\x6d80ff107b2e77bcc2ddca0f4bf354c36cb24086fc2996d557decf514d770bbaabfcdd29519c7e49c6dcc69a830ac172	0
1778200000000	add-media-added-by	2026-01-01 00:00:00+00	t	\\x531f0744382b4a12246217032fb26fb1a754b4962a9a534ecc4b63be34dcafd7e55bbaec160e4d3a0f39315468664f83	0
1778300000000	backfill-media-language-profile	2026-01-01 00:00:00+00	t	\\xa41fb75158edd701ac856a193e27c143d6403cb5a2898d02c85585df21f5b408fa376f4090363ab1e4c8fd32c7245b7a	0
1778400000000	add-media-alternative-titles	2026-01-01 00:00:00+00	t	\\xe4a0caf477653d6ded5c606c4993d5d90257017a1000a905c26305973c6471b71051dc90f0ce1642411aa6dd796090b1	0
1778500000000	add-indexer-caps-search-fallback	2026-01-01 00:00:00+00	t	\\x0f0b6d890aeeab7b1cb1ba845348fd9dac5dc6fbabd68120296ff9f3ab402a3edc6c16ed04538c23de2897632f192c71	0
1778600000000	add-media-tmdb-collection	2026-01-01 00:00:00+00	t	\\x09f31cd9b4ef6e9180ce07773a69a3764e0338f7cf2e0a6477a6d49d790f18dfe0797add2ffa1ea2c29ec832c211a570	0
1778700000000	add-indexer-request-delay	2026-01-01 00:00:00+00	t	\\xf12725eb78237fcc40c6f3fad0e28fa236514ee77289780e18bbef9f87ba38bf1dd2194f0ba9c3c55fca9c943e2a54ba	0
1778800000000	add-season-poster-url	2026-01-01 00:00:00+00	t	\\x3bc8db1250f88d34af7f161650d4433248c7193d38e521519a19d2762219cc6951dbaa8dcc62f1f14a945c9ba4e7de6b	0
1778900000000	add-media-additional-fanart-urls	2026-01-01 00:00:00+00	t	\\xd1f633f2448e59d3962f73b9ea5aadb2ee874cde90d3626128dbd58f865dd19ee0806a7eca8318ad94ae9dc6e21d7123	0
1779000000000	backfill-disk-subtitle-score	2026-01-01 00:00:00+00	t	\\x16de02b8a2b2f44976da156212dbf75f55e0fdbba6958071351664c1089d5662af99cc94588735f39d93427f50c5376b	0
1779100000000	collapse-library-root-folders	2026-01-01 00:00:00+00	t	\\x6ed371f449e45d022175341077339d1448c41c8d0342447667161c1a9b981cb3847af2c115084a95282c0372a3e68df2	0
1779200000000	inline-library-path	2026-01-01 00:00:00+00	t	\\xe6929486ceff310e7a9ab78307ba46675756b6b599270a2c85b8243fec0f1110b38a72f72024d63f66a18f1410969387	0
1779300000000	add-media-file-osdb-hash	2026-01-01 00:00:00+00	t	\\xcb097fd63a364a93eb9a6742782721f2b7111ff619421219c9eab1456694379ebcadc5144b0aa851f855f73c4b8c5cea	0
1779310000000	add-subtitle-file-hash-matched	2026-01-01 00:00:00+00	t	\\x3d1ed0dd70576fd08360d0925bf1d056823e506979ab322e68511eb6a558e1c7c5847f0efead6cae28cfbbdccd24bfb3	0
1779400000000	add-download-history-episode-season	2026-01-01 00:00:00+00	t	\\x75741a6fc8725cb0c07d76fb6d1537277eade009cfb6b8250b6fa23ccd3ecd96a9442105d1ee958b92e9b9366e931aa4	0
1779500000000	collapse-legacy-history-duplicates	2026-01-01 00:00:00+00	t	\\xe7ebde726b3b89c4f6e3cde80aca5bcf31ab2500097492d3fb3c89e931b514c1a0a6b8916ff7827d92c818b8f64480f7	0
1779600000000	create-refresh-tokens	2026-01-01 00:00:00+00	t	\\x010b5eb518086acbb9e6581127aafd08df8c3c08b31889fd18789fc774157a184738d61155d65e76fbcc33850e2943ef	0
1779700000000	add-request-poster-fanart-urls	2026-01-01 00:00:00+00	t	\\xa6a9e3a4c7c37f9ee4f26dff8383fd8b4c4828d85c0a69435a758e60fe9b9dd214c2085acbd8c421d790ea695e67b970	0
1779800000000	add-media-logo-url	2026-01-01 00:00:00+00	t	\\xef1f71c529a08648828facc9e4a79f0981c0038638d30ed3119fad34f7330ecb3fb7b4d002342463d709fe8f6bf66ab7	0
1780200000000	add-ocr-subtitle-enum-values	2026-01-01 00:00:00+00	t	\\xb8427f73b7765fa32006edebc2e59660fc509f19bdb94aadddde4ab34ff95aa557e06c4d1096671bd7ccc4e1fff377ae	0
1780300000000	add-subtitle-source-stream-index	2026-01-01 00:00:00+00	t	\\x9456a5500a0650ca4ad942e02b8ce187ee5d7ab36388ffd41dc2440167aa6a6c471e89f6ae87add4c5e33377a8717176	0
1780400000000	normalize-subtitle-language-codes	2026-01-01 00:00:00+00	t	\\x4e993db647288e780a241b2037d6409dbb1bb2fc69a3070d17a4f706480d93d7d47543fb8ebca741e7ecc1516a1f37ea	0
1780500000000	add-quality-profile-resolution-upgrade-only	2026-01-01 00:00:00+00	t	\\x5c8927bcf3176fe08c0c7438797fdb60c82b39367905593dffec8a038fd5aef1df44f474e26579c99a9da67b3917e7bb	0
1781000000000	add-pairing-system-name	2026-01-01 00:00:00+00	t	\\xdf8d01c7a761fbf21023addaca55c1a7d5e52276c0e24040a695de6b1cb25ee1f676bde463a39a00ae77bbe08feac397	0
1781100000000	add-user-library-prefs	2026-01-01 00:00:00+00	t	\\xc26b01d8e8e0e1c471d96dc139b7316120b917d21cd297f4712239481b30bacf1ba4ddbd647bb2b7a4c1bb06a6df983a	0
1781200000000	create-playlists	2026-01-01 00:00:00+00	t	\\x9738dd7fc3dba85b69289c43f33d4f88167bccb1bfdfa3fd376c81f9cbab3f6a3b210b11ba862bc860702bf2a14741e8	0
1781300000000	add-playlist-auto-play	2026-01-01 00:00:00+00	t	\\x3f48a543965c6893e1c267c69f3596f32cd74fe4664570186286d321f3c9ab8f3871b29c55565b4ad24980695a1b6735	0
1781400000000	add-social-feature	2026-01-01 00:00:00+00	t	\\x6dce443a1d60592eef93be6559f3c4f2c32429bf74ac1c35a54070af4b253bfa595d331a8d42443ddbab9f3f50be641e	0
1781500000000	add-playlist-saves	2026-01-01 00:00:00+00	t	\\xb22818f93d3de76a11cbbbda1e4a8f67f26149187deab664956dbcf38e8d7fafd5bd586280b83d81f7e8cfeeca443c5a	0
1781600000000	add-likes	2026-01-01 00:00:00+00	t	\\xc7eebae6bbb864aae4cd087d7b4a1db61f3e861e254d72cf0b8c23de74c16a8a7d0105503f8534925a4ef3806771f1b6	0
1781700000000	add-content-recommendations	2026-01-01 00:00:00+00	t	\\x5680dfab385e9407d8b556fd4bfaf9dd5453537ff0f7f330e447eedcc0952e511e0dbe7d22dd2a4b9e7a544dfb9064c4	0
1781800000000	add-share-disabled	2026-01-01 00:00:00+00	t	\\x1930d118fece965153bb17f770f119dad51953d2aa7b0f274535eaf52c76b05e5415b44c666583f4c7ae080a9cf3ade4	0
1781900000000	add-share-stats	2026-01-01 00:00:00+00	t	\\x127e20df0d2bb20aacf0f110d011914e22f5f1dd9aeb64c702e9f16661fa08a7e8cb71e2a8419eaabcdd9b2ea06e3cdc	0
1782000000000	add-request-kind	2026-01-01 00:00:00+00	t	\\xb54b99e0affc751c1009fb90537c0d85e12659d1ee30d4915e410c55e6ee2547a5822b88c0084d0f10e0f8c657e56456	0
1782100000000	add-library-metadata-language	2026-01-01 00:00:00+00	t	\\x6bc6fb6604bdfe91a6a4be73fb3b97f15120df16bf2d99cfac991b28baad0b6338fe7f63423bacc064c6d336b9d05018	0
1782200000000	add-translated-subtitle-provider-type	2026-01-01 00:00:00+00	t	\\x6048f8c69ca527241d153799e9b905aa7cb4c85ee2ebb887a89a2aa7cc52bdb31dbbd0eaa9008a57bc65fa6ad8cc2d38	0
1782300000000	create-translation-providers	2026-01-01 00:00:00+00	t	\\x82b1dd0ba36c428fca91ae010d9ee38a976d8defcfb68ffe9d1eccc208b4833c24f3e0c654dd5cfa9f2915658f60da2e	0
1782400000000	add-subtitle-translation-provider-name	2026-01-01 00:00:00+00	t	\\xa68af619967c667a30dbc3f04420c41e6ca7021601340f541224919636bbba610d4705c1225c35bdb33b76e05819aef7	0
1782500000000	add-season-overview-airdate	2026-01-01 00:00:00+00	t	\\xd96e214183672bf678e43af7f54762acf7362596fbe3ebe1d825d21110a986729984970f17ada847b6961e24d83a7be5	0
1782600000000	add-blocklist-source-title-unique-index	2026-01-01 00:00:00+00	t	\\xb1aa55e0d152b12010a6700f0bb0b4ad9a974149e365332c23152c82ca0311e8d459d330735f0038e11d4a477b1b04a9	0
1782700000000	drop-blocklist-indexer-fk	2026-01-01 00:00:00+00	t	\\x656a808306fb234221c68bea61d49f9096448206260d6335e35180ae247d7c18dd6cee15f780d6b6945063c9a1ef44aa	0
1782800000000	create-plugin-tables	2026-01-01 00:00:00+00	t	\\xc0d26f64cb626f22d881c4c9fc393049756546ad3f34455ab569d0822555084b4027d56d68949b0b62abf1de686e8623	0
1782900000000	add-plugin-package-status-reason	2026-01-01 00:00:00+00	t	\\x91922e4b2d707160e7d76ec59c3a0eca05908a71bcef0f678fc976b439c70065f139c1deba7aaa73d95bb791a812fb77	0
1783000000000	align-timestamp-columns-to-timestamptz	2026-01-01 00:00:00+00	t	\\x587b07a0496a148d73b315f51d40b972b5c7fefa4a2aa980c4e12e98307e7f62c0daff1e0efabecbf7c3a91035d15926	0
1783100000000	seed-official-plugin-source	2026-01-01 00:00:00+00	t	\\x10acfe72262364b8bf125c157cfe3eee63c6eb8e6b2de7a83e4476d409ce571f66ecc36864899269041fdafe933be882	0
1783200000000	drop-cleanup-profiles	2026-01-01 00:00:00+00	t	\\x2793174f9c096d03ea00d138ccb2c0b028f1b0294cda02a126ba0bfceaf575bea1846f9a9b29e04ff01ad61f2ee87bc2	0
1783300000000	drop-acquisition-tables	2026-01-01 00:00:00+00	t	\\x3d80b5334adde1972e9ac23612ca0f023be6f37b22b8f960f1ac7b7ae2e703b1f12bc4225b4d0274a4811edee4e3e299	0
1783400000000	index-playback-state-unique-per-target	2026-01-01 00:00:00+00	t	\\xe1aaee9013816a99e1c34ab58f8228247c3fa51d89138b6a25995887be120e8f192b8ad6288964e8970fb51e621bbe61	0
1783500000000	add-plugin-package-enabled	2026-01-01 00:00:00+00	t	\\x62a643da0f1644b9dcd6c4833de616347742148b87f74ace6f8b89d49217cca02eecbf208ae382794ed7ae5fb71baaa6	0
1783600000000	drop-plugin-registration-enabled	2026-01-01 00:00:00+00	t	\\xb0fd6493e622cfa44b602a9c931b006dd5a683769a390bb4c47f1bc0c959efb0a7e3900447532994ab0d69fed8d7c8ad	0
1783700000000	index-episodes-season-id	2026-01-01 00:00:00+00	t	\\xc0f8efa2ee8437a819832431c0106f648450deec583d681b34c40ea36441f7c281f80114140456f8c72d2c6fb18c2a5b	0
1783800000000	add-plugin-registration-child-uid	2026-01-01 00:00:00+00	t	\\x4424641eeae5fed64d1f8805b6c8c944ad93a72d948850fd785057925f4be5621823b10a5300af8353885bfa722b5427	0
1783900000000	normalize-notification-endpoint-key	2026-01-01 00:00:00+00	t	\\x01800f64c2b3e0dd7c07a8bf0f110dae521abc8a85c88a83da228d5ed2e43c7a58af3dc36153731c7c1ace968c084cc9	0
1784000000000	drop-delay-profiles	2026-01-01 00:00:00+00	t	\\xf8a57c4a01d26b8a90ec9f62d0a2ddbf0171a8ce6509654a713086f1246c48a06375a6ba6fad187ec8798a9fc7c484a3	0
1784100000000	align-foreign-key-names	2026-01-01 00:00:00+00	t	\\xe7c653aa50fbab7372a9b5f6eded12cb99b47c3b65857b99e9781a42d7e3e9c0e0eda6a7c3a0180f59fc5739a700bad4	0
1784200000000	auto-approval-criteria	2026-01-01 00:00:00+00	t	\\xd99d8c34adfa2edf0cdd3d84c8fc8f2e20a5eaeb16241a8d99fde11f1472f099b400f1c8f8f8f2adce241390517f47a4	0
1784300000000	add-hide-spoilers	2026-01-01 00:00:00+00	t	\\x9807eaf8b418f8a63d90a25037ff8fefef683c28c15b3eb9cdabeeb7e71c51485d192372dde9cf8da3d5cbe87889be00	0
1784400000000	add-remote-control-permissions	2026-01-01 00:00:00+00	t	\\x73a32a9a858c0bef8796dee9b536cd63983d341f991ebe1e6a5b761392ab7798553bc9e267744c6ec50f7eaf6d1fe26a	0
1784500000000	add-remote-control-grants	2026-01-01 00:00:00+00	t	\\xb1d6091b6f6bd1f288f626f3091f9ddf80d5bdb4854ba4c1a303fe10d9b5eadbb1e22aab2652666c9e9886b9f6b576e9	0
1784600000000	custom-format-specs-and-min-score	2026-01-01 00:00:00+00	t	\\x9a336a36f31b6817779f4c49be37e2f0dbf7c16cacbef7a296587017f0b8e3fc71722a39f19571d5d126802a7df591a2	0
1784700000000	index-subtitle-files-media	2026-01-01 00:00:00+00	t	\\xbbe1c65995aadfd9dd8ffca3ffbe113420968665c9fd4bcd2282f8b359b4b32cd101fd12ed05b5cc2b9c2cf44f7db6ee	0
1784800000000	add-subtitle-error-message	2026-01-01 00:00:00+00	t	\\x688a5b51299fc5965f5c5088872c0b064eeda63c9e740ae958f91778eadfe3ffb707ae5c762aa00b408b8f5067924037	0
1784900000000	add-subtitle-sync-failed	2026-01-01 00:00:00+00	t	\\x55d20cb5a84c161fd21c9a56352c96cfad8b1e4a16747b7f64cf6de6ac692c98a7401457e5d6a0288cba8d3a9cf122af	0
1785000000000	quality-definition-min-sizes	2026-01-01 00:00:00+00	t	\\xeb6ed40561434d1db9274281b6f91232e58420e8cece3c3f9c887a07a1ae7b5d10191692b405525987314793e1486047	0
1785100000000	scope-person-ids-by-provider	2026-01-01 00:00:00+00	t	\\xdeb32a4d54730c99824048266efbc5cf1040cf08332fe83abfe628f97ed07cc52e9404d5a11db46f90f1d7728634133d	0
1785200000000	split-roles-manage-permission	2026-01-01 00:00:00+00	t	\\xc645f3b7001bf9c15f8e9fc8b66ddb0a59228eb01794ac031430a51671fc2f502dfb9a372cddae6960deceb81270fb22	0
1785300000000	drop-default-library-flags	2026-01-01 00:00:00+00	t	\\x926d7938378db414060e6bd4a7587c422d7dbb8d55996dbb77f8d4471c4a59414096a85eefdc84195653ba1f9f49adfd	0
1785400000000	livetv-tables	2026-01-01 00:00:00+00	t	\\xd81fe4ae503b4e4292e8fff30092460fc866a4f360d40d23904a60ad125d5659e31bb55cbfdde3175be335715a595886	0
1785500000000	index-livetv-channel-streams-channel	2026-01-01 00:00:00+00	t	\\xcd6c18afd9fc28a9b4310bb757d57db5ddf190d5331943892aaa4b9c92846151b3cd4cc75c4300fa07aa1438a8d3cd2c	0
1785600000000	normalise-livetv-group-names	2026-01-01 00:00:00+00	t	\\xc31b67e63a320ff8410f7cc302979bd237e54a9e72eb41e738c93a33aee95ddcb9684d7336353999925f97d153654bb7	0
1785700000000	add-livetv-adult-guard-error	2026-01-01 00:00:00+00	t	\\xc5d71771935adad0e969b9e923a588c13d5bbb3c92e01f36f42606c5041e8dcf9c8f75db9b0ab226839a190a52e52816	0
1785800000000	fix-livetv-logo-path-route	2026-01-01 00:00:00+00	t	\\x87b35e1b0b4a8871de98b26916d890348bd5dfbbe65bd0637fabef040cdf8d4d6d8eee6e7781dac8281bb2ceb5bc4032	0
1785900000000	add-media-file-scans	2026-01-01 00:00:00+00	t	\\x363d4b78d570b4979521f57f303c1ab086092a61b3e9e973191d1d92c33280d0a74b2997455e631061383078e649da41	0
1786000000000	add-edl-support	2026-01-01 00:00:00+00	t	\\xf502bb59951e6dfdee074722a851692a540d8e5d45828144b777d04b8f0f73b079adeb81cb2c8c518d6393e4d8314c16	0
1786100000000	canonicalize-subtitle-language-codes	2026-01-01 00:00:00+00	t	\\xc28e984667b7ee200dc1f20ff2b2748068b18a7441cad74a93c1e2c5fe1e7e1766ac67c13176230bbd1bbc9c56eab7e2	0
1786200000000	drop-unrenderable-sidecar-subtitles	2026-01-01 00:00:00+00	t	\\x702474a3b710f21ae49c4e5ce4297bc71705a502c542b8d5d4bc351937a2a96dc6ea76fdb715bf846985ba1d10ee345d	0
1786300000000	create-playback-qoe	2026-01-01 00:00:00+00	t	\\xe5e4e8991f47690862b8d28d5e8b63acb95506c8288faf97d8d6d97e2cedb18dffe15ce35e842e97064976fa12d03cea	0
1786400000000	pg trgm	2026-01-01 00:00:00+00	t	\\x5364f2aab2a907ef12aa2aeb5b6a24d04f8839b7f5835c35ba52f29c0568cbb0c8435ce0f60e1f3b1546e43b8abe8360	0
1786500000000	updated at trigger	2026-01-01 00:00:00+00	t	\\xa08d5738eee946976096dae99719b149c27748ba8250460ae2bcf7be938e642c694351c72dac35289c99f018ddb18cca	0
1786600000000	media search vector	2026-01-01 00:00:00+00	t	\\xcfeecff428f67c3a7cb5a9ce90f642cb107559291054384f27b83488ebe418331f87814468e5c0692ac0d5c4b2d0970e	0
1786700000000	iso ms function	2026-01-01 00:00:00+00	t	\\x941e1bc6e1fedf78b23d8612b99132fdd779c547bd2b625b5d113fcb821c19d2e6670f4d8d4813783cb3aade40dd8d98	0
1786830000000	persons search vector	2026-01-01 00:00:00+00	t	\\x5193d58a2af78a4d8fe0a7002ed1972d27e4d9387c88624b31612aa4e25abff5cd185024ad663a244b1a7cc0dc04a773	0
1786900000000	plugins-wasm-host	2026-01-01 00:00:00+00	t	\\x7d91aa54274314dac952692f4a1fd58bda4230dc5731e69d7931a734ee896f9e53eeee367dfeaa00e9b8c1ada16ea4f7	0
1787100000000	livetv clear xtream guide urls	2026-01-01 00:00:00+00	t	\\x5a36fd84eb4d4ae7c1d06968dfbed790b0d10f30c2d678d6fb1269d478fe499edf757e4788e4ab9a99f987b731e1b8a3	0
1787200000000	media servers normalise url events	2026-01-01 00:00:00+00	t	\\x9e0d54fd35a784876bdc6f42733fa342451034320e0858c161176d29162f6881bd406bfb7e388a1aeb9478bf75e11f05	0
1787300000000	index-foreign-keys	2026-01-01 00:00:00+00	t	\\x64c5d78776c1a2e11bcf46c029df9ac16794413b55e4248da5d1e8e431b694a53b87ee980be57b3c1df6acb266085331	0
1787400000000	media-cleanup	2026-01-01 00:00:00+00	t	\\xece72fa7349805895c0869df4f53128c1229692ad422f35cd7b058290c449fc8d0102264579282d0ce833e7c24ecf740	0
1787500000000	cleanup-season-episode	2026-01-01 00:00:00+00	t	\\xd37f435e256e0a48705f32cb8250a8d6f43acaa5f6e4a06c074985af8c36ea703b668a5a6297002f9b6faadcd6c8b15c	0
1787600000000	playback-history	2026-01-01 00:00:00+00	t	\\x8937f5cc4e28636882ccc2ed91517abfcc65eee6d954501c15e0e83d50eaedd7befae639b8ad1bf7ceda5bbb053cb975	0
1787700000000	cleanup-reminders	2026-01-01 00:00:00+00	t	\\xd2740129ef7b5733209232400958529690f7b7215d4f90d328eff855dd64973e20030a8047f249939dd6903c90149bb8	0
1787800000000	cleanup-drop-media-type	2026-01-01 00:00:00+00	t	\\x1790563dfc6ac223b76568c9ad3c4fbcbdf770d0ed884673c76caa4dbff1265b81e56f9103f35e0e02e45dbbf43730ad	0
1787900000000	cleanup-levels	2026-01-01 00:00:00+00	t	\\x56c4f73258eaf6bf695db1915cf8290ef5b84e645e29be6232fbb78898cddfd77ecba2f9efd553bdee2b825df9b90f1c	0
1788000000000	requests-removed-status	2026-01-01 00:00:00+00	t	\\x80f52977e4918fcdc1e8cd2c49167ec6b6157d7811a95eb13952d8f5c212255cbd4f21fa3030dbca32d25ab41face101	0
1788100000000	refresh-token-family	2026-01-01 00:00:00+00	t	\\xe7ef74ec80d61018ecd44043aca5abdd085a4abfdd8c596315417388aef96240a657444a053addd9a1c60186d951f3e3	0
1788200000000	create-watch-parties	2026-01-01 00:00:00+00	t	\\xc937eb6bad5d2ad8e6657268c5556121310787f73460b0bf00b44640d35daf205e2df33847810e7d514f2b2962c6da22	0
1788300000000	watch-parties-chat-reactions	2026-01-01 00:00:00+00	t	\\x869aa8089eec10786449246aa873b27fd91e5075ea08d92b11c13b3f8f5f1f94d6880108f9be2a68c764f3f5a78fadc0	0
1788400000000	watch-parties-link-sharing	2026-01-01 00:00:00+00	t	\\x678ef384108e7d758ab49d6c8a32f0d66afc27439b2a90e1ba5cee60abd1204f6195a26d4bd69bb3b49f3d657707fdfa	0
1788500000000	watch-party-guest-source	2026-01-01 00:00:00+00	t	\\xdd7dcca8213aa571dcadda08c245e21aa1cde65d299ea323978631fe0dcf96db3511b2e79f25541c7edcb657700a17d8	0
1788600000000	watch-parties-playlist	2026-01-01 00:00:00+00	t	\\x8da16f9593a4c04baf3c2f75f02bd28eb8375bd1d9baa3833faa183bbe3c9af9d4f9cbbe8a30ea8bb4307a35bafa5020	0
1788700000000	watch-party-kicked	2026-01-01 00:00:00+00	t	\\xb2ad8adde30dc34c04edc2bcf0810136ef4ae65b262592a1afeea2e59e5d0feec01285bac1c799ad8a769248ac446c6b	0
1788800000001	media-files-probe-stamp	2026-01-01 00:00:00+00	t	\\x9c2a1b97cff0d3f730831887c03f271761df95170550bdcf48414da51e5dfd9cfd19f4bd57230997645d9a74399364c3	0
1788800000002	media-title-trigram-indexes	2026-01-01 00:00:00+00	t	\\x0745a58b5fdf4ec0f969333062a276bd20d19ba1f4840d8557cd0b8a9ae1fc5056f7154b4ac76468bc299c7c459a22ac	0
1788800000003	plugin-held-update	2026-01-01 00:00:00+00	t	\\x4c5373f7ef3b8214d501eacf6405552c90ea34b84e94f5ac7c855ace19e1942a0acbddc8d99b2cc2f09f90397921bc7d	0
1788800000004	watch-party-optional-item	2026-01-01 00:00:00+00	t	\\xaaba9c7b4223a31b915cde578296efef7939feaf965eb9d145c06abf8f971dfe9534aeeaf17158b107f9c012958382e5	0
1788800000005	watch-party-messages	2026-01-01 00:00:00+00	t	\\x512c147aac0e7e63617a5fe759f171c3bd54cb3c8c3681fb688e0eb7472dc58d4969960663e0388ed79404c3bc44a58f	0
1788800000006	watch-party-proposals	2026-01-01 00:00:00+00	t	\\x288176e0acdffb1b963c6ea887ddf6b462ee207d984846cfbecb6ab8cdf778fa03dfaad11bfc25e40684d688a2a936e5	0
1788800000007	watch-party-items	2026-01-01 00:00:00+00	t	\\xca3cdec287417abf1a3f206d57b5073925212ebfcb3264851503513dfaa1f92f7b8c757bda7696d2d812b2541d097572	0
1788800000008	watch-party-review	2026-01-01 00:00:00+00	t	\\x3b1f7cd1cf1d6083ba7fb67b7b37b8d61107e1259a29ea3f47411b50a57b540de1c190aea41a952ce30f63214c5b0101	0
1788800000009	watch-party-downvotes	2026-01-01 00:00:00+00	t	\\x6a0fff050438b761596daa3ee077137c1ced3c54d276df30c1d2e51afb52b9daab5a0599d1ce518228b1edd3f63695b5	0
1788900000000	qoe-drop-unknown-verdict	2026-01-01 00:00:00+00	t	\\x90ebd290d20e8a7fff2bee68cdcd1d07bd77b43ece1104967bb201874adfa5b978ba93120ce31d9bb5297ed87616c99a	0
1789000000000	watch-party-public	2026-01-01 00:00:00+00	t	\\x908f20c3462be101c2901a01cea1c164356a82072bc4916a0f0f98e98caae65157eef214cdd32fb505595c8b4f85673a	0
1789000000001	roles-party-permissions	2026-01-01 00:00:00+00	t	\\xd5c0a48a49cf2b3d4450cc416cdc0b6ac988be8098426047856084cd9365673f2f68717e63b175433189f4d11220a7b6	0
1789000000002	watch-party-public-source	2026-01-01 00:00:00+00	t	\\x79d19b1dce3c2e9c0ce2bf559ff1ad6642b955d8ca0b237b20f8359aee2799f99bb14775d2971215e6f783028037e410	0
1789000000003	watch-party-cover	2026-01-01 00:00:00+00	t	\\x664392d475450c860ef332d36259da2eb07d5a086a3077d870380a1ca740718816cbc9b31fb8d1ab9b55b2fa525eefe7	0
1789000000004	watch-party-host	2026-01-01 00:00:00+00	t	\\x15e7b9dbed98807c420e4a9bdf92f6738e2e3a0bb4fa9f51f9c8e727ef5056ab9250c123f6342dba419b15efab57cbf3	0
1789000000005	roles-party-create-needs-requests	2026-01-01 00:00:00+00	t	\\x1d54eebfb230558905280d11356c40ffa1641d0954a0219fb5058b6234f93dd0eb7fb8997faab63addc32649e672401f	0
1789000000010	plugin-kept-data-signer	2026-01-01 00:00:00+00	t	\\x672e94613aac8078025f3241509ac39d06b3824d22f60bddfb8d58382d68e600a6be7d206dbdcfe32285ff397fbef754	0
1789000000015	library-folders-preflight	2026-01-01 00:00:00+00	t	\\x200d92ba3ca7b3dc01b96ec41802711fa75ca4fc45c320c05450f9796fe529fcf3b9998d0aa9db52a5486a7fe68c0e1e	0
1789000000020	media-kind-text-check	2026-01-01 00:00:00+00	t	\\x20e1632efd48fe585b0ef3cb391c289372dbe0ebab9f909ff67a295cdba3a18bb4e628cf12ac44d15e36e080f1ee0d35	0
1789000000030	external-ids	2026-01-01 00:00:00+00	t	\\x7a5bbbd0e1ac1519d025c9abddaa7dc7c6be4f7e7bd25cad58508508266c52e7cdf2f589531f5e0b4478821d56add300	0
1789000000040	request-external-ids	2026-01-01 00:00:00+00	t	\\x3708fd884ad6998b6ea3f494056f704885f66d942ecffd84aeea50ad3fd9f0e94b6b8afb5455bd3e1edbddfd798dfc5c	0
1789000000050	items	2026-01-01 00:00:00+00	t	\\xcfb713c350aafb2f089d45bd5b63fa7689891aa7882311141dd02fd93082a2b776904b4cadfec86291eb8e9910e3cad4	0
1789000000060	item-parts	2026-01-01 00:00:00+00	t	\\x099a5a209c2a8f98fa74df12bfccbcc60e6d56a963b05702658f47ba1918808c9688f7ef33ef2bbdf957c6c4f30dc6db	0
1789000000070	progress-on-items	2026-01-01 00:00:00+00	t	\\x0b1bc3dc0533677cb43a69f6169d675cf19e5750831a28be2a030eef0e7c2f6a66c80887e6c757720d62debb1369ecdc	0
1789000000080	playlists-parties-on-items	2026-01-01 00:00:00+00	t	\\xce6e1dfd7fecaefdccee97e1f3e2c11f02b00265e9c67ea26fdaf887504385da777205ee6907b7f59d8036f9cb112c7b	0
1789000000090	item-markers	2026-01-01 00:00:00+00	t	\\x0b17d7f6614c60da4ffd0800c4a20c62a8c351bc77b263f40587281630c23ed6f517f915804e3ed31472f52a833463b5	0
1789000000100	media-credits	2026-01-01 00:00:00+00	t	\\x7b8849e86739100247dc0e4aa797b60fc53a2b4fd209fb9422a8f0bc81438e1ca9f2a17a5dad7610543d7ded00e1c890	0
1789000000110	media-release-dates	2026-01-01 00:00:00+00	t	\\xe288292af2df585f66adae564b0091e669aa2dcaae6a463f4e5943ebf2264b2d0bce6c34811e582edbd3af28abaf0929	0
1789000000120	media-details-collections	2026-01-01 00:00:00+00	t	\\xc8f28f90f13e14d42f4b5f8d85f434930d9f4299c744e6ad3070538a08e5def84a640d093f1556798d67758a0eca24a2	0
1789000000130	metadata-snapshots	2026-01-01 00:00:00+00	t	\\x10c43081a718870468bb61487a65bebc40399d038b845afe7519f6562dfc0940e2b982a5abb1bd7f53f9d4e258aae0b3	0
1789000000140	wants	2026-01-01 00:00:00+00	t	\\x5e02db590ea9e8abfb25ed8f686e2aba4a3a912aba891eae6c7c3400d30acbe85f6d66e5fb84601cd788094badb209bf	0
1789000000150	user-quotas	2026-01-01 00:00:00+00	t	\\xc480dd8b0b47912ca4018b0b2b0cb3ec3d546b4f6737f5655dbd9f9c058ce74be3ed24814359eb81b109bb25b9fe9812	0
1789000000160	foreign-key-indexes	2026-01-01 00:00:00+00	t	\\xf77b84aa440f7f49a380147aa4d0111863ed9b7de35db80e5d18763da370fb0665ec1f075ddde9efb8622923f056adca	0
1789000000180	item-versions	2026-01-01 00:00:00+00	t	\\x435fbaddc7edebe3afe835b429e464ffbeac1ed49fb9d535eb94a23f356b5433e6429b5277de083a8fd9b81acbd0744e	0
1789000000190	remaining-tables-on-items	2026-01-01 00:00:00+00	t	\\x0ae612860a46ee6582a08c6641558bce65041a1c03c169a606894e4a204e34961447a1bd78bb41ca9a8c0ab91170dbca	0
1789000000195	library-folders	2026-01-01 00:00:00+00	t	\\xef69b1ac029f2430c51dddb591ee229b87faadf0cc2965271b112bc32e7de1942c30bdaceab6cd60eeb1c7dbcb93e708	0
1789000000200	books	2026-01-01 00:00:00+00	t	\\x0314dc39aba34e222cdec6b1f6c813c446a131cd41ec37468199d9e0e10b094b1490a9af1ac06b953db97ca091286973	0
1789000000240	media-file-hashes	2026-01-01 00:00:00+00	t	\\xb5920a0f7cba89cbbe58d18bffffd2b148ebf6c5309aefb96357d1298d5e9495640a0772fddd5be7e1ad31da2447f6db	0
1789000000250	book-imports	2026-01-01 00:00:00+00	t	\\x8c0b0b670c687416d3e73a602a0d46cd8931b50f22463925144091b911f99e5101814cdb8ae4516e135e8369399eff35	0
1789000000270	library-folders-api	2026-01-01 00:00:00+00	t	\\xa20a11a4a6b5c96714242140a2d8910b56fd520dcc17e041cfea0def710202b83eadff7729d70a8b474abb402131043d	0
1789000000280	media-moves	2026-01-01 00:00:00+00	t	\\x6b4dba180178cb4c569c64c8a174d6f26f93b6be99c3bef08c59518eb55fc2f751ab413e15a0558cc7f1ea0a53068038	0
1789000000400	playback-progression	2026-01-01 00:00:00+00	t	\\xbb463b1326c46e62b4f8672d7ae98d76dac36bb203f4b46eb860013482aa70fc0e7227cc0df445974877ff9c48b49899	0
1789000000420	device-tokens	2026-01-01 00:00:00+00	t	\\x5e46d155abc1725617233c3c6675428fe101741fc2ca5abd2d69b6ce06c252d053ca7ac350831d05c9c557c5707a0324	0
1789000000460	kosync-progress	2026-01-01 00:00:00+00	t	\\xe002be5577b651f2464e8c8c9e56cd71a491214d32e510ac189733dabbe58b2025e1dcd4f7b9fb7b2de7961c939533f5	0
1789000000470	follows	2026-01-01 00:00:00+00	t	\\xef0045e4dc6954006b4174cbd3d49cd127c8b9aab37060aaf3037c76e4104aa4b9789356f08e31b7428e19c221abb4ac	0
1789000000490	book-requests	2026-01-01 00:00:00+00	t	\\x7d89c47f86a04af6abce209f20b1e65802b27180fb7c839efdd752faa28ecea0ff05ea122c4cdf5d7b1ca2bf5eefba12	0
1789000000500	email-devices	2026-01-01 00:00:00+00	t	\\x27474e6898ff665e920858aebab5b01bee17425d23ddea12cc5a771ed41311b56b8820453d950d800e5dcfc1f5dbad97	0
1789000000501	roles-email-permission	2026-01-01 00:00:00+00	t	\\xd103c8aaa5ebb9bc6260fd961dff05262b1452aaba701afee8c2d2d482a54501c272092637db0d5ed772ba7ae762307a	0
1789000000510	open-namespaces	2026-01-01 00:00:00+00	t	\\x514dbfc413015f6dcb5f04ea26efd0023a856164e5e4d5abbb70eb480ebfcd5ebffaa6dd4c90a96f0eafa71f5e70215d	0
1789000000530	library-merge-m4b	2026-01-01 00:00:00+00	t	\\x1ec810993c90fda5bf1073033a5401568a7c783b97b9361817ce1584c4c1cbfd19dd725c86c8b524a41bcc8530f22f65	0
1789000000531	book-merges	2026-01-01 00:00:00+00	t	\\x8c4ce9d05cb89c2d562648d9994ae3a21fdc080411825c6ec1ea6ab2620fc84079b42056e3a2758c32c36d3a05505e6c	0
1789000000550	library-merge-m4b-replace	2026-01-01 00:00:00+00	t	\\x7c80b4a30d6e27f8f746e7003998862adb63335fb36f3a5e87b91cd104d8fa52312930c150fa300e2a69f99fa75647c8	0
1789000000551	item-version-aliases	2026-01-01 00:00:00+00	t	\\xc052425ceb68c6b1bd9750eaef2bb64fcf8b43d173e68e14ae2f81ac1c754ebfc1938cb3585379d1c87fd8c89fd22b49	0
1789000000552	book-merges-per-edition	2026-01-01 00:00:00+00	t	\\x459f5faa14652c956e569e2b23ad8fcd310079175a5cc3a555dd46f73149dc74e4e99498f34fadfca2fa0bb615140b9c	0
1789000000553	book-merges-done-backfill	2026-01-01 00:00:00+00	t	\\x61f38f475b9797637c051355f05e5edf66d4000fa656217d3ad9ab68cbdf9f73fb16464090facde43626d7b3269c205f	0
1789000000554	namespace-generation	2026-01-01 00:00:00+00	t	\\x5ace946b07963f2c19108af8ddeff27b9b7b8f7aaf03350f031fb66e17150fa4bae03e7dd5e92b9f85f8589b6bdcf7f5	0
1789000000555	text-quality-fb2-cbz	2026-01-01 00:00:00+00	t	\\xe293c3b0a433a0677c77c37da725d4c76d4ce21be878494988d984a68c883d118ff1fc603416f091976dedf16bea4589	0
1789000000560	plugin-origin-bundled	2026-01-01 00:00:00+00	t	\\x835c8474c31319ed4d4938816fd48f91c6217128fa7fc47f2b5a090049949bbb02cc7176346161497b33b8ce9a907c3b	0
1789000000600	device-token-kobo	2026-01-01 00:00:00+00	t	\\xaa5a0bd4ab07ac61dd5e8246db0bb089742dbd54f02d2a2ecec52411aa5d93987845697f8750c7447484ead0a7080ba6	0
1789000000601	kobo-sync-items	2026-01-01 00:00:00+00	t	\\xaf6fa678ae929b333a0f848e2f2ecec7a45e1bf0225151474a0ae423bff4446f9678213223ad236ab2fc8c154e936e09	0
1789000000700	comics	2026-01-01 00:00:00+00	t	\\x31c157ac1aed85a0fc8d26067c043c64019f76acf77664fed1766e7bde33d656d63bf7bc87245577c23bc8a7ce1f91b3	0
1789000000710	comic-part	2026-01-01 00:00:00+00	t	\\xbf9037216ba7d4d8926779c0e80e067e676681cd97edbe8774065e8c0af61405c6af18bb17f29cc30ecac0002ce56fb1	0
1789000000720	comic-locks	2026-01-01 00:00:00+00	t	\\xa94ab292adaae1aec90084e1d1e58be528fbf6ec60356360877829e7828fccf26ee60f306e81207b64220923c398ecbb	0
1789000000721	scene-mappings	2026-01-01 00:00:00+00	t	\\x3e64fb78fd6e8189aa7f423da266366b34c4943b6302892aec7c41124b7def753e0180a96e76458bdd32420973834170	0
1789000000730	annotations	2026-01-01 00:00:00+00	t	\\xd1cd1b86c05521cb31036acc3473b7ac8b04309faa67e7233cb184ae9b5548a3b26b06d1ab5aba1f059a32d2926d534e	0
1789000000740	drop-book-imports	2026-01-01 00:00:00+00	t	\\x25416f8c138632b3ed56b0ea4a7f85cc01b171e06187142a111c69ffdda4be683da6588e05a8996b43abdfe7c44d6bc2	0
1789000000750	comic-provider-keys	2026-01-01 00:00:00+00	t	\\x98c6e3d06adf252ac547598b4d8dc8b92c6ba8455c37779ecdf1695c72a30016c0a567019989a484ad0daa7905be3b16	0
1789000000760	name-key	2026-01-01 00:00:00+00	t	\\xf1e3626da0364ee597c20e69fdceb1197163ed5134b78d96bd71ddb6b3dedf9a7cefa3f8e6b09aa0ff46859565859592	0
1789000000770	pairing-code	2026-01-01 00:00:00+00	t	\\x0b16c09426a3f6dced9020c1af8b04df14687e35feefb927069ecadd111724a1c7f0ba8618c0af29ee6976798ef7eafd	0
1789000000780	sessions	2026-01-01 00:00:00+00	t	\\x83132519c58cdad8daf9bd4a3497f64bbc7c9af7f1c56779f2b881d4faf94366210d7e1560d4036db2f6650396327a59	0
1789000000790	pairing-any-user	2026-01-01 00:00:00+00	t	\\x687426e2a3763e441ffc29d7069aec3f2cd536ad4139c1b381af1751bcf70687e12c3bfad613e25a83c6b4e184bce613	0
1789000000800	oidc	2026-01-01 00:00:00+00	t	\\xe3d9eee38ced7a367689c88965499ce5af99b670b6a4550d32e637929e567297fa9426a1190abc676e1076274c73bda7	0
1789000000810	pairing-legacy-client	2026-01-01 00:00:00+00	t	\\x4ba91d1daaf8c3c618218916f3ab472fe43afe3b97e01cdaca56c41375fb37e1d4821aa470a5c0b07b74d9d549ffea8e	0
1789000000820	items-edition-index	2026-01-01 00:00:00+00	t	\\xa4cb58d9690382b8e53b4b9a6c80b878df80d386c478f265da7d336e250e8b5127eb724af716ff147152d40e0332fe6b	0
1789000000830	library-optimizer	2026-01-01 00:00:00+00	t	\\x186c2d2c5ea670994b9cdcda03d6a845e0a6a63efc46d0c964abcc01c7f132b5b33db2c78786e1524283ee147036f436	0
1789000000880	music	2026-01-01 00:00:00+00	t	\\x09e114188330a85aa9314417ed0a45b8c3b0db62718a53d5d6c7ff0939b37de94b85e37d17f9126a95b1baa69fedc418	0
1789000000970	karaoke-session-party	2026-01-01 00:00:00+00	t	\\xae1a0b3515cc9e8ba623a9d260d1314f5b3258ebd5c98b3998683f920019dbdd46bcba7eb9920a2ecaf17abc5d51957b	0
1789000001010	acquisition-queue	2026-01-01 00:00:00+00	t	\\x83d62a476c8c4b152016a53a1def4bb35fcd8bb652c05824570349dea81d74235247fe7c0700c46d92f8339f38a3cdcc	0
1789000001030	query-indexes	2026-01-01 00:00:00+00	t	\\x18d0ad7e62f1dfe898082fd35121a89d5873dab0d5b969c638664925f431328742585e8540fadfa06e93a18da9b943ac	0
1789000001050	playlist-items-synced-by	2026-01-01 00:00:00+00	t	\\xe0bad2e0c80e9247ebfef9879d1e6c9ebc2f9391ae66d51498dab2ce8f7e7d3c3f78081092f261f5c1245d18183210d3	0
1789000001070	push	2026-01-01 00:00:00+00	t	\\xf9c4dba69a41c0a3560be9bdd638ccd676677684d38562af0b200b0a65b24a20886f5526b2f782ef18acd35bf4c874f8	0
1789000001090	audit-2026-11-21	2026-01-01 00:00:00+00	t	\\xe6717d30dca66d45f9b29482b6f56213824a72c225d587ab753210f69ef1e83e63c954df0a05d007b571c6a21564f613	0
1789000001110	series-monitoring	2026-01-01 00:00:00+00	t	\\x1f9d2110b727b76f299edd2df50c33b717b28853e9678bd923012aacc8cb9286cfea7bf70c14ecd5c340e9cecd30301a	0
1789000001130	library-appearance-required	2026-01-01 00:00:00+00	t	\\x46f191000c80ef9b6fd0defa24b6876f6a5ee782e373fef74dcdaaf30a4ce9a8a0d2703e74327260acd6e173edd07d22	0
1789000001150	livetv-probed-bit-depth	2026-01-01 00:00:00+00	t	\\x72e021c708a2d9f806f07983b661b8f4eab34a05659a2107319a120359753dcf263a4dea382a79772f8e8b8d681da530	0
1789000001160	job-diff	2026-01-01 00:00:00+00	t	\\x87466a8cf9f1b71ae7ba1a3bdeab8a0929460e98ea12333f93c67292441fe49f2d95858860871520f20ced9be44ee948	0
1789000001170	job-runs-on	2026-01-01 00:00:00+00	t	\\xf60ce5e8e28297c70e71fc8a3ab7d3fb1ede3b9de3db411003403a429e1cfda66914eea16099ca5d1b3dbf8192f22369	0
1789000001180	request-monitor-new-seasons	2026-01-01 00:00:00+00	t	\\x04fd3e9bcf342e4cdba9c24b9a6c0a988858fea93d36fa82930ba6a0f6cee2c91370438ca6672e9e4f65852176e2fa92	0
1789000001190	karaoke-failures-no-guide	2026-01-01 00:00:00+00	t	\\xf4d2ea6bc65f60cd6835c7d76ac57aba90d2a89ef7a0aa2b34221b99e5546598f2655ace7b56b652ca771700b8c69508	0
1789000001200	karaoke-result-stamps	2026-01-01 00:00:00+00	t	\\x80f4835be8724e89177e0eca8622ad87e435681da52def0479f4c813efe25e49b4a0a3e4689d0babfca003e1fad6db1d	0
1789000001210	karaoke-jobs-audio-identity	2026-01-01 00:00:00+00	t	\\xbf421e112a1970168b5fa8e19fe6cf08ec7da518c3235e4bff681b7a5b64a53a9f36e5226456d3a860c8a067097cd578	0
1789000001220	acquisition-events	2026-01-01 00:00:00+00	t	\\x7d125830b55903a6f59d841313b304b4a61af04a645b0fa6789e3f0c40b63b3870a89b4dce55138353fd1443cce79eec	0
1789000001240	metadata-locks	2026-01-01 00:00:00+00	t	\\xeb16c5d5db506c27441a5bb2cb503112495de09abfc0071deefe1e658823ea8e6b5bbc5319ca2ab621e7aab8230f5e60	0
1789000001250	api-keys	2026-01-01 00:00:00+00	t	\\x9649eaddbd97bcec5cbc8f5e49e93fa168b299fec8e29ddf7003f512ea13c4d0e14bca5a76b80db954a6eec6d9bf3e0e	0
1789000001260	series-requests	2026-01-01 00:00:00+00	t	\\x25edce9d2d0be2bb8dc553e5d2c76df063835817feac06a85788e47664a12295ccd3b5ab7b7c9aa666b5fe03c50332cb	0
1789000001270	parity-gaps	2026-01-01 00:00:00+00	t	\\xad94dd14a7938e95690b012c42842fc8c7bde5d84d0483e25f43dbe92fe4bf8476ecfa8374d9aeaad86fdd270d5a1e1e	0
1789000001280	abs-login-row-unique	2026-01-01 00:00:00+00	t	\\xf26d2b7f9440ff502fb028a6aadaae6604e63fa5bd4b5e43eeeae945f689071e8496aa9f4d1dfcfc3487efa980b84b76	0
1789000001290	unified-collections	2026-01-01 00:00:00+00	t	\\xf731ac5bdd57b86a176da445df4ed2298d84b0854317a1759f6b14c594af0f744a6ed1a19ded4a5362c9cbc531e82a9b	0
1789000001300	image-keys	2026-01-01 00:00:00+00	t	\\x83d8c20de48c9969bb25ca34de996b88e9f174bdc44e9b192b80a256b360239976516ab9e52e04568a4d466d05eb5410	0
\.


--
-- Data for Name: account_sessions; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.account_sessions ("userId", "sessionId", epoch, "itemId", "mediaFileId", kind, state, "positionSeconds", "durationSeconds", "ownerTargetId", "ownerDeviceName", "ownerFormFactor", queue, "updatedAt") FROM stdin;
\.


--
-- Data for Name: acquisition_events; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.acquisition_events (id, "mediaId", "groupId", "itemId", family, language, at, kind, "queueId", data, repeat, "lastAt") FROM stdin;
\.


--
-- Data for Name: acquisition_queue; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.acquisition_queue (id, "createdAt", "updatedAt", "finishedAt", "deletedAt", "pluginId", ref, "mediaId", season, episode, "itemIds", "sourceId", "sourceName", title, quality, method, "infoUrl", state, progress, size, "bytesPerSecond", eta, error, family, language) FROM stdin;
\.


--
-- Data for Name: album_details; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.album_details (id, "createdAt", "updatedAt", "mediaId", kind, "primaryType", "secondaryTypes", "firstReleaseDate", "isCompilation", "releaseGroupMbid", popularity, "originalLanguage", "orphanedAt") FROM stdin;
\.


--
-- Data for Name: annotations; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.annotations (id, "userId", "itemId", kind, colour, note, locator, excerpt, "createdAt", "updatedAt") FROM stdin;
\.


--
-- Data for Name: api_key_libraries; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.api_key_libraries ("apiKeyId", "libraryId") FROM stdin;
\.


--
-- Data for Name: api_keys; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.api_keys (id, name, hash, scopes, "createdAt", "lastUsedAt", "expiresAt") FROM stdin;
\.


--
-- Data for Name: app_settings; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.app_settings (id, "createdAt", "updatedAt", key, value) FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	parity_flag	on
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	parity_json	{"a":1}
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	parity_null	\N
\.


--
-- Data for Name: auto_approval_rules; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.auto_approval_rules (id, "createdAt", "updatedAt", name, enabled, criteria) FROM stdin;
\.


--
-- Data for Name: book_details; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.book_details (id, "createdAt", "updatedAt", "mediaId", kind, subtitle, "originalLanguage", subjects) FROM stdin;
\.


--
-- Data for Name: book_merges; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.book_merges ("mediaId", fingerprint, state, "folderId", output, error, "jobId", attempts, "jobFailures", "nextAttemptAt", "createdAt", "updatedAt", "editionId", merge) FROM stdin;
\.


--
-- Data for Name: book_sends; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.book_sends (id, "userId", "deviceId", "deviceName", "fileId", "fileName", bytes, status, error, "createdAt", "updatedAt") FROM stdin;
\.


--
-- Data for Name: cleanup_candidates; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.cleanup_candidates ("mediaId", "ruleId", "flaggedAt", "deleteAt", id, "groupId", "itemId", "lastReminderDays") FROM stdin;
\.


--
-- Data for Name: cleanup_exclusions; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.cleanup_exclusions ("mediaId", "userId", "createdAt", id, "groupId", "itemId") FROM stdin;
\.


--
-- Data for Name: cleanup_rules; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.cleanup_rules (id, "createdAt", "updatedAt", name, enabled, criteria, action, "graceDays", "deleteSeriesWhenEmpty", "reminderDays", levels) FROM stdin;
\.


--
-- Data for Name: client_codecs; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.client_codecs (id, "deviceId", "deviceLabel", platform, "directPlayProfiles", "codecConditions", "supportsHdr", "supportsDolbyVision", "firstSeenAt", "lastSeenAt") FROM stdin;
\.


--
-- Data for Name: collection_entries; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.collection_entries ("collectionId", "mediaId", "position", id, "itemId", "positionEnd", "positionLabel") FROM stdin;
\.


--
-- Data for Name: collection_external_ids; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.collection_external_ids ("collectionId", provider, value) FROM stdin;
\.


--
-- Data for Name: collections; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.collections (id, "createdAt", "updatedAt", name) FROM stdin;
\.


--
-- Data for Name: comic_details; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.comic_details (id, "createdAt", "updatedAt", "mediaId", kind, publisher, "startYear", volume, "originalLanguage") FROM stdin;
\.


--
-- Data for Name: comic_issues; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.comic_issues ("itemId", "mediaId", kind, "sortNumber", label, "pageCount", "providerKind", "providerSort", "providerLabel") FROM stdin;
\.


--
-- Data for Name: commands; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.commands (id, "createdAt", "updatedAt", name, status, "startedOn", "endedOn", trigger, body) FROM stdin;
\.


--
-- Data for Name: content_recommendations; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.content_recommendations (id, "createdAt", "updatedAt", "senderId", "recipientId", "mediaId", "groupId", "itemId", message, "dismissedAt") FROM stdin;
\.


--
-- Data for Name: custom_formats; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.custom_formats (id, "createdAt", "updatedAt", name, score, specs) FROM stdin;
\.


--
-- Data for Name: derived_audio; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.derived_audio (id, "mediaFileId", kind, model, "modelVersion", provider, path, size, "durationMs", "lastUsedAt", "createdAt", "updatedAt", revision, "audioSha256", "fileAudioSha256") FROM stdin;
\.


--
-- Data for Name: device_tokens; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.device_tokens (id, "userId", name, kind, hash, "createdAt", "lastUsedAt", secret) FROM stdin;
\.


--
-- Data for Name: discovered_works; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.discovered_works (provider, value, "mediaId", "createdAt") FROM stdin;
\.


--
-- Data for Name: download_grants; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.download_grants ("userId", "mediaFileId", "periodStart") FROM stdin;
\.


--
-- Data for Name: edition_external_ids; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.edition_external_ids ("editionId", "mediaId", provider, value) FROM stdin;
\.


--
-- Data for Name: edition_field_sources; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.edition_field_sources ("editionId", field, provider, locked, "updatedAt") FROM stdin;
\.


--
-- Data for Name: editions; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.editions (id, "createdAt", "updatedAt", "mediaId", family, label, language, title, format, "coverUrl", publisher, "durationSeconds", "pageCount", country, status, media, barcode, "catalogNumber", "trackCount", "discCount", "albumGain", "albumPeak", disambiguation) FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	3	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	4	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
5	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	5	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
6	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	6	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
7	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	7	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
8	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	8	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
9	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	9	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
10	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	10	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
11	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	11	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
12	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	12	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
13	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	13	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
14	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	14	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
15	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	15	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
16	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	16	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
17	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	17	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
18	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	18	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
19	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	19	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
20	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	20	video	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
\.


--
-- Data for Name: email_devices; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.email_devices (id, "userId", name, kind, address, formats, "createdAt", "updatedAt") FROM stdin;
\.


--
-- Data for Name: health_checks; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.health_checks (key, state, code, params, link, since, "checkedAt") FROM stdin;
\.


--
-- Data for Name: image_keyless_hits; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.image_keyless_hits (day, agent, served, hits, "lastAt") FROM stdin;
\.


--
-- Data for Name: image_keys; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.image_keys (purpose, generation, ipad, opad, "createdAt", "retiresAt") FROM stdin;
image	1	\\x36373435323330313e3f3c3d3a3b383926272425222320212e2f2c2d2a2b28293636363636363636363636363636363636363636363636363636363636363636	\\x5c5d5e5f58595a5b54555657505152534c4d4e4f48494a4b44454647404142435c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c	2026-11-30 20:39:59.68879+00	\N
abs	1	\\x16171415121310111e1f1c1d1a1b181906070405020300010e0f0c0d0a0b08093636363636363636363636363636363636363636363636363636363636363636	\\x7c7d7e7f78797a7b74757677707172736c6d6e6f68696a6b64656667606162635c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c5c	2026-11-30 20:39:59.68879+00	\N
\.


--
-- Data for Name: item_credits; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.item_credits (id, "createdAt", "updatedAt", "itemId", "personId", role, "position", "creditedName", "joinPhrase", instrument) FROM stdin;
\.


--
-- Data for Name: item_external_ids; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.item_external_ids ("itemId", provider, value) FROM stdin;
\.


--
-- Data for Name: item_groups; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.item_groups (id, "createdAt", "updatedAt", number, monitored, "preferredProvider", "mediaId", "posterUrl", overview, "airDate", "lockedFields") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	t	\N	18	\N	\N	\N	{}
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	t	\N	18	\N	\N	\N	{}
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	t	\N	19	\N	\N	\N	{}
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	t	\N	19	\N	\N	\N	{}
5	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	t	\N	20	\N	\N	\N	{}
6	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	t	\N	20	\N	\N	\N	{}
\.


--
-- Data for Name: item_markers; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.item_markers (id, "createdAt", "updatedAt", kind, "startSeconds", "endSeconds", confidence, manual, "itemId", "mediaFileId", title) FROM stdin;
\.


--
-- Data for Name: item_parts; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.item_parts ("itemId", "mediaFileId", "mediaId", "position", version) FROM stdin;
13	1	1	0	0
14	2	2	0	0
15	3	3	0	0
16	4	4	0	0
17	5	5	0	0
18	6	6	0	0
19	7	7	0	0
20	8	8	0	0
21	9	9	0	0
22	10	10	0	0
23	11	11	0	0
24	12	12	0	0
25	13	13	0	0
26	14	14	0	0
27	15	15	0	0
28	16	16	0	0
29	17	17	0	0
1	18	18	0	0
2	19	18	0	0
3	20	18	0	0
4	21	18	0	0
5	22	19	0	0
6	23	19	0	0
7	24	19	0	0
8	25	19	0	0
9	26	20	0	0
10	27	20	0	0
11	28	20	0	0
12	29	20	0	0
\.


--
-- Data for Name: item_version_aliases; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.item_version_aliases ("itemId", version, "toVersion") FROM stdin;
\.


--
-- Data for Name: item_works; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.item_works ("itemId", "workId", "position") FROM stdin;
\.


--
-- Data for Name: items; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.items (id, "createdAt", "updatedAt", number, "endNumber", title, overview, "airDate", runtime, monitored, "stillUrl", "markersScannedAt", "groupId", "mediaId", "editionId", "lockedFields") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	\N	Episode 1	\N	\N	\N	t	\N	\N	1	18	18	{}
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	\N	Episode 2	\N	\N	\N	t	\N	\N	1	18	18	{}
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	\N	Episode 1	\N	\N	\N	t	\N	\N	2	18	18	{}
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	\N	Episode 2	\N	\N	\N	t	\N	\N	2	18	18	{}
5	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	\N	Episode 1	\N	\N	\N	t	\N	\N	3	19	19	{}
6	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	\N	Episode 2	\N	\N	\N	t	\N	\N	3	19	19	{}
7	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	\N	Episode 1	\N	\N	\N	t	\N	\N	4	19	19	{}
8	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	\N	Episode 2	\N	\N	\N	t	\N	\N	4	19	19	{}
9	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	\N	Episode 1	\N	\N	\N	t	\N	\N	5	20	20	{}
10	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	\N	Episode 2	\N	\N	\N	t	\N	\N	5	20	20	{}
11	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	\N	Episode 1	\N	\N	\N	t	\N	\N	6	20	20	{}
12	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	\N	Episode 2	\N	\N	\N	t	\N	\N	6	20	20	{}
13	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	1	1	{}
14	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	2	2	{}
15	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	3	3	{}
16	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	4	4	{}
17	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	5	5	{}
18	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	6	6	{}
19	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	7	7	{}
20	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	8	8	{}
21	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	9	9	{}
22	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	10	10	{}
23	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	11	11	{}
24	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	12	12	{}
25	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	13	13	{}
26	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	14	14	{}
27	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	15	15	{}
28	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	16	16	{}
29	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	\N	\N	\N	\N	\N	\N	t	\N	\N	\N	17	17	{}
\.


--
-- Data for Name: jobs; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.jobs (id, kind, "mediaFileId", payload, "profileHash", state, priority, "notBefore", attempt, failures, "workerId", "deviceId", "leaseUntil", progress, paused, error, "inPath", "inSize", "inMtimeMs", "inDev", "inIno", "stagedPath", "outSize", "outSha256", result, "createdAt", "startedAt", "encodedAt", "finishedAt", "updatedAt", diff, "runsOn") FROM stdin;
\.


--
-- Data for Name: kobo_sync_items; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.kobo_sync_items ("tokenId", kind, "refId", "syncedAt", "stateAt", archived, state) FROM stdin;
\.


--
-- Data for Name: kosync_progress; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.kosync_progress ("userId", document, "mediaFileId", progress, percentage, device, "deviceId", "syncedAt", "stateAt") FROM stdin;
\.


--
-- Data for Name: language_profiles; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.language_profiles (id, "createdAt", "updatedAt", name, "audioLanguages", "subtitleLanguages") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	All languages	[]	[]
\.


--
-- Data for Name: libraries; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.libraries (id, "createdAt", "updatedAt", name, icon, color, "mediaTypes", "preferredProvider", "defaultQualityProfileId", "defaultLanguageProfileId", "metadataLanguage", "metadataRegion", "mergeM4b", "mergeM4bReplace", "mergeM4bBackfill", "optimizeProfileId", "optimizeNewFiles", "allowRename", "optimizeNewFilesSince", "metadataProfile") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Movies	film	#3b82f6	["movie"]	\N	\N	\N	\N	\N	f	f	0	\N	f	f	2026-11-30 20:40:03.611121+00	\N
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Series	tv	#10b981	["series"]	\N	\N	\N	\N	\N	f	f	0	\N	f	f	2026-11-30 20:40:03.611121+00	\N
\.


--
-- Data for Name: library_folders; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.library_folders (id, "createdAt", "updatedAt", "libraryId", path, "position") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	/tmp/fliks-parity/media/movies	0
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	/tmp/fliks-parity/media/series	0
\.


--
-- Data for Name: library_user_access; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.library_user_access (id, "createdAt", "updatedAt", "libraryId", "userId") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	2
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	2
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	3
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	4
5	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	4
6	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	5
7	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	5
\.


--
-- Data for Name: likes; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.likes (id, "createdAt", "updatedAt", "userId", "mediaId", "groupId", "itemId") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	1	\N	\N
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	18	\N	\N
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	4	2	\N	\N
\.


--
-- Data for Name: livetv_channel_streams; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.livetv_channel_streams (id, "createdAt", "updatedAt", "externalId", url, priority, "qualityLabel", "providerName", "userAgent", referer, "lastSeenAt", "probedVideoCodec", "probedAudioCodec", "probedContainer", "lastOkAt", "lastError", "channelId", "sourceId", "probedFieldOrder", "probedBitDepth") FROM stdin;
\.


--
-- Data for Name: livetv_channels; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.livetv_channels (id, "createdAt", "updatedAt", name, number, "logoPath", "groupName", enabled, "sortIndex", "guideChannelId", "guideMatchKind", "guideShiftMinutes", "lastPlayedAt", "lastErrorAt", "consecutiveFailures", "groupNameSource") FROM stdin;
\.


--
-- Data for Name: livetv_group_access; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.livetv_group_access (id, "createdAt", "updatedAt", "groupName", "userId") FROM stdin;
\.


--
-- Data for Name: livetv_guide_channels; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.livetv_guide_channels (id, "createdAt", "updatedAt", "channelId", "displayNames", "iconUrl", "guideSourceId") FROM stdin;
\.


--
-- Data for Name: livetv_guide_sources; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.livetv_guide_sources (id, "createdAt", "updatedAt", name, kind, url, "refreshIntervalHours", "timezoneOffsetMinutes", language, priority, enabled, "lastSyncAt", "lastSyncStatus", "lastSyncError", "programCount", etag, "lastModified", "sourceId") FROM stdin;
\.


--
-- Data for Name: livetv_programs; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.livetv_programs (id, "createdAt", "updatedAt", "guideChannelId", "startsAt", "endsAt", title, subtitle, description, categories, "iconUrl", "seasonNumber", "episodeNumber", "seriesId", "isNew", "isLive", rating, year, "guideSourceId") FROM stdin;
\.


--
-- Data for Name: livetv_sources; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.livetv_sources (id, "createdAt", "updatedAt", name, kind, url, username, password, "userAgent", referer, "maxStreams", "maxStreamsIsManual", "refreshIntervalHours", "includeGroupsPattern", "excludeGroupsPattern", "expiresAt", "accountStatus", "guideUrls", "playlistEtag", "playlistLastModified", enabled, priority, "lastSyncAt", "lastSyncStatus", "lastSyncError", "channelCount", "lastAdultGuardError") FROM stdin;
\.


--
-- Data for Name: livetv_user_channel_prefs; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.livetv_user_channel_prefs (id, "createdAt", "updatedAt", favorite, hidden, "lastPlayedAt", "userId", "channelId") FROM stdin;
\.


--
-- Data for Name: lyrics; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.lyrics (id, "itemId", "mediaFileId", kind, lang, sync, source, "sourceRef", "offsetMs", "audioDurationMs", doc, raw, reviewed, preferred, "createdAt", "updatedAt", "alignedBy", "pitchedBy") FROM stdin;
\.


--
-- Data for Name: lyrics_lookups; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.lyrics_lookups ("itemId", provider, status, "checkedAt") FROM stdin;
\.


--
-- Data for Name: media; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media (id, "createdAt", "updatedAt", title, "originalTitle", year, type, overview, status, monitored, "preferredProvider", "folderName", "posterUrl", "metadataRefreshedAt", "fanartUrl", rating, genres, runtime, "searchVector", "libraryId", "languageProfileId", "addedById", "alternativeTitles", "additionalFanartUrls", "logoUrl", "sortCreator", "lastFileAddedAt", "settledAt", "monitorNewSeasons", "ageRating", "contentRating") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 01	\N	2020	movie	Synthetic movie 1	released	t	\N	Parity Movie 01 (2020)	\N	\N	\N	7.5	["Drama"]	90	'01':3A '1':6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 02	\N	2020	movie	Synthetic movie 2	released	t	\N	Parity Movie 02 (2020)	\N	\N	\N	7.5	["Drama"]	90	'02':3A '2':6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 03	\N	2020	movie	Synthetic movie 3	released	t	\N	Parity Movie 03 (2020)	\N	\N	\N	7.5	["Drama"]	90	'03':3A '3':6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 04	\N	2020	movie	Synthetic movie 4	released	t	\N	Parity Movie 04 (2020)	\N	\N	\N	7.5	["Drama"]	90	'04':3A '4':6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
5	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 05	\N	2020	movie	Synthetic movie 5	released	t	\N	Parity Movie 05 (2020)	\N	\N	\N	7.5	["Drama"]	90	'05':3A '5':6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
6	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 06	\N	2020	movie	Synthetic movie 6	released	t	\N	Parity Movie 06 (2020)	\N	\N	\N	7.5	["Drama"]	90	'06':3A '6':6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
7	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 07	\N	2020	movie	Synthetic movie 7	released	t	\N	Parity Movie 07 (2020)	\N	\N	\N	7.5	["Drama"]	90	'07':3A '7':6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
8	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 08	\N	2020	movie	Synthetic movie 8	released	t	\N	Parity Movie 08 (2020)	\N	\N	\N	7.5	["Drama"]	90	'08':3A '8':6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
9	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 09	\N	2020	movie	Synthetic movie 9	released	t	\N	Parity Movie 09 (2020)	\N	\N	\N	7.5	["Drama"]	90	'09':3A '9':6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
18	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series A	\N	2021	series	Synthetic series A	continuing	t	\N	Parity Series A	\N	\N	\N	8	["Drama"]	30	'a':3A,6C 'parity':1A 'ser':5C 'series':2A 'synthetic':4C	2	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
10	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 10	\N	2020	movie	Synthetic movie 10	released	t	\N	Parity Movie 10 (2020)	\N	\N	\N	7.5	["Drama"]	90	'10':3A,6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
11	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 11	\N	2020	movie	Synthetic movie 11	released	t	\N	Parity Movie 11 (2020)	\N	\N	\N	7.5	["Drama"]	90	'11':3A,6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
12	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 12	\N	2020	movie	Synthetic movie 12	released	t	\N	Parity Movie 12 (2020)	\N	\N	\N	7.5	["Drama"]	90	'12':3A,6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
13	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 13	\N	2020	movie	Synthetic movie 13	released	t	\N	Parity Movie 13 (2020)	\N	\N	\N	7.5	["Drama"]	90	'13':3A,6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
14	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 14	\N	2020	movie	Synthetic movie 14	released	t	\N	Parity Movie 14 (2020)	\N	\N	\N	7.5	["Drama"]	90	'14':3A,6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
15	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 15	\N	2020	movie	Synthetic movie 15	released	t	\N	Parity Movie 15 (2020)	\N	\N	\N	7.5	["Drama"]	90	'15':3A,6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
16	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 16	\N	2020	movie	Synthetic movie 16	released	t	\N	Parity Movie 16 (2020)	\N	\N	\N	7.5	["Drama"]	90	'16':3A,6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
17	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 17	\N	2020	movie	Synthetic movie 17	released	t	\N	Parity Movie 17 (2020)	\N	\N	\N	7.5	["Drama"]	90	'17':3A,6C 'mov':5C 'movie':2A 'parity':1A 'synthetic':4C	1	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
19	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series B	\N	2021	series	Synthetic series B	continuing	t	\N	Parity Series B	\N	\N	\N	8	["Drama"]	30	'b':3A,6C 'parity':1A 'ser':5C 'series':2A 'synthetic':4C	2	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
20	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series C	\N	2021	series	Synthetic series C	continuing	t	\N	Parity Series C	\N	\N	\N	8	["Drama"]	30	'c':3A 'parity':1A 'ser':5C 'series':2A 'synthetic':4C	2	\N	\N	[]	{}	\N	\N	2026-01-01 00:00:00+00	\N	t	\N	\N
\.


--
-- Data for Name: media_credits; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_credits (id, "createdAt", "updatedAt", "mediaId", "editionId", "personId", role, "position", "character", job, department) FROM stdin;
\.


--
-- Data for Name: media_external_id_aliases; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_external_id_aliases ("mediaId", kind, provider, value, "createdAt") FROM stdin;
\.


--
-- Data for Name: media_external_ids; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_external_ids ("mediaId", kind, provider, value) FROM stdin;
1	movie	tmdb	1001
2	movie	tmdb	1002
3	movie	tmdb	1003
4	movie	tmdb	1004
5	movie	tmdb	1005
6	movie	tmdb	1006
7	movie	tmdb	1007
8	movie	tmdb	1008
9	movie	tmdb	1009
10	movie	tmdb	1010
11	movie	tmdb	1011
12	movie	tmdb	1012
13	movie	tmdb	1013
14	movie	tmdb	1014
15	movie	tmdb	1015
16	movie	tmdb	1016
17	movie	tmdb	1017
18	series	tmdb	2000
19	series	tmdb	2001
20	series	tmdb	2002
\.


--
-- Data for Name: media_field_sources; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_field_sources ("mediaId", field, provider, locked, "updatedAt") FROM stdin;
\.


--
-- Data for Name: media_file_hashes; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_file_hashes ("mediaFileId", kind, hash, "createdAt", "updatedAt") FROM stdin;
\.


--
-- Data for Name: media_file_scans; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_file_scans (id, "createdAt", "updatedAt", "mediaFileId", size, "mtimeMs", scan) FROM stdin;
\.


--
-- Data for Name: media_files; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_files (id, "createdAt", "updatedAt", "relativePath", size, quality, language, "streamInfo", "mediaId", "osdbHash", "osdbBytesize", "mtimeMs", "probeVersion", "folderId", "enrichedAt") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 01 (2020)/Parity Movie 01 (2020).mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	1	\N	\N	\N	\N	1	\N
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 02 (2020)/Parity Movie 02 (2020).mp4	74465	WEBDL-1080p	en	{"audio": [{"codec": "aac", "bitRate": 64628, "profile": "LC", "channels": 1, "language": "eng", "isDefault": true, "endSeconds": 3, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "bitRate": 124082, "profile": "High", "bitDepth": 8, "codecTag": "avc1", "frameRate": "24", "hdr10Plus": false, "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "mov,mp4,m4a,3gp,3g2,mj2", "attachments": 0, "formatBitRate": 198573, "durationSeconds": 3, "formatStartSeconds": 0}	2	\N	\N	\N	\N	1	\N
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 03 (2020)/Parity Movie 03 (2020).mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	3	\N	\N	\N	\N	1	\N
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 04 (2020)/Parity Movie 04 (2020).mp4	74465	WEBDL-1080p	en	{"audio": [{"codec": "aac", "bitRate": 64628, "profile": "LC", "channels": 1, "language": "eng", "isDefault": true, "endSeconds": 3, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "bitRate": 124082, "profile": "High", "bitDepth": 8, "codecTag": "avc1", "frameRate": "24", "hdr10Plus": false, "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "mov,mp4,m4a,3gp,3g2,mj2", "attachments": 0, "formatBitRate": 198573, "durationSeconds": 3, "formatStartSeconds": 0}	4	\N	\N	\N	\N	1	\N
5	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 05 (2020)/Parity Movie 05 (2020).mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	5	\N	\N	\N	\N	1	\N
6	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 06 (2020)/Parity Movie 06 (2020).mp4	74465	WEBDL-1080p	en	{"audio": [{"codec": "aac", "bitRate": 64628, "profile": "LC", "channels": 1, "language": "eng", "isDefault": true, "endSeconds": 3, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "bitRate": 124082, "profile": "High", "bitDepth": 8, "codecTag": "avc1", "frameRate": "24", "hdr10Plus": false, "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "mov,mp4,m4a,3gp,3g2,mj2", "attachments": 0, "formatBitRate": 198573, "durationSeconds": 3, "formatStartSeconds": 0}	6	\N	\N	\N	\N	1	\N
7	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 07 (2020)/Parity Movie 07 (2020).mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	7	\N	\N	\N	\N	1	\N
8	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 08 (2020)/Parity Movie 08 (2020).mp4	74465	WEBDL-1080p	en	{"audio": [{"codec": "aac", "bitRate": 64628, "profile": "LC", "channels": 1, "language": "eng", "isDefault": true, "endSeconds": 3, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "bitRate": 124082, "profile": "High", "bitDepth": 8, "codecTag": "avc1", "frameRate": "24", "hdr10Plus": false, "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "mov,mp4,m4a,3gp,3g2,mj2", "attachments": 0, "formatBitRate": 198573, "durationSeconds": 3, "formatStartSeconds": 0}	8	\N	\N	\N	\N	1	\N
9	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 09 (2020)/Parity Movie 09 (2020).mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	9	\N	\N	\N	\N	1	\N
10	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 10 (2020)/Parity Movie 10 (2020).mp4	74465	WEBDL-1080p	en	{"audio": [{"codec": "aac", "bitRate": 64628, "profile": "LC", "channels": 1, "language": "eng", "isDefault": true, "endSeconds": 3, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "bitRate": 124082, "profile": "High", "bitDepth": 8, "codecTag": "avc1", "frameRate": "24", "hdr10Plus": false, "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "mov,mp4,m4a,3gp,3g2,mj2", "attachments": 0, "formatBitRate": 198573, "durationSeconds": 3, "formatStartSeconds": 0}	10	\N	\N	\N	\N	1	\N
11	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 11 (2020)/Parity Movie 11 (2020).mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	11	\N	\N	\N	\N	1	\N
12	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 12 (2020)/Parity Movie 12 (2020).mp4	74465	WEBDL-1080p	en	{"audio": [{"codec": "aac", "bitRate": 64628, "profile": "LC", "channels": 1, "language": "eng", "isDefault": true, "endSeconds": 3, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "bitRate": 124082, "profile": "High", "bitDepth": 8, "codecTag": "avc1", "frameRate": "24", "hdr10Plus": false, "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "mov,mp4,m4a,3gp,3g2,mj2", "attachments": 0, "formatBitRate": 198573, "durationSeconds": 3, "formatStartSeconds": 0}	12	\N	\N	\N	\N	1	\N
13	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 13 (2020)/Parity Movie 13 (2020).mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	13	\N	\N	\N	\N	1	\N
14	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 14 (2020)/Parity Movie 14 (2020).mp4	74465	WEBDL-1080p	en	{"audio": [{"codec": "aac", "bitRate": 64628, "profile": "LC", "channels": 1, "language": "eng", "isDefault": true, "endSeconds": 3, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "bitRate": 124082, "profile": "High", "bitDepth": 8, "codecTag": "avc1", "frameRate": "24", "hdr10Plus": false, "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "mov,mp4,m4a,3gp,3g2,mj2", "attachments": 0, "formatBitRate": 198573, "durationSeconds": 3, "formatStartSeconds": 0}	14	\N	\N	\N	\N	1	\N
15	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 15 (2020)/Parity Movie 15 (2020).mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	15	\N	\N	\N	\N	1	\N
16	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 16 (2020)/Parity Movie 16 (2020).mp4	74465	WEBDL-1080p	en	{"audio": [{"codec": "aac", "bitRate": 64628, "profile": "LC", "channels": 1, "language": "eng", "isDefault": true, "endSeconds": 3, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "bitRate": 124082, "profile": "High", "bitDepth": 8, "codecTag": "avc1", "frameRate": "24", "hdr10Plus": false, "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "mov,mp4,m4a,3gp,3g2,mj2", "attachments": 0, "formatBitRate": 198573, "durationSeconds": 3, "formatStartSeconds": 0}	16	\N	\N	\N	\N	1	\N
17	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Movie 17 (2020)/Parity Movie 17 (2020).mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	17	\N	\N	\N	\N	1	\N
18	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series A/Season 01/Parity Series A - S01E01.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	18	\N	\N	\N	\N	2	\N
19	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series A/Season 01/Parity Series A - S01E02.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	18	\N	\N	\N	\N	2	\N
20	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series A/Season 02/Parity Series A - S02E01.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	18	\N	\N	\N	\N	2	\N
21	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series A/Season 02/Parity Series A - S02E02.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	18	\N	\N	\N	\N	2	\N
22	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series B/Season 01/Parity Series B - S01E01.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	19	\N	\N	\N	\N	2	\N
23	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series B/Season 01/Parity Series B - S01E02.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	19	\N	\N	\N	\N	2	\N
24	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series B/Season 02/Parity Series B - S02E01.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	19	\N	\N	\N	\N	2	\N
25	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series B/Season 02/Parity Series B - S02E02.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	19	\N	\N	\N	\N	2	\N
26	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series C/Season 01/Parity Series C - S01E01.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	20	\N	\N	\N	\N	2	\N
27	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series C/Season 01/Parity Series C - S01E02.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	20	\N	\N	\N	\N	2	\N
28	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series C/Season 02/Parity Series C - S02E01.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	20	\N	\N	\N	\N	2	\N
29	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Series C/Season 02/Parity Series C - S02E02.mkv	73237	WEBDL-1080p	en	{"audio": [{"codec": "aac", "profile": "LC", "channels": 1, "language": "eng", "isDefault": false, "endSeconds": 3.021, "sampleRate": 48000, "streamIndex": 1, "channelLayout": "mono", "startTimeSeconds": 0, "hasStatisticsTags": false}], "video": [{"codec": "h264", "level": 10, "width": 160, "height": 90, "profile": "High", "bitDepth": 8, "frameRate": "24", "hdr10Plus": false, "colorRange": "tv", "cropStable": false, "endSeconds": 3, "dvBlPresent": false, "dvElPresent": false, "pixelFormat": "yuv420p", "streamIndex": 0, "avgFrameRate": "24/1", "dvRpuPresent": false, "reorderFrames": 2, "startTimeSeconds": 0, "firstFrameSeconds": 0, "hasStatisticsTags": false, "displayAspectRatio": "16:9"}], "chapters": [], "subtitles": [], "formatName": "matroska,webm", "attachments": 0, "formatBitRate": 193941, "durationSeconds": 3.021, "formatStartSeconds": 0}	20	\N	\N	\N	\N	2	\N
\.


--
-- Data for Name: media_issue_comments; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_issue_comments (id, "createdAt", "updatedAt", "issueId", "userId", message) FROM stdin;
\.


--
-- Data for Name: media_issues; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_issues (id, "createdAt", "updatedAt", "userId", "mediaId", "itemId", "seasonNumber", "episodeNumber", "mediaFileId", "fileSize", "issueKind", status, "autoResolved", "resolvedById", "resolvedAt", source) FROM stdin;
\.


--
-- Data for Name: media_moves; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_moves ("mediaId", plan, committed, "createdAt") FROM stdin;
\.


--
-- Data for Name: media_release_dates; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_release_dates ("mediaId", kind, date, "editionId") FROM stdin;
1	release	2020-01-01	\N
2	release	2020-01-01	\N
3	release	2020-01-01	\N
4	release	2020-01-01	\N
5	release	2020-01-01	\N
6	release	2020-01-01	\N
7	release	2020-01-01	\N
8	release	2020-01-01	\N
9	release	2020-01-01	\N
10	release	2020-01-01	\N
11	release	2020-01-01	\N
12	release	2020-01-01	\N
13	release	2020-01-01	\N
14	release	2020-01-01	\N
15	release	2020-01-01	\N
16	release	2020-01-01	\N
17	release	2020-01-01	\N
\.


--
-- Data for Name: media_servers; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.media_servers (id, "createdAt", "updatedAt", name, type, url, "apiKey", events, enabled) FROM stdin;
\.


--
-- Data for Name: metadata_snapshots; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.metadata_snapshots (provider, resource, kind, "externalId", language, body, "fetchedAt", "expiresAt") FROM stdin;
\.


--
-- Data for Name: movie_details; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.movie_details (id, "createdAt", "updatedAt", budget, revenue, tagline, popularity, "voteCount", "originalLanguage", "productionCountries", "productionCompanies", videos, keywords, "mediaId", kind) FROM stdin;
\.


--
-- Data for Name: notification_connections; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.notification_connections (id, "createdAt", "updatedAt", name, type, settings, events, enabled, "lastSentAt", "lastError", "lastErrorAt") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Fliks Relay	fliks-relay	{}	[]	f	\N	\N	\N
\.


--
-- Data for Name: oidc_logins; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.oidc_logins (id, "providerId", state, nonce, "returnTo", "linkUserId", "expectUserId", "expiresAt", "createdAt") FROM stdin;
\.


--
-- Data for Name: oidc_providers; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.oidc_providers (id, name, issuer, "clientId", "clientSecret", "caPem", scope, prompt, "usernameClaim", "groupsClaim", "allowedGroups", "adminGroups", "autoRegister", "matchByEmail", "endSessionAtProvider", "accountUrl", enabled, "position", "createdAt", "updatedAt") FROM stdin;
\.


--
-- Data for Name: oidc_role_mappings; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.oidc_role_mappings ("providerId", "group", "roleId", "position") FROM stdin;
\.


--
-- Data for Name: optimize_profiles; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.optimize_profiles (id, name, document, "createdAt", "updatedAt") FROM stdin;
\.


--
-- Data for Name: pairing_requests; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.pairing_requests (id, "createdAt", "updatedAt", "publicId", "userId", "deviceId", "deviceName", status, "approvedByUserId", "accessToken", "expiresAt", "systemName", code, "clientIp", "clientNet", "legacyClient") FROM stdin;
\.


--
-- Data for Name: person_external_id_aliases; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.person_external_id_aliases ("personId", provider, value, "createdAt") FROM stdin;
\.


--
-- Data for Name: person_external_ids; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.person_external_ids ("personId", provider, value) FROM stdin;
\.


--
-- Data for Name: person_follows; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.person_follows ("userId", "personId", role, "newReleases", "libraryId", wants, since, "refreshedAt", "failedAdds", "createdAt", "updatedAt") FROM stdin;
\.


--
-- Data for Name: persons; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.persons (id, "createdAt", "updatedAt", name, "avatarUrl", biography, birthday, deathday, "placeOfBirth", "knownForDepartment", departments, "metadataRefreshedAt", "searchVector", "sortName", disambiguation, "artistType", "lockedFields") FROM stdin;
\.


--
-- Data for Name: playback_history; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.playback_history (id, "userId", "playedAt", "itemId", source, "createdAt") FROM stdin;
\.


--
-- Data for Name: playback_qoe_events; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.playback_qoe_events (id, "sessionId", at, type, data) FROM stdin;
\.


--
-- Data for Name: playback_qoe_sessions; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.playback_qoe_sessions ("sessionId", "playbackId", "userId", "mediaFileId", "mediaTitle", "startedAt", "lastSeenAt", "endedAt", "deviceLabel", "systemName", "appVersion", engine, cmcd, "cmcdClaimed", "playMethod", quality, "transcodeReasons", "videoCodec", width, height, "decoderName", "hwDecoder", "watchedMs", "stallCount", "stallMs", "droppedFrames", "decodedFrames", "avgBandwidthBps", "minBandwidthBps", "avgVariantBitrate", "recoveryReloads", "errorCount", "medianTranscodeSpeed", "stallBufferAheadS", "stallBandwidthBps", "cmcdThroughputBps", "unrecoveredError", "sampleCount", "stallCauseMs", "stallReasonMs", pipeline, verdict, confidence, reasons, "playbackVerdict", "playbackConfidence", "startupMs", "startupCause", "fallbackReloads") FROM stdin;
\.


--
-- Data for Name: playback_states; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.playback_states (id, "createdAt", "updatedAt", "positionSeconds", "durationSeconds", completed, "hiddenFromContinueWatching", "lastPlayedAt", "playedAt", "userId", "mediaFileId", "itemId", version, progression, locator) FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1200	3600	f	f	2026-01-02 00:00:00+00	\N	2	1	13	0	\N	\N
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	3500	3600	t	f	2026-01-03 00:00:00+00	2026-01-03 00:00:00+00	2	2	14	0	\N	\N
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	600	1800	f	f	2026-01-04 00:00:00+00	\N	2	18	1	0	\N	\N
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	300	3600	f	f	2026-01-02 00:00:00+00	\N	3	1	13	0	\N	\N
\.


--
-- Data for Name: playlist_items; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.playlist_items (id, "createdAt", "updatedAt", "playlistId", "position", "addedById", "itemId", "syncedBy") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	0	2	13	\N
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	1	2	14	\N
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	2	2	15	\N
\.


--
-- Data for Name: playlist_saves; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.playlist_saves (id, "createdAt", "updatedAt", "userId", "playlistId") FROM stdin;
\.


--
-- Data for Name: playlist_shares; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.playlist_shares (id, "createdAt", "updatedAt", "playlistId", "userId", role) FROM stdin;
\.


--
-- Data for Name: playlists; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.playlists (id, "createdAt", "updatedAt", name, "ownerId", "autoRemoveWatched", "autoDownload", "coverImageUrl", "autoPlay", visibility, rules, "pluginId") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Parity Playlist	2	f	f	\N	f	private	\N	\N
\.


--
-- Data for Name: plugin_kept_data; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.plugin_kept_data ("pluginId", "signerKeyId") FROM stdin;
\.


--
-- Data for Name: plugin_packages; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.plugin_packages (id, "createdAt", "updatedAt", "pluginId", version, archive, origin, signature, "verifiedByKeyId", manifest, status, "statusReason", enabled, "networkInternal", "cwasmSha256", "cwasmEngine", "heldUpdate", "updatePolicy") FROM stdin;
\.


--
-- Data for Name: plugin_registrations; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.plugin_registrations (id, "createdAt", "updatedAt", "pluginId", "ingestRoots", scopes, manifest) FROM stdin;
\.


--
-- Data for Name: plugin_scheduled_calls; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.plugin_scheduled_calls ("pluginId", key, "runAt", payload, attempt, version) FROM stdin;
\.


--
-- Data for Name: plugin_sources; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.plugin_sources (id, "createdAt", "updatedAt", url, enabled, "publicKey", "lastRefreshedAt", "lastRefreshError", "cachedCatalog") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	https://fliks-app.github.io/fliks-plugin-catalog/catalog.json	t	\N	\N	\N	\N
\.


--
-- Data for Name: plugin_user_links; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.plugin_user_links ("pluginId", "userId", "linkedAt") FROM stdin;
\.


--
-- Data for Name: podcast_details; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.podcast_details (id, "createdAt", "updatedAt", "mediaId", kind, "originalLanguage", author, "feedUrl", "keepLast", "deletePlayed", "refreshedAt") FROM stdin;
\.


--
-- Data for Name: podcast_episodes; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.podcast_episodes ("itemId", "mediaId", guid, number, "publishedAt", "durationSeconds", "enclosureUrl") FROM stdin;
\.


--
-- Data for Name: provider_namespaces; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.provider_namespaces (name, "pluginId", "signerKeyId", "idPattern", "case", label, "createdAt", "updatedAt", generation) FROM stdin;
\.


--
-- Data for Name: push_subscriptions; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.push_subscriptions (id, "sessionId", platform, sub, endpoint, p256dh, auth, locale, "createdAt", "updatedAt") FROM stdin;
\.


--
-- Data for Name: quality_definitions; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.quality_definitions (id, "createdAt", "updatedAt", "qualityId", title, "minSize", "preferredSize", "maxSize", family) FROM stdin;
\.


--
-- Data for Name: quality_profiles; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.quality_profiles (id, "createdAt", "updatedAt", name, cutoff, items, "upgradeAllowed", "resolutionUpgradeOnly", "minCustomFormatScore", family) FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Default	16	[{"allowed": false, "quality": {"id": 1, "name": "WORKPRINT", "source": "workprint", "resolution": 0}, "sortOrder": 0}, {"allowed": false, "quality": {"id": 2, "name": "CAM", "source": "cam", "resolution": 0}, "sortOrder": 1}, {"allowed": false, "quality": {"id": 3, "name": "TELESYNC", "source": "telesync", "resolution": 0}, "sortOrder": 2}, {"allowed": false, "quality": {"id": 4, "name": "TELECINE", "source": "telecine", "resolution": 0}, "sortOrder": 3}, {"allowed": true, "quality": {"id": 5, "name": "DVD", "source": "dvd", "resolution": 480}, "sortOrder": 4}, {"allowed": true, "quality": {"id": 6, "name": "DVD-R", "source": "dvd", "resolution": 480}, "sortOrder": 5}, {"allowed": true, "quality": {"id": 7, "name": "SDTV", "source": "sdtv", "resolution": 480}, "sortOrder": 6}, {"allowed": true, "quality": {"id": 8, "name": "WEBDL-480p", "source": "web", "resolution": 480}, "sortOrder": 7}, {"allowed": true, "quality": {"id": 9, "name": "WEBRip-480p", "source": "web", "resolution": 480}, "sortOrder": 8}, {"allowed": true, "quality": {"id": 10, "name": "Bluray-480p", "source": "bluray", "resolution": 480}, "sortOrder": 9}, {"allowed": true, "quality": {"id": 11, "name": "HDTV-720p", "source": "hdtv", "resolution": 720}, "sortOrder": 10}, {"allowed": true, "quality": {"id": 12, "name": "WEBDL-720p", "source": "web", "resolution": 720}, "sortOrder": 11}, {"allowed": true, "quality": {"id": 13, "name": "WEBRip-720p", "source": "web", "resolution": 720}, "sortOrder": 12}, {"allowed": true, "quality": {"id": 14, "name": "Bluray-720p", "source": "bluray", "resolution": 720}, "sortOrder": 13}, {"allowed": true, "quality": {"id": 15, "name": "HDTV-1080p", "source": "hdtv", "resolution": 1080}, "sortOrder": 14}, {"allowed": true, "quality": {"id": 16, "name": "WEBDL-1080p", "source": "web", "resolution": 1080}, "sortOrder": 15}, {"allowed": true, "quality": {"id": 17, "name": "WEBRip-1080p", "source": "web", "resolution": 1080}, "sortOrder": 16}, {"allowed": true, "quality": {"id": 18, "name": "Bluray-1080p", "source": "bluray", "resolution": 1080}, "sortOrder": 17}, {"allowed": true, "quality": {"id": 19, "name": "Remux-1080p", "source": "remux", "resolution": 1080}, "sortOrder": 18}, {"allowed": true, "quality": {"id": 20, "name": "HDTV-2160p", "source": "hdtv", "resolution": 2160}, "sortOrder": 19}, {"allowed": true, "quality": {"id": 21, "name": "WEBDL-2160p", "source": "web", "resolution": 2160}, "sortOrder": 20}, {"allowed": true, "quality": {"id": 22, "name": "WEBRip-2160p", "source": "web", "resolution": 2160}, "sortOrder": 21}, {"allowed": true, "quality": {"id": 23, "name": "Bluray-2160p", "source": "bluray", "resolution": 2160}, "sortOrder": 22}, {"allowed": true, "quality": {"id": 24, "name": "Remux-2160p", "source": "remux", "resolution": 2160}, "sortOrder": 23}]	f	f	0	video
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Default	114	[{"allowed": false, "quality": {"id": 101, "name": "Unknown-audio", "source": "unknown", "resolution": 0}, "sortOrder": 0}, {"allowed": true, "quality": {"id": 102, "name": "MP3-64k", "source": "mp3", "resolution": 64}, "sortOrder": 1}, {"allowed": true, "quality": {"id": 103, "name": "MP3-128k", "source": "mp3", "resolution": 128}, "sortOrder": 2}, {"allowed": true, "quality": {"id": 104, "name": "MP3-256k", "source": "mp3", "resolution": 256}, "sortOrder": 3}, {"allowed": true, "quality": {"id": 105, "name": "Vorbis-64k", "source": "vorbis", "resolution": 64}, "sortOrder": 4}, {"allowed": true, "quality": {"id": 106, "name": "Vorbis-128k", "source": "vorbis", "resolution": 128}, "sortOrder": 5}, {"allowed": true, "quality": {"id": 107, "name": "Vorbis-256k", "source": "vorbis", "resolution": 256}, "sortOrder": 6}, {"allowed": true, "quality": {"id": 108, "name": "AAC-64k", "source": "aac", "resolution": 64}, "sortOrder": 7}, {"allowed": true, "quality": {"id": 109, "name": "AAC-128k", "source": "aac", "resolution": 128}, "sortOrder": 8}, {"allowed": true, "quality": {"id": 110, "name": "AAC-256k", "source": "aac", "resolution": 256}, "sortOrder": 9}, {"allowed": true, "quality": {"id": 111, "name": "Opus-64k", "source": "opus", "resolution": 64}, "sortOrder": 10}, {"allowed": true, "quality": {"id": 112, "name": "Opus-128k", "source": "opus", "resolution": 128}, "sortOrder": 11}, {"allowed": true, "quality": {"id": 113, "name": "Opus-256k", "source": "opus", "resolution": 256}, "sortOrder": 12}, {"allowed": true, "quality": {"id": 114, "name": "Lossless-16bit", "source": "lossless", "resolution": 16}, "sortOrder": 13}, {"allowed": true, "quality": {"id": 115, "name": "Lossless-24bit", "source": "lossless", "resolution": 24}, "sortOrder": 14}, {"allowed": true, "quality": {"id": 116, "name": "MP3-320", "source": "mp3", "resolution": 320}, "sortOrder": 15}, {"allowed": true, "quality": {"id": 117, "name": "MP3-V0", "source": "mp3", "resolution": 245}, "sortOrder": 16}]	f	f	0	audio
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Default	205	[{"allowed": false, "quality": {"id": 201, "name": "Unknown-text", "source": "unknown", "resolution": 0}, "sortOrder": 0}, {"allowed": true, "quality": {"id": 202, "name": "PDF", "source": "pdf", "resolution": 0}, "sortOrder": 1}, {"allowed": true, "quality": {"id": 203, "name": "MOBI", "source": "mobi", "resolution": 0}, "sortOrder": 2}, {"allowed": true, "quality": {"id": 204, "name": "AZW3", "source": "azw3", "resolution": 0}, "sortOrder": 3}, {"allowed": true, "quality": {"id": 205, "name": "EPUB", "source": "epub", "resolution": 0}, "sortOrder": 4}, {"allowed": true, "quality": {"id": 206, "name": "FB2", "source": "fb2", "resolution": 0}, "sortOrder": 5}, {"allowed": true, "quality": {"id": 207, "name": "CBZ", "source": "cbz", "resolution": 0}, "sortOrder": 6}]	f	f	0	text
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Default	302	[{"allowed": false, "quality": {"id": 301, "name": "Unknown-image", "source": "unknown", "resolution": 0}, "sortOrder": 0}, {"allowed": true, "quality": {"id": 302, "name": "CBZ", "source": "cbz", "resolution": 0}, "sortOrder": 1}, {"allowed": true, "quality": {"id": 303, "name": "CBR", "source": "cbr", "resolution": 0}, "sortOrder": 2}, {"allowed": true, "quality": {"id": 304, "name": "CB7", "source": "cb7", "resolution": 0}, "sortOrder": 3}, {"allowed": true, "quality": {"id": 305, "name": "PDF", "source": "pdf", "resolution": 0}, "sortOrder": 4}]	f	f	0	image
\.


--
-- Data for Name: recommendation_dismissals; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.recommendation_dismissals (id, "createdAt", "updatedAt", "userId", "mediaId") FROM stdin;
\.


--
-- Data for Name: refresh_tokens; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.refresh_tokens (id, "createdAt", "updatedAt", "userId", "tokenHash", "expiresAt", "revokedAt", "userAgent", "lastUsedAt", "sessionId", "parentId") FROM stdin;
\.


--
-- Data for Name: remote_control_grants; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.remote_control_grants (id, "createdAt", "updatedAt", code, "deviceId", "ownerUserId", "granteeUserId", "deviceName", "codeExpiresAt") FROM stdin;
\.


--
-- Data for Name: request_comments; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.request_comments (id, "createdAt", "updatedAt", message, "requestId", "userId") FROM stdin;
\.


--
-- Data for Name: request_watchers; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.request_watchers ("requestId", "userId", "createdAt") FROM stdin;
\.


--
-- Data for Name: requests; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.requests (id, "createdAt", "updatedAt", "mediaType", title, status, "declinedReason", seasons, "userId", "approvedById", "qualityProfileId", "languageProfileId", "libraryId", "mediaId", "posterUrl", "fanartUrl", kind, provider, "externalId", "folderId", wants, "namespaceGeneration", recordings, "trackCount", "monitorNewSeasons", "decidedAt", "parentId", attempts) FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	movie	Requested Movie	pending	\N	\N	2	\N	\N	\N	1	\N	\N	\N	add	tmdb	9001	\N	\N	\N	\N	\N	\N	\N	\N	0
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	series	Requested Series	approved	\N	\N	4	\N	\N	\N	2	\N	\N	\N	add	tmdb	9002	\N	\N	\N	\N	\N	\N	\N	\N	0
\.


--
-- Data for Name: role_default_libraries; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.role_default_libraries ("roleId", "libraryId") FROM stdin;
2	1
2	2
\.


--
-- Data for Name: roles; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.roles (id, "createdAt", "updatedAt", name, permissions, "isDefault", "maxStreams", "maxTranscodes", "maxBitrateKbps", "maxHeight", "maxAge", "downloadsConcurrent", "downloadsPerPeriod", "downloadPeriodDays", "downloadRateKbps", "unratedVisible", "downloadsAllowed") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Admin	["media.read", "media.create", "media.edit", "media.delete", "media.grab", "livetv.read", "requests.create", "requests.manage", "subtitles.manage", "settings.access", "users.manage", "roles.manage"]	f	\N	\N	\N	\N	\N	\N	\N	\N	\N	f	t
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	User	["media.read", "livetv.read", "requests.create"]	t	\N	\N	\N	\N	\N	\N	\N	\N	\N	f	t
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Readonly	["media.read", "livetv.read"]	f	\N	\N	\N	\N	\N	\N	\N	\N	\N	f	t
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	Manager	["media.read", "users.manage"]	f	\N	\N	\N	\N	\N	\N	\N	\N	\N	f	t
\.


--
-- Data for Name: scene_mappings; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.scene_mappings ("tvdbId", entries, "fetchedAt") FROM stdin;
\.


--
-- Data for Name: series_details; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.series_details (id, "createdAt", "updatedAt", "mediaId", kind, tagline, popularity, "voteCount", "originalLanguage", "productionCountries", "productionCompanies", videos, keywords) FROM stdin;
\.


--
-- Data for Name: series_watches; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.series_watches ("userId", "collectionId", "libraryId", wants, since, "refreshedAt", "failedAdds", "createdAt", "updatedAt", "requestId") FROM stdin;
\.


--
-- Data for Name: sessions; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sessions (id, "userId", method, "userAgent", "createdAt", "lastSeenAt", "revokedAt", "providerId", subject, sid, "idToken", client) FROM stdin;
\.


--
-- Data for Name: subtitle_blacklist; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.subtitle_blacklist (id, "createdAt", "updatedAt", "providerType", "providerFileId", language, "sourceTitle", reason, "mediaId") FROM stdin;
\.


--
-- Data for Name: subtitle_files; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.subtitle_files (id, "createdAt", "updatedAt", language, forced, "hearingImpaired", "providerType", "providerFileId", "filePath", status, "streamIndex", codec, score, synced, "syncOffset", locked, tags, "mediaId", "itemId", "mediaFileId", "hashMatched", "sourceStreamIndex", "translationProviderId", "translationEngine", "translationModel", "translationProviderName", "errorMessage", "syncFailed") FROM stdin;
\.


--
-- Data for Name: subtitle_provider_stats; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.subtitle_provider_stats (id, "queryDate", "queryType", "responseTimeMs", "resultCount", "errorMessage", "providerId") FROM stdin;
\.


--
-- Data for Name: subtitle_providers; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.subtitle_providers (id, "createdAt", "updatedAt", name, type, enabled, settings, priority) FROM stdin;
\.


--
-- Data for Name: track_details; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.track_details ("itemId", "mediaId", "discNumber", "discTitle", "position", "trackNumber", label, "recordingMbid", "releaseTrackMbid", isrc, "durationMs", explicit, gain, peak, popularity, "orphanedAt", "searchText") FROM stdin;
\.


--
-- Data for Name: translation_providers; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.translation_providers (id, "createdAt", "updatedAt", name, engine, enabled, "isDefault", settings) FROM stdin;
\.


--
-- Data for Name: user_external_ids; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.user_external_ids (provider, "externalId", "userId") FROM stdin;
\.


--
-- Data for Name: user_follows; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.user_follows (id, "createdAt", "updatedAt", "followerId", "followingId", status) FROM stdin;
\.


--
-- Data for Name: user_identities; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.user_identities (id, "userId", "providerId", subject, email, "createdAt", "lastLoginAt") FROM stdin;
\.


--
-- Data for Name: user_quotas; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.user_quotas ("userId", kind, "limit") FROM stdin;
\.


--
-- Data for Name: users; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.users (id, "createdAt", "updatedAt", username, email, "passwordHash", "roleId", "mediaServerType", "mediaServerId", avatar, "lastLogin", "isAdmin", enabled, "requirePasswordChange", "quotaPeriodDays", "libraryOrder", "hiddenLibraryIds", "profileVisibility", "shareTastes", "shareRecommendations", "shareWatchHistory", "shareLikes", "shareDisabled", "shareStats", "hideSpoilers", "spoilerHideStills", "spoilerHideOverviews", "spoilerHideTitles", "edlEnabled", "edlAutoSkipCommercials", "sessionSync", "sessionKinds", "whatsNewEnabled", "whatsNewSeen", "pushMuted", "maxStreams", "maxTranscodes", "maxBitrateKbps", "maxHeight", "maxAge", "downloadsConcurrent", "downloadsPerPeriod", "downloadPeriodDays", "downloadRateKbps", "unratedVisible", "downloadsAllowed") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	admin	admin@parity.test	$2b$10$mrdWC15ycA2Rj3R4TkCrmOjREitArik5RyYlTj321tduIJEg6L3j.	\N	local	\N	\N	\N	t	t	f	7	[]	[]	private	f	f	f	f	f	f	f	t	t	t	t	t	f	\N	t	\N	{}	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	user	user@parity.test	$2b$10$eruz5MPbynE0zGJakNz.Megq1Chq0fpuEs3fxZjRiqKstt50S3WjK	2	local	\N	\N	\N	f	t	f	7	[]	[]	private	f	f	f	f	f	f	f	t	t	t	t	t	f	\N	t	\N	{}	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	readonly	readonly@parity.test	$2b$10$.yaNcwA9gwTu4YyRScgESeSOn1XxH53H8H41ix4KFH0IQg1Lr5Of.	3	local	\N	\N	\N	f	t	f	7	[]	[]	private	f	f	f	f	f	f	f	t	t	t	t	t	f	\N	t	\N	{}	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	other	other@parity.test	$2b$10$NELnurd6YNZvN22qu743I.4Hbhm3lp8C2E2fPV8X2M2NII1434f2y	2	local	\N	/api/users/4/avatar?v=1767225600000	\N	f	t	f	7	[]	[]	private	f	f	f	f	f	f	f	t	t	t	t	t	f	\N	t	\N	{}	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
5	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	manager	manager@parity.test	$2b$10$Ut70hjOYdk4JkkYE2.atA.RDi56Nkj1YW6RUYwjPu3bafFozSqCX6	4	local	\N	\N	\N	f	t	f	7	[]	[]	private	f	f	f	f	f	f	f	t	t	t	t	t	f	\N	t	\N	{}	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N	\N
\.


--
-- Data for Name: wants; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.wants (id, "createdAt", "updatedAt", "mediaId", family, language, "qualityProfileId", "minimumAvailability", "folderId") FROM stdin;
1	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	1	video	\N	\N	released	\N
2	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	2	video	\N	\N	released	\N
3	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	3	video	\N	\N	released	\N
4	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	4	video	\N	\N	released	\N
5	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	5	video	\N	\N	released	\N
6	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	6	video	\N	\N	released	\N
7	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	7	video	\N	\N	released	\N
8	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	8	video	\N	\N	released	\N
9	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	9	video	\N	\N	released	\N
10	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	10	video	\N	\N	released	\N
11	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	11	video	\N	\N	released	\N
12	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	12	video	\N	\N	released	\N
13	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	13	video	\N	\N	released	\N
14	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	14	video	\N	\N	released	\N
15	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	15	video	\N	\N	released	\N
16	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	16	video	\N	\N	released	\N
17	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	17	video	\N	\N	released	\N
18	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	18	video	\N	\N	released	\N
19	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	19	video	\N	\N	released	\N
20	2026-01-01 00:00:00+00	2026-01-01 00:00:00+00	20	video	\N	\N	released	\N
\.


--
-- Data for Name: watch_parties; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.watch_parties (id, name, "ownerId", "mediaFileId", "inviteToken", policy, "scheduledAt", status, "position", "createdAt", "startedAt", "endedAt", "reactionsEnabled", "chatEnabled", "linkSharing", "playlistId", public, cover, "hostId", "itemId", rotation) FROM stdin;
\.


--
-- Data for Name: watch_party_invitees; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.watch_party_invitees ("partyId", "userId", source) FROM stdin;
\.


--
-- Data for Name: watch_party_items; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.watch_party_items ("partyId", "position", "mediaFileId", "itemId", "addedBy") FROM stdin;
\.


--
-- Data for Name: watch_party_messages; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.watch_party_messages ("partyId", id, "userId", username, text, system, "sentAt") FROM stdin;
\.


--
-- Data for Name: watch_party_proposals; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.watch_party_proposals (id, "partyId", "proposedBy", "createdAt", "itemId") FROM stdin;
\.


--
-- Data for Name: watch_party_votes; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.watch_party_votes ("proposalId", "userId", value) FROM stdin;
\.


--
-- Data for Name: worker_tokens; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.worker_tokens (id, name, "tokenHash", enabled, "createdAt", "lastSeenAt", "revokedAt", "pathAccess", "pathMappings") FROM stdin;
\.


--
-- Data for Name: works; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.works (id, "createdAt", "updatedAt", mbid, title, "parentWorkId", "composerPersonId", "searchVector") FROM stdin;
\.


--
-- Name: acquisition_events_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.acquisition_events_id_seq', 1, false);


--
-- Name: acquisition_queue_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.acquisition_queue_id_seq', 1, false);


--
-- Name: annotations_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.annotations_id_seq', 1, false);


--
-- Name: api_keys_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.api_keys_id_seq', 1, false);


--
-- Name: app_settings_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.app_settings_id_seq', 3, true);


--
-- Name: auto_approval_rules_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.auto_approval_rules_id_seq', 1, false);


--
-- Name: book_sends_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.book_sends_id_seq', 1, false);


--
-- Name: cleanup_candidates_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.cleanup_candidates_id_seq', 1, false);


--
-- Name: cleanup_exclusions_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.cleanup_exclusions_id_seq', 1, false);


--
-- Name: cleanup_rules_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.cleanup_rules_id_seq', 1, false);


--
-- Name: client_codecs_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.client_codecs_id_seq', 1, false);


--
-- Name: collection_entries_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.collection_entries_id_seq', 1, false);


--
-- Name: collections_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.collections_id_seq', 1, false);


--
-- Name: commands_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.commands_id_seq', 1, false);


--
-- Name: content_recommendations_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.content_recommendations_id_seq', 1, false);


--
-- Name: custom_formats_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.custom_formats_id_seq', 1, false);


--
-- Name: derived_audio_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.derived_audio_id_seq', 1, false);


--
-- Name: device_tokens_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.device_tokens_id_seq', 1, false);


--
-- Name: editions_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.editions_id_seq', 20, true);


--
-- Name: email_devices_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.email_devices_id_seq', 1, false);


--
-- Name: item_credits_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.item_credits_id_seq', 1, false);


--
-- Name: item_groups_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.item_groups_id_seq', 6, true);


--
-- Name: item_markers_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.item_markers_id_seq', 1, false);


--
-- Name: items_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.items_id_seq', 29, true);


--
-- Name: jobs_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.jobs_id_seq', 1, false);


--
-- Name: language_profiles_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.language_profiles_id_seq', 1, true);


--
-- Name: libraries_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.libraries_id_seq', 2, true);


--
-- Name: library_folders_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.library_folders_id_seq', 2, true);


--
-- Name: library_user_access_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.library_user_access_id_seq', 7, true);


--
-- Name: likes_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.likes_id_seq', 3, true);


--
-- Name: livetv_channel_streams_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.livetv_channel_streams_id_seq', 1, false);


--
-- Name: livetv_channels_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.livetv_channels_id_seq', 1, false);


--
-- Name: livetv_group_access_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.livetv_group_access_id_seq', 1, false);


--
-- Name: livetv_guide_channels_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.livetv_guide_channels_id_seq', 1, false);


--
-- Name: livetv_guide_sources_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.livetv_guide_sources_id_seq', 1, false);


--
-- Name: livetv_programs_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.livetv_programs_id_seq', 1, false);


--
-- Name: livetv_sources_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.livetv_sources_id_seq', 1, false);


--
-- Name: livetv_user_channel_prefs_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.livetv_user_channel_prefs_id_seq', 1, false);


--
-- Name: lyrics_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.lyrics_id_seq', 1, false);


--
-- Name: media_credits_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.media_credits_id_seq', 1, false);


--
-- Name: media_details_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.media_details_id_seq', 1, false);


--
-- Name: media_file_scans_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.media_file_scans_id_seq', 1, false);


--
-- Name: media_files_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.media_files_id_seq', 29, true);


--
-- Name: media_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.media_id_seq', 20, true);


--
-- Name: media_issue_comments_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.media_issue_comments_id_seq', 1, false);


--
-- Name: media_issues_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.media_issues_id_seq', 1, false);


--
-- Name: media_servers_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.media_servers_id_seq', 1, false);


--
-- Name: notification_connections_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.notification_connections_id_seq', 1, true);


--
-- Name: oidc_logins_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.oidc_logins_id_seq', 1, false);


--
-- Name: oidc_providers_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.oidc_providers_id_seq', 1, false);


--
-- Name: optimize_profiles_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.optimize_profiles_id_seq', 1, false);


--
-- Name: pairing_requests_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.pairing_requests_id_seq', 1, false);


--
-- Name: persons_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.persons_id_seq', 1, false);


--
-- Name: playback_history_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.playback_history_id_seq', 1, false);


--
-- Name: playback_qoe_events_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.playback_qoe_events_id_seq', 1, false);


--
-- Name: playback_states_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.playback_states_id_seq', 4, true);


--
-- Name: playlist_items_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.playlist_items_id_seq', 3, true);


--
-- Name: playlist_saves_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.playlist_saves_id_seq', 1, false);


--
-- Name: playlist_shares_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.playlist_shares_id_seq', 1, false);


--
-- Name: playlists_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.playlists_id_seq', 1, true);


--
-- Name: plugin_packages_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.plugin_packages_id_seq', 1, false);


--
-- Name: plugin_registrations_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.plugin_registrations_id_seq', 1, false);


--
-- Name: plugin_scheduled_calls_version_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.plugin_scheduled_calls_version_seq', 1, false);


--
-- Name: plugin_sources_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.plugin_sources_id_seq', 1, true);


--
-- Name: provider_namespace_generation; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.provider_namespace_generation', 1, false);


--
-- Name: push_subscriptions_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.push_subscriptions_id_seq', 1, false);


--
-- Name: quality_definitions_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.quality_definitions_id_seq', 1, false);


--
-- Name: quality_profiles_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.quality_profiles_id_seq', 4, true);


--
-- Name: recommendation_dismissals_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.recommendation_dismissals_id_seq', 1, false);


--
-- Name: refresh_tokens_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.refresh_tokens_id_seq', 1, false);


--
-- Name: remote_control_grants_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.remote_control_grants_id_seq', 1, false);


--
-- Name: request_comments_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.request_comments_id_seq', 1, false);


--
-- Name: requests_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.requests_id_seq', 2, true);


--
-- Name: roles_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.roles_id_seq', 4, true);


--
-- Name: sessions_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.sessions_id_seq', 1, false);


--
-- Name: subtitle_blacklist_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.subtitle_blacklist_id_seq', 1, false);


--
-- Name: subtitle_files_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.subtitle_files_id_seq', 1, false);


--
-- Name: subtitle_provider_stats_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.subtitle_provider_stats_id_seq', 1, false);


--
-- Name: subtitle_providers_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.subtitle_providers_id_seq', 1, false);


--
-- Name: translation_providers_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.translation_providers_id_seq', 1, false);


--
-- Name: user_follows_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.user_follows_id_seq', 1, false);


--
-- Name: user_identities_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.user_identities_id_seq', 1, false);


--
-- Name: users_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.users_id_seq', 5, true);


--
-- Name: wants_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.wants_id_seq', 20, true);


--
-- Name: watch_parties_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.watch_parties_id_seq', 1, false);


--
-- Name: watch_party_proposals_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.watch_party_proposals_id_seq', 1, false);


--
-- Name: worker_tokens_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.worker_tokens_id_seq', 1, false);


--
-- Name: works_id_seq; Type: SEQUENCE SET; Schema: public; Owner: -
--

SELECT pg_catalog.setval('public.works_id_seq', 1, false);


--
-- Name: requests PK_0428f484e96f9e6a55955f29b5f; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.requests
    ADD CONSTRAINT "PK_0428f484e96f9e6a55955f29b5f" PRIMARY KEY (id);


--
-- Name: custom_formats PK_076675654bab65414d7c59160eb; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.custom_formats
    ADD CONSTRAINT "PK_076675654bab65414d7c59160eb" PRIMARY KEY (id);


--
-- Name: subtitle_provider_stats PK_07ed845bbe29f017fbadb2e1e06; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_provider_stats
    ADD CONSTRAINT "PK_07ed845bbe29f017fbadb2e1e06" PRIMARY KEY (id);


--
-- Name: livetv_group_access PK_15800fff943da31cff821faabe6; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_group_access
    ADD CONSTRAINT "PK_15800fff943da31cff821faabe6" PRIMARY KEY (id);


--
-- Name: subtitle_files PK_1d4ab28141e13ad42262cab12b3; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_files
    ADD CONSTRAINT "PK_1d4ab28141e13ad42262cab12b3" PRIMARY KEY (id);


--
-- Name: livetv_channel_streams PK_23d8433c02f6064c9c196423089; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_channel_streams
    ADD CONSTRAINT "PK_23d8433c02f6064c9c196423089" PRIMARY KEY (id);


--
-- Name: livetv_programs PK_270df4c18a60727a2340fbd97a2; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_programs
    ADD CONSTRAINT "PK_270df4c18a60727a2340fbd97a2" PRIMARY KEY (id);


--
-- Name: livetv_channels PK_2e6f017729660b63bbc0de27db7; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_channels
    ADD CONSTRAINT "PK_2e6f017729660b63bbc0de27db7" PRIMARY KEY (id);


--
-- Name: subtitle_blacklist PK_3f978f16e490f314ac14a3b4a6a; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_blacklist
    ADD CONSTRAINT "PK_3f978f16e490f314ac14a3b4a6a" PRIMARY KEY (id);


--
-- Name: playback_states PK_40ce4d415c9dcfaf467b7473614; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_states
    ADD CONSTRAINT "PK_40ce4d415c9dcfaf467b7473614" PRIMARY KEY (id);


--
-- Name: app_settings PK_4800b266ba790931744b3e53a74; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.app_settings
    ADD CONSTRAINT "PK_4800b266ba790931744b3e53a74" PRIMARY KEY (id);


--
-- Name: libraries PK_505fedfcad00a09b3734b4223de; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.libraries
    ADD CONSTRAINT "PK_505fedfcad00a09b3734b4223de" PRIMARY KEY (id);


--
-- Name: livetv_user_channel_prefs PK_5e7987b481758c46a49f0301a8d; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_user_channel_prefs
    ADD CONSTRAINT "PK_5e7987b481758c46a49f0301a8d" PRIMARY KEY (id);


--
-- Name: persons PK_74278d8812a049233ce41440ac7; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.persons
    ADD CONSTRAINT "PK_74278d8812a049233ce41440ac7" PRIMARY KEY (id);


--
-- Name: quality_profiles PK_77c6c3df9cc1a3f59166dc60764; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.quality_profiles
    ADD CONSTRAINT "PK_77c6c3df9cc1a3f59166dc60764" PRIMARY KEY (id);


--
-- Name: commands PK_7ac292c3aa19300482b2b190d1e; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.commands
    ADD CONSTRAINT "PK_7ac292c3aa19300482b2b190d1e" PRIMARY KEY (id);


--
-- Name: livetv_guide_channels PK_91d0f326b295847759cd57ae98c; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_guide_channels
    ADD CONSTRAINT "PK_91d0f326b295847759cd57ae98c" PRIMARY KEY (id);


--
-- Name: media_files PK_93b4da6741cd150e76f9ac035d8; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_files
    ADD CONSTRAINT "PK_93b4da6741cd150e76f9ac035d8" PRIMARY KEY (id);


--
-- Name: pairing_requests PK_a088c08f7ba12dc7c2fa652cdb9; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.pairing_requests
    ADD CONSTRAINT "PK_a088c08f7ba12dc7c2fa652cdb9" PRIMARY KEY (id);


--
-- Name: users PK_a3ffb1c0c8416b9fc6f907b7433; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT "PK_a3ffb1c0c8416b9fc6f907b7433" PRIMARY KEY (id);


--
-- Name: subtitle_providers PK_a9b2861711c6befdee0953d3994; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_providers
    ADD CONSTRAINT "PK_a9b2861711c6befdee0953d3994" PRIMARY KEY (id);


--
-- Name: quality_definitions PK_ac863a00261a01b83b7677c2039; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.quality_definitions
    ADD CONSTRAINT "PK_ac863a00261a01b83b7677c2039" PRIMARY KEY (id);


--
-- Name: album_details PK_album_details; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.album_details
    ADD CONSTRAINT "PK_album_details" PRIMARY KEY (id);


--
-- Name: media_file_scans PK_b43c049e9581265f39b2eabc472; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_file_scans
    ADD CONSTRAINT "PK_b43c049e9581265f39b2eabc472" PRIMARY KEY (id);


--
-- Name: notification_connections PK_b77540d9ad6ca4ac46e5db9f26d; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.notification_connections
    ADD CONSTRAINT "PK_b77540d9ad6ca4ac46e5db9f26d" PRIMARY KEY (id);


--
-- Name: language_profiles PK_bf8bfa8caf3eece3d5224afe2be; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.language_profiles
    ADD CONSTRAINT "PK_bf8bfa8caf3eece3d5224afe2be" PRIMARY KEY (id);


--
-- Name: book_details PK_book_details; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_details
    ADD CONSTRAINT "PK_book_details" PRIMARY KEY (id);


--
-- Name: roles PK_c1433d71a4838793a49dcad46ab; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.roles
    ADD CONSTRAINT "PK_c1433d71a4838793a49dcad46ab" PRIMARY KEY (id);


--
-- Name: request_comments PK_c2828c911aaf4d21408bc1e03e8; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.request_comments
    ADD CONSTRAINT "PK_c2828c911aaf4d21408bc1e03e8" PRIMARY KEY (id);


--
-- Name: role_default_libraries PK_c7acdb10cc62d7d2a1b57443de3; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.role_default_libraries
    ADD CONSTRAINT "PK_c7acdb10cc62d7d2a1b57443de3" PRIMARY KEY ("roleId", "libraryId");


--
-- Name: media_servers PK_c7f56b22b880f2d948ffe50b83e; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_servers
    ADD CONSTRAINT "PK_c7f56b22b880f2d948ffe50b83e" PRIMARY KEY (id);


--
-- Name: collection_entries PK_collection_entries; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_entries
    ADD CONSTRAINT "PK_collection_entries" PRIMARY KEY (id);


--
-- Name: collection_external_ids PK_collection_external_ids; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_external_ids
    ADD CONSTRAINT "PK_collection_external_ids" PRIMARY KEY ("collectionId", provider);


--
-- Name: comic_details PK_comic_details; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.comic_details
    ADD CONSTRAINT "PK_comic_details" PRIMARY KEY (id);


--
-- Name: comic_issues PK_comic_issues; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.comic_issues
    ADD CONSTRAINT "PK_comic_issues" PRIMARY KEY ("itemId");


--
-- Name: livetv_sources PK_d63908dc94a2a3e9c02f8307d8e; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_sources
    ADD CONSTRAINT "PK_d63908dc94a2a3e9c02f8307d8e" PRIMARY KEY (id);


--
-- Name: recommendation_dismissals PK_d64fd0160e105d4bcbaa1829711; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.recommendation_dismissals
    ADD CONSTRAINT "PK_d64fd0160e105d4bcbaa1829711" PRIMARY KEY (id);


--
-- Name: library_user_access PK_dbd08312a26a16b56702859aa31; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.library_user_access
    ADD CONSTRAINT "PK_dbd08312a26a16b56702859aa31" PRIMARY KEY (id);


--
-- Name: derived_audio PK_derived_audio; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.derived_audio
    ADD CONSTRAINT "PK_derived_audio" PRIMARY KEY (id);


--
-- Name: discovered_works PK_discovered_works; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discovered_works
    ADD CONSTRAINT "PK_discovered_works" PRIMARY KEY (provider, value);


--
-- Name: auto_approval_rules PK_e15edc2d64990ed78a3a34b12b8; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.auto_approval_rules
    ADD CONSTRAINT "PK_e15edc2d64990ed78a3a34b12b8" PRIMARY KEY (id);


--
-- Name: edition_external_ids PK_edition_external_ids; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.edition_external_ids
    ADD CONSTRAINT "PK_edition_external_ids" PRIMARY KEY ("editionId", provider, value);


--
-- Name: edition_field_sources PK_edition_field_sources; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.edition_field_sources
    ADD CONSTRAINT "PK_edition_field_sources" PRIMARY KEY ("editionId", field);


--
-- Name: livetv_guide_sources PK_ef3aedcfce4e1a3e5c0f53f4aa6; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_guide_sources
    ADD CONSTRAINT "PK_ef3aedcfce4e1a3e5c0f53f4aa6" PRIMARY KEY (id);


--
-- Name: media PK_f4e0fcac36e050de337b670d8bd; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media
    ADD CONSTRAINT "PK_f4e0fcac36e050de337b670d8bd" PRIMARY KEY (id);


--
-- Name: image_keyless_hits PK_image_keyless_hits; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.image_keyless_hits
    ADD CONSTRAINT "PK_image_keyless_hits" PRIMARY KEY (day, agent, served);


--
-- Name: image_keys PK_image_keys; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.image_keys
    ADD CONSTRAINT "PK_image_keys" PRIMARY KEY (purpose, generation);


--
-- Name: item_groups PK_item_groups; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_groups
    ADD CONSTRAINT "PK_item_groups" PRIMARY KEY (id);


--
-- Name: item_markers PK_item_markers; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_markers
    ADD CONSTRAINT "PK_item_markers" PRIMARY KEY (id);


--
-- Name: item_parts PK_item_parts; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_parts
    ADD CONSTRAINT "PK_item_parts" PRIMARY KEY ("itemId", "mediaFileId");


--
-- Name: item_works PK_item_works; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_works
    ADD CONSTRAINT "PK_item_works" PRIMARY KEY ("itemId", "workId");


--
-- Name: items PK_items; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.items
    ADD CONSTRAINT "PK_items" PRIMARY KEY (id);


--
-- Name: kobo_sync_items PK_kobo_sync_items; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kobo_sync_items
    ADD CONSTRAINT "PK_kobo_sync_items" PRIMARY KEY ("tokenId", kind, "refId");


--
-- Name: kosync_progress PK_kosync_progress; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kosync_progress
    ADD CONSTRAINT "PK_kosync_progress" PRIMARY KEY ("userId", document);


--
-- Name: lyrics PK_lyrics; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lyrics
    ADD CONSTRAINT "PK_lyrics" PRIMARY KEY (id);


--
-- Name: lyrics_lookups PK_lyrics_lookups; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lyrics_lookups
    ADD CONSTRAINT "PK_lyrics_lookups" PRIMARY KEY ("itemId", provider);


--
-- Name: media_external_id_aliases PK_media_external_id_aliases; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_external_id_aliases
    ADD CONSTRAINT "PK_media_external_id_aliases" PRIMARY KEY (kind, provider, value);


--
-- Name: media_external_ids PK_media_external_ids; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_external_ids
    ADD CONSTRAINT "PK_media_external_ids" PRIMARY KEY ("mediaId", provider);


--
-- Name: media_field_sources PK_media_field_sources; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_field_sources
    ADD CONSTRAINT "PK_media_field_sources" PRIMARY KEY ("mediaId", field);


--
-- Name: media_file_hashes PK_media_file_hashes; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_file_hashes
    ADD CONSTRAINT "PK_media_file_hashes" PRIMARY KEY ("mediaFileId", kind);


--
-- Name: metadata_snapshots PK_metadata_snapshots; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.metadata_snapshots
    ADD CONSTRAINT "PK_metadata_snapshots" PRIMARY KEY (provider, resource, kind, "externalId", language);


--
-- Name: movie_details PK_movie_details; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.movie_details
    ADD CONSTRAINT "PK_movie_details" PRIMARY KEY (id);


--
-- Name: person_external_id_aliases PK_person_external_id_aliases; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.person_external_id_aliases
    ADD CONSTRAINT "PK_person_external_id_aliases" PRIMARY KEY (provider, value);


--
-- Name: person_external_ids PK_person_external_ids; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.person_external_ids
    ADD CONSTRAINT "PK_person_external_ids" PRIMARY KEY ("personId", provider);


--
-- Name: person_follows PK_person_follows; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.person_follows
    ADD CONSTRAINT "PK_person_follows" PRIMARY KEY ("userId", "personId", role);


--
-- Name: playback_qoe_events PK_playback_qoe_events; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_qoe_events
    ADD CONSTRAINT "PK_playback_qoe_events" PRIMARY KEY (id);


--
-- Name: playback_qoe_sessions PK_playback_qoe_sessions; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_qoe_sessions
    ADD CONSTRAINT "PK_playback_qoe_sessions" PRIMARY KEY ("sessionId");


--
-- Name: plugin_user_links PK_plugin_user_links; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_user_links
    ADD CONSTRAINT "PK_plugin_user_links" PRIMARY KEY ("pluginId", "userId");


--
-- Name: podcast_details PK_podcast_details; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.podcast_details
    ADD CONSTRAINT "PK_podcast_details" PRIMARY KEY (id);


--
-- Name: podcast_episodes PK_podcast_episodes; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.podcast_episodes
    ADD CONSTRAINT "PK_podcast_episodes" PRIMARY KEY ("itemId");


--
-- Name: push_subscriptions PK_push_subscriptions; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.push_subscriptions
    ADD CONSTRAINT "PK_push_subscriptions" PRIMARY KEY (id);


--
-- Name: request_watchers PK_request_watchers; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.request_watchers
    ADD CONSTRAINT "PK_request_watchers" PRIMARY KEY ("requestId", "userId");


--
-- Name: series_details PK_series_details; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.series_details
    ADD CONSTRAINT "PK_series_details" PRIMARY KEY (id);


--
-- Name: series_watches PK_series_watches; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.series_watches
    ADD CONSTRAINT "PK_series_watches" PRIMARY KEY ("userId", "collectionId");


--
-- Name: track_details PK_track_details; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.track_details
    ADD CONSTRAINT "PK_track_details" PRIMARY KEY ("itemId");


--
-- Name: user_external_ids PK_user_external_ids; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_external_ids
    ADD CONSTRAINT "PK_user_external_ids" PRIMARY KEY (provider, "externalId");


--
-- Name: user_quotas PK_user_quotas; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_quotas
    ADD CONSTRAINT "PK_user_quotas" PRIMARY KEY ("userId", kind);


--
-- Name: watch_party_invitees PK_watch_party_invitees; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_invitees
    ADD CONSTRAINT "PK_watch_party_invitees" PRIMARY KEY ("partyId", "userId");


--
-- Name: watch_party_items PK_watch_party_items; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_items
    ADD CONSTRAINT "PK_watch_party_items" PRIMARY KEY ("partyId", "position");


--
-- Name: watch_party_messages PK_watch_party_messages; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_messages
    ADD CONSTRAINT "PK_watch_party_messages" PRIMARY KEY ("partyId", id);


--
-- Name: watch_party_votes PK_watch_party_votes; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_votes
    ADD CONSTRAINT "PK_watch_party_votes" PRIMARY KEY ("proposalId", "userId");


--
-- Name: roles UQ_648e3f5447f725579d7d4ffdfb7; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.roles
    ADD CONSTRAINT "UQ_648e3f5447f725579d7d4ffdfb7" UNIQUE (name);


--
-- Name: app_settings UQ_975c2db59c65c05fd9c6b63a2ab; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.app_settings
    ADD CONSTRAINT "UQ_975c2db59c65c05fd9c6b63a2ab" UNIQUE (key);


--
-- Name: libraries UQ_9fb3b11b4181af695b7cbf06d49; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.libraries
    ADD CONSTRAINT "UQ_9fb3b11b4181af695b7cbf06d49" UNIQUE (name);


--
-- Name: pairing_requests UQ_afa67f327d1abc474061454d0e8; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.pairing_requests
    ADD CONSTRAINT "UQ_afa67f327d1abc474061454d0e8" UNIQUE ("publicId");


--
-- Name: album_details UQ_album_details_media; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.album_details
    ADD CONSTRAINT "UQ_album_details_media" UNIQUE ("mediaId");


--
-- Name: library_user_access UQ_b5a9b3a47bd7b60b3cd2a778b18; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.library_user_access
    ADD CONSTRAINT "UQ_b5a9b3a47bd7b60b3cd2a778b18" UNIQUE ("libraryId", "userId");


--
-- Name: book_details UQ_book_details_media; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_details
    ADD CONSTRAINT "UQ_book_details_media" UNIQUE ("mediaId");


--
-- Name: collection_entries UQ_collection_entries; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_entries
    ADD CONSTRAINT "UQ_collection_entries" UNIQUE NULLS NOT DISTINCT ("collectionId", "mediaId", "itemId");


--
-- Name: collection_external_ids UQ_collection_external_ids; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_external_ids
    ADD CONSTRAINT "UQ_collection_external_ids" UNIQUE (provider, value);


--
-- Name: comic_details UQ_comic_details_media; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.comic_details
    ADD CONSTRAINT "UQ_comic_details_media" UNIQUE ("mediaId");


--
-- Name: comic_issues UQ_comic_issues_number; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.comic_issues
    ADD CONSTRAINT "UQ_comic_issues_number" UNIQUE ("mediaId", kind, "sortNumber");


--
-- Name: editions UQ_editions_id_media; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.editions
    ADD CONSTRAINT "UQ_editions_id_media" UNIQUE (id, "mediaId");


--
-- Name: email_devices UQ_email_devices_userId_name; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_devices
    ADD CONSTRAINT "UQ_email_devices_userId_name" UNIQUE ("userId", name);


--
-- Name: users UQ_fe0bb3f6520ee0469504521e710; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT "UQ_fe0bb3f6520ee0469504521e710" UNIQUE (username);


--
-- Name: item_credits UQ_item_credits_position; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_credits
    ADD CONSTRAINT "UQ_item_credits_position" UNIQUE ("itemId", role, "position");


--
-- Name: item_groups UQ_item_groups_id_media; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_groups
    ADD CONSTRAINT "UQ_item_groups_id_media" UNIQUE (id, "mediaId");


--
-- Name: item_groups UQ_item_groups_media_number; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_groups
    ADD CONSTRAINT "UQ_item_groups_media_number" UNIQUE ("mediaId", number);


--
-- Name: item_parts UQ_item_parts_version_position; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_parts
    ADD CONSTRAINT "UQ_item_parts_version_position" UNIQUE ("itemId", version, "position");


--
-- Name: items UQ_items_group_number; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.items
    ADD CONSTRAINT "UQ_items_group_number" UNIQUE ("groupId", number);


--
-- Name: items UQ_items_id_media; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.items
    ADD CONSTRAINT "UQ_items_id_media" UNIQUE (id, "mediaId");


--
-- Name: library_folders UQ_library_folders_path; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.library_folders
    ADD CONSTRAINT "UQ_library_folders_path" UNIQUE (path);


--
-- Name: media_files UQ_media_files_folder_path; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_files
    ADD CONSTRAINT "UQ_media_files_folder_path" UNIQUE ("folderId", "relativePath");


--
-- Name: media_files UQ_media_files_id_media; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_files
    ADD CONSTRAINT "UQ_media_files_id_media" UNIQUE (id, "mediaId");


--
-- Name: media UQ_media_id_type; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media
    ADD CONSTRAINT "UQ_media_id_type" UNIQUE (id, type);


--
-- Name: media_release_dates UQ_media_release_dates; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_release_dates
    ADD CONSTRAINT "UQ_media_release_dates" UNIQUE NULLS NOT DISTINCT ("mediaId", "editionId", kind);


--
-- Name: movie_details UQ_movie_details_media; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.movie_details
    ADD CONSTRAINT "UQ_movie_details_media" UNIQUE ("mediaId");


--
-- Name: person_external_ids UQ_person_external_ids; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.person_external_ids
    ADD CONSTRAINT "UQ_person_external_ids" UNIQUE (provider, value);


--
-- Name: playback_states UQ_playback_states_user_item; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_states
    ADD CONSTRAINT "UQ_playback_states_user_item" UNIQUE ("userId", "itemId");


--
-- Name: playlist_items UQ_playlist_items_item; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_items
    ADD CONSTRAINT "UQ_playlist_items_item" UNIQUE ("playlistId", "itemId");


--
-- Name: playlist_saves UQ_playlist_saves_pair; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_saves
    ADD CONSTRAINT "UQ_playlist_saves_pair" UNIQUE ("userId", "playlistId");


--
-- Name: playlist_shares UQ_playlist_shares_playlist_user; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_shares
    ADD CONSTRAINT "UQ_playlist_shares_playlist_user" UNIQUE ("playlistId", "userId");


--
-- Name: plugin_packages UQ_plugin_packages_pluginId; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_packages
    ADD CONSTRAINT "UQ_plugin_packages_pluginId" UNIQUE ("pluginId");


--
-- Name: plugin_registrations UQ_plugin_registrations_pluginId; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_registrations
    ADD CONSTRAINT "UQ_plugin_registrations_pluginId" UNIQUE ("pluginId");


--
-- Name: podcast_details UQ_podcast_details_media; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.podcast_details
    ADD CONSTRAINT "UQ_podcast_details_media" UNIQUE ("mediaId");


--
-- Name: podcast_episodes UQ_podcast_episodes_guid; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.podcast_episodes
    ADD CONSTRAINT "UQ_podcast_episodes_guid" UNIQUE ("mediaId", guid);


--
-- Name: push_subscriptions UQ_push_subscriptions_session_platform; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.push_subscriptions
    ADD CONSTRAINT "UQ_push_subscriptions_session_platform" UNIQUE ("sessionId", platform);


--
-- Name: quality_definitions UQ_quality_definitions_family_quality; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.quality_definitions
    ADD CONSTRAINT "UQ_quality_definitions_family_quality" UNIQUE (family, "qualityId");


--
-- Name: quality_profiles UQ_quality_profiles_id_family; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.quality_profiles
    ADD CONSTRAINT "UQ_quality_profiles_id_family" UNIQUE (id, family);


--
-- Name: series_details UQ_series_details_media; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.series_details
    ADD CONSTRAINT "UQ_series_details_media" UNIQUE ("mediaId");


--
-- Name: user_follows UQ_user_follows_pair; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_follows
    ADD CONSTRAINT "UQ_user_follows_pair" UNIQUE ("followerId", "followingId");


--
-- Name: user_identities UQ_user_identities_provider_subject; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_identities
    ADD CONSTRAINT "UQ_user_identities_provider_subject" UNIQUE ("providerId", subject);


--
-- Name: user_identities UQ_user_identities_user_provider; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_identities
    ADD CONSTRAINT "UQ_user_identities_user_provider" UNIQUE ("userId", "providerId");


--
-- Name: wants UQ_wants_media_family_language; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wants
    ADD CONSTRAINT "UQ_wants_media_family_language" UNIQUE NULLS NOT DISTINCT ("mediaId", family, language);


--
-- Name: watch_parties UQ_watch_parties_invite_token; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_parties
    ADD CONSTRAINT "UQ_watch_parties_invite_token" UNIQUE ("inviteToken");


--
-- Name: watch_party_items UQ_watch_party_items_item; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_items
    ADD CONSTRAINT "UQ_watch_party_items_item" UNIQUE ("partyId", "itemId");


--
-- Name: watch_party_proposals UQ_watch_party_proposals_item; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_proposals
    ADD CONSTRAINT "UQ_watch_party_proposals_item" UNIQUE ("partyId", "itemId");


--
-- Name: works UQ_works_mbid; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.works
    ADD CONSTRAINT "UQ_works_mbid" UNIQUE (mbid);


--
-- Name: _sqlx_migrations _sqlx_migrations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public._sqlx_migrations
    ADD CONSTRAINT _sqlx_migrations_pkey PRIMARY KEY (version);


--
-- Name: account_sessions account_sessions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.account_sessions
    ADD CONSTRAINT account_sessions_pkey PRIMARY KEY ("userId");


--
-- Name: acquisition_events acquisition_events_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.acquisition_events
    ADD CONSTRAINT acquisition_events_pkey PRIMARY KEY (id);


--
-- Name: acquisition_queue acquisition_queue_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.acquisition_queue
    ADD CONSTRAINT acquisition_queue_pkey PRIMARY KEY (id);


--
-- Name: annotations annotations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.annotations
    ADD CONSTRAINT annotations_pkey PRIMARY KEY (id);


--
-- Name: api_key_libraries api_key_libraries_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.api_key_libraries
    ADD CONSTRAINT api_key_libraries_pkey PRIMARY KEY ("apiKeyId", "libraryId");


--
-- Name: api_keys api_keys_hash_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.api_keys
    ADD CONSTRAINT api_keys_hash_key UNIQUE (hash);


--
-- Name: api_keys api_keys_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.api_keys
    ADD CONSTRAINT api_keys_pkey PRIMARY KEY (id);


--
-- Name: book_merges book_merges_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_merges
    ADD CONSTRAINT book_merges_pkey PRIMARY KEY ("editionId");


--
-- Name: book_sends book_sends_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_sends
    ADD CONSTRAINT book_sends_pkey PRIMARY KEY (id);


--
-- Name: cleanup_candidates cleanup_candidates_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_candidates
    ADD CONSTRAINT cleanup_candidates_pkey PRIMARY KEY (id);


--
-- Name: cleanup_exclusions cleanup_exclusions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_exclusions
    ADD CONSTRAINT cleanup_exclusions_pkey PRIMARY KEY (id);


--
-- Name: cleanup_rules cleanup_rules_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_rules
    ADD CONSTRAINT cleanup_rules_pkey PRIMARY KEY (id);


--
-- Name: client_codecs client_codecs_deviceId_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_codecs
    ADD CONSTRAINT "client_codecs_deviceId_key" UNIQUE ("deviceId");


--
-- Name: client_codecs client_codecs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.client_codecs
    ADD CONSTRAINT client_codecs_pkey PRIMARY KEY (id);


--
-- Name: collections collections_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collections
    ADD CONSTRAINT collections_pkey PRIMARY KEY (id);


--
-- Name: content_recommendations content_recommendations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.content_recommendations
    ADD CONSTRAINT content_recommendations_pkey PRIMARY KEY (id);


--
-- Name: device_tokens device_tokens_hash_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.device_tokens
    ADD CONSTRAINT device_tokens_hash_key UNIQUE (hash);


--
-- Name: device_tokens device_tokens_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.device_tokens
    ADD CONSTRAINT device_tokens_pkey PRIMARY KEY (id);


--
-- Name: download_grants download_grants_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.download_grants
    ADD CONSTRAINT download_grants_pkey PRIMARY KEY ("userId", "mediaFileId", "periodStart");


--
-- Name: editions editions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.editions
    ADD CONSTRAINT editions_pkey PRIMARY KEY (id);


--
-- Name: email_devices email_devices_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_devices
    ADD CONSTRAINT email_devices_pkey PRIMARY KEY (id);


--
-- Name: health_checks health_checks_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.health_checks
    ADD CONSTRAINT health_checks_pkey PRIMARY KEY (key);


--
-- Name: item_credits item_credits_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_credits
    ADD CONSTRAINT item_credits_pkey PRIMARY KEY (id);


--
-- Name: item_external_ids item_external_ids_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_external_ids
    ADD CONSTRAINT item_external_ids_pkey PRIMARY KEY ("itemId", provider);


--
-- Name: item_version_aliases item_version_aliases_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_version_aliases
    ADD CONSTRAINT item_version_aliases_pkey PRIMARY KEY ("itemId", version);


--
-- Name: jobs jobs_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.jobs
    ADD CONSTRAINT jobs_pkey PRIMARY KEY (id);


--
-- Name: library_folders library_folders_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.library_folders
    ADD CONSTRAINT library_folders_pkey PRIMARY KEY (id);


--
-- Name: likes likes_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes
    ADD CONSTRAINT likes_pkey PRIMARY KEY (id);


--
-- Name: media_credits media_credits_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_credits
    ADD CONSTRAINT media_credits_pkey PRIMARY KEY (id);


--
-- Name: media_issue_comments media_issue_comments_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issue_comments
    ADD CONSTRAINT media_issue_comments_pkey PRIMARY KEY (id);


--
-- Name: media_issues media_issues_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issues
    ADD CONSTRAINT media_issues_pkey PRIMARY KEY (id);


--
-- Name: media_moves media_moves_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_moves
    ADD CONSTRAINT media_moves_pkey PRIMARY KEY ("mediaId");


--
-- Name: oidc_logins oidc_logins_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oidc_logins
    ADD CONSTRAINT oidc_logins_pkey PRIMARY KEY (id);


--
-- Name: oidc_logins oidc_logins_state_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oidc_logins
    ADD CONSTRAINT oidc_logins_state_key UNIQUE (state);


--
-- Name: oidc_providers oidc_providers_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oidc_providers
    ADD CONSTRAINT oidc_providers_pkey PRIMARY KEY (id);


--
-- Name: oidc_role_mappings oidc_role_mappings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oidc_role_mappings
    ADD CONSTRAINT oidc_role_mappings_pkey PRIMARY KEY ("providerId", "group");


--
-- Name: optimize_profiles optimize_profiles_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.optimize_profiles
    ADD CONSTRAINT optimize_profiles_pkey PRIMARY KEY (id);


--
-- Name: playback_history playback_history_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_history
    ADD CONSTRAINT playback_history_pkey PRIMARY KEY (id);


--
-- Name: playlist_items playlist_items_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_items
    ADD CONSTRAINT playlist_items_pkey PRIMARY KEY (id);


--
-- Name: playlist_saves playlist_saves_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_saves
    ADD CONSTRAINT playlist_saves_pkey PRIMARY KEY (id);


--
-- Name: playlist_shares playlist_shares_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_shares
    ADD CONSTRAINT playlist_shares_pkey PRIMARY KEY (id);


--
-- Name: playlists playlists_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlists
    ADD CONSTRAINT playlists_pkey PRIMARY KEY (id);


--
-- Name: plugin_kept_data plugin_kept_data_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_kept_data
    ADD CONSTRAINT plugin_kept_data_pkey PRIMARY KEY ("pluginId");


--
-- Name: plugin_packages plugin_packages_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_packages
    ADD CONSTRAINT plugin_packages_pkey PRIMARY KEY (id);


--
-- Name: plugin_registrations plugin_registrations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_registrations
    ADD CONSTRAINT plugin_registrations_pkey PRIMARY KEY (id);


--
-- Name: plugin_scheduled_calls plugin_scheduled_calls_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_scheduled_calls
    ADD CONSTRAINT plugin_scheduled_calls_pkey PRIMARY KEY ("pluginId", key);


--
-- Name: plugin_sources plugin_sources_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_sources
    ADD CONSTRAINT plugin_sources_pkey PRIMARY KEY (id);


--
-- Name: provider_namespaces provider_namespaces_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.provider_namespaces
    ADD CONSTRAINT provider_namespaces_pkey PRIMARY KEY (name);


--
-- Name: push_subscriptions push_subscriptions_sub_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.push_subscriptions
    ADD CONSTRAINT push_subscriptions_sub_key UNIQUE (sub);


--
-- Name: refresh_tokens refresh_tokens_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_tokens
    ADD CONSTRAINT refresh_tokens_pkey PRIMARY KEY (id);


--
-- Name: remote_control_grants remote_control_grants_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.remote_control_grants
    ADD CONSTRAINT remote_control_grants_pkey PRIMARY KEY (id);


--
-- Name: scene_mappings scene_mappings_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.scene_mappings
    ADD CONSTRAINT scene_mappings_pkey PRIMARY KEY ("tvdbId");


--
-- Name: sessions sessions_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sessions
    ADD CONSTRAINT sessions_pkey PRIMARY KEY (id);


--
-- Name: translation_providers translation_providers_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.translation_providers
    ADD CONSTRAINT translation_providers_pkey PRIMARY KEY (id);


--
-- Name: user_follows user_follows_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_follows
    ADD CONSTRAINT user_follows_pkey PRIMARY KEY (id);


--
-- Name: user_identities user_identities_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_identities
    ADD CONSTRAINT user_identities_pkey PRIMARY KEY (id);


--
-- Name: wants wants_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wants
    ADD CONSTRAINT wants_pkey PRIMARY KEY (id);


--
-- Name: watch_parties watch_parties_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_parties
    ADD CONSTRAINT watch_parties_pkey PRIMARY KEY (id);


--
-- Name: watch_party_proposals watch_party_proposals_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_proposals
    ADD CONSTRAINT watch_party_proposals_pkey PRIMARY KEY (id);


--
-- Name: worker_tokens worker_tokens_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.worker_tokens
    ADD CONSTRAINT worker_tokens_pkey PRIMARY KEY (id);


--
-- Name: worker_tokens worker_tokens_tokenHash_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.worker_tokens
    ADD CONSTRAINT "worker_tokens_tokenHash_key" UNIQUE ("tokenHash");


--
-- Name: works works_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.works
    ADD CONSTRAINT works_pkey PRIMARY KEY (id);


--
-- Name: IDX_2675281c4a4e36f69c7a07bff7; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_2675281c4a4e36f69c7a07bff7" ON public.recommendation_dismissals USING btree ("userId");


--
-- Name: IDX_28efb3a0402a49dca862fb62e6; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_28efb3a0402a49dca862fb62e6" ON public.remote_control_grants USING btree ("granteeUserId");


--
-- Name: IDX_34d4b3c63c41ebc088ba3cfcdb; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_34d4b3c63c41ebc088ba3cfcdb" ON public.remote_control_grants USING btree ("deviceId");


--
-- Name: IDX_35326c2d082f6619e340bc365f; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_35326c2d082f6619e340bc365f" ON public.pairing_requests USING btree ("userId");


--
-- Name: IDX_590ddc457345bff7d6a9c70416; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_590ddc457345bff7d6a9c70416" ON public.pairing_requests USING btree ("deviceId");


--
-- Name: IDX_642c4b48b2c022d0baae6cc122; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_642c4b48b2c022d0baae6cc122" ON public.role_default_libraries USING btree ("roleId");


--
-- Name: IDX_735e31a7f8cf53db91cc04339d; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_735e31a7f8cf53db91cc04339d" ON public.remote_control_grants USING btree (code);


--
-- Name: IDX_7f3a35a769725163823e1162a9; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_7f3a35a769725163823e1162a9" ON public.role_default_libraries USING btree ("libraryId");


--
-- Name: IDX_a5a52f3d116c44c2944f0b1088; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_a5a52f3d116c44c2944f0b1088" ON public.remote_control_grants USING btree ("ownerUserId");


--
-- Name: IDX_account_sessions_item; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_account_sessions_item" ON public.account_sessions USING btree ("itemId");


--
-- Name: IDX_account_sessions_media_file; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_account_sessions_media_file" ON public.account_sessions USING btree ("mediaFileId");


--
-- Name: IDX_acquisition_events_group; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_acquisition_events_group" ON public.acquisition_events USING btree ("groupId");


--
-- Name: IDX_acquisition_events_item; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_acquisition_events_item" ON public.acquisition_events USING btree ("itemId");


--
-- Name: IDX_acquisition_events_media_at; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_acquisition_events_media_at" ON public.acquisition_events USING btree ("mediaId", at DESC);


--
-- Name: IDX_acquisition_events_queue; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_acquisition_events_queue" ON public.acquisition_events USING btree ("queueId");


--
-- Name: IDX_acquisition_events_search; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_acquisition_events_search" ON public.acquisition_events USING btree ("mediaId", "groupId", "itemId", family, language, at DESC) WHERE (kind = 'search'::text);


--
-- Name: IDX_acquisition_queue_closed_ref; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_acquisition_queue_closed_ref" ON public.acquisition_queue USING btree ("pluginId", ref, id DESC) WHERE ("finishedAt" IS NOT NULL);


--
-- Name: IDX_acquisition_queue_history; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_acquisition_queue_history" ON public.acquisition_queue USING btree ("finishedAt" DESC, id DESC) WHERE (("finishedAt" IS NOT NULL) AND ("deletedAt" IS NULL));


--
-- Name: IDX_acquisition_queue_media; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_acquisition_queue_media" ON public.acquisition_queue USING btree ("mediaId", "finishedAt");


--
-- Name: IDX_afa67f327d1abc474061454d0e; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_afa67f327d1abc474061454d0e" ON public.pairing_requests USING btree ("publicId");


--
-- Name: IDX_album_details_group; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_album_details_group" ON public.album_details USING btree ("releaseGroupMbid") WHERE ("releaseGroupMbid" IS NOT NULL);


--
-- Name: IDX_annotations_item; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_annotations_item" ON public.annotations USING btree ("itemId");


--
-- Name: IDX_annotations_user_item; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_annotations_user_item" ON public.annotations USING btree ("userId", "itemId", "createdAt");


--
-- Name: IDX_api_key_libraries_libraryId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_api_key_libraries_libraryId" ON public.api_key_libraries USING btree ("libraryId");


--
-- Name: IDX_book_merges_folderId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_book_merges_folderId" ON public.book_merges USING btree ("folderId");


--
-- Name: IDX_book_merges_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_book_merges_mediaId" ON public.book_merges USING btree ("mediaId");


--
-- Name: IDX_book_sends_deviceId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_book_sends_deviceId" ON public.book_sends USING btree ("deviceId");


--
-- Name: IDX_book_sends_fileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_book_sends_fileId" ON public.book_sends USING btree ("fileId");


--
-- Name: IDX_book_sends_userId_createdAt; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_book_sends_userId_createdAt" ON public.book_sends USING btree ("userId", "createdAt");


--
-- Name: IDX_cleanup_candidates_groupId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_cleanup_candidates_groupId" ON public.cleanup_candidates USING btree ("groupId");


--
-- Name: IDX_cleanup_candidates_itemId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_cleanup_candidates_itemId" ON public.cleanup_candidates USING btree ("itemId");


--
-- Name: IDX_cleanup_candidates_ruleId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_cleanup_candidates_ruleId" ON public.cleanup_candidates USING btree ("ruleId");


--
-- Name: IDX_cleanup_exclusions_groupId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_cleanup_exclusions_groupId" ON public.cleanup_exclusions USING btree ("groupId");


--
-- Name: IDX_cleanup_exclusions_itemId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_cleanup_exclusions_itemId" ON public.cleanup_exclusions USING btree ("itemId");


--
-- Name: IDX_cleanup_exclusions_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_cleanup_exclusions_userId" ON public.cleanup_exclusions USING btree ("userId");


--
-- Name: IDX_collection_entries_item_media; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_collection_entries_item_media" ON public.collection_entries USING btree ("itemId", "mediaId");


--
-- Name: IDX_collection_entries_media; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_collection_entries_media" ON public.collection_entries USING btree ("mediaId");


--
-- Name: IDX_content_recommendations_groupId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_content_recommendations_groupId" ON public.content_recommendations USING btree ("groupId");


--
-- Name: IDX_content_recommendations_itemId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_content_recommendations_itemId" ON public.content_recommendations USING btree ("itemId");


--
-- Name: IDX_content_recommendations_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_content_recommendations_mediaId" ON public.content_recommendations USING btree ("mediaId");


--
-- Name: IDX_content_recommendations_recipient; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_content_recommendations_recipient" ON public.content_recommendations USING btree ("recipientId");


--
-- Name: IDX_content_recommendations_senderId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_content_recommendations_senderId" ON public.content_recommendations USING btree ("senderId");


--
-- Name: IDX_derived_audio_last_used; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_derived_audio_last_used" ON public.derived_audio USING btree ("lastUsedAt");


--
-- Name: IDX_device_tokens_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_device_tokens_userId" ON public.device_tokens USING btree ("userId");


--
-- Name: IDX_discovered_works_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_discovered_works_mediaId" ON public.discovered_works USING btree ("mediaId");


--
-- Name: IDX_download_grants_media_file; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_download_grants_media_file" ON public.download_grants USING btree ("mediaFileId");


--
-- Name: IDX_eb83c621e1daf59140e1e1be0a; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_eb83c621e1daf59140e1e1be0a" ON public.playback_states USING btree ("userId", completed, "lastPlayedAt");


--
-- Name: IDX_edition_external_ids_edition_media; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_edition_external_ids_edition_media" ON public.edition_external_ids USING btree ("editionId", "mediaId");


--
-- Name: IDX_edition_external_ids_lookup; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_edition_external_ids_lookup" ON public.edition_external_ids USING btree (provider, value);


--
-- Name: IDX_editions_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_editions_mediaId" ON public.editions USING btree ("mediaId");


--
-- Name: IDX_item_credits_person; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_item_credits_person" ON public.item_credits USING btree ("personId", role);


--
-- Name: IDX_item_external_ids_value; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_item_external_ids_value" ON public.item_external_ids USING btree (provider, value);


--
-- Name: IDX_item_groups_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_item_groups_mediaId" ON public.item_groups USING btree ("mediaId");


--
-- Name: IDX_item_markers_file; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_item_markers_file" ON public.item_markers USING btree ("mediaFileId") WHERE ("mediaFileId" IS NOT NULL);


--
-- Name: IDX_item_markers_itemId_mediaFileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_item_markers_itemId_mediaFileId" ON public.item_markers USING btree ("itemId", "mediaFileId");


--
-- Name: IDX_item_parts_itemId_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_item_parts_itemId_mediaId" ON public.item_parts USING btree ("itemId", "mediaId");


--
-- Name: IDX_item_parts_mediaFileId_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_item_parts_mediaFileId_mediaId" ON public.item_parts USING btree ("mediaFileId", "mediaId");


--
-- Name: IDX_item_works_work; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_item_works_work" ON public.item_works USING btree ("workId");


--
-- Name: IDX_items_airDate; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_items_airDate" ON public.items USING btree ("airDate") WHERE ("airDate" IS NOT NULL);


--
-- Name: IDX_items_editionId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_items_editionId" ON public.items USING btree ("editionId", "groupId", id);


--
-- Name: IDX_items_groupId_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_items_groupId_mediaId" ON public.items USING btree ("groupId", "mediaId");


--
-- Name: IDX_items_mediaId_editionId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_items_mediaId_editionId" ON public.items USING btree ("mediaId", "editionId");


--
-- Name: IDX_items_title_lower; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_items_title_lower" ON public.items USING btree (lower((title)::text), id);


--
-- Name: IDX_jobs_lease; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_jobs_lease" ON public.jobs USING btree ("leaseUntil") WHERE (state = 'leased'::text);


--
-- Name: IDX_jobs_media_file; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_jobs_media_file" ON public.jobs USING btree ("mediaFileId");


--
-- Name: IDX_jobs_take; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_jobs_take" ON public.jobs USING btree (priority DESC, id) WHERE (state = 'queued'::text);


--
-- Name: IDX_kosync_progress_mediaFileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_kosync_progress_mediaFileId" ON public.kosync_progress USING btree ("mediaFileId");


--
-- Name: IDX_libraries_defaultLanguageProfileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_libraries_defaultLanguageProfileId" ON public.libraries USING btree ("defaultLanguageProfileId");


--
-- Name: IDX_libraries_defaultQualityProfileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_libraries_defaultQualityProfileId" ON public.libraries USING btree ("defaultQualityProfileId");


--
-- Name: IDX_libraries_optimize_profile; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_libraries_optimize_profile" ON public.libraries USING btree ("optimizeProfileId");


--
-- Name: IDX_library_folders_libraryId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_library_folders_libraryId" ON public.library_folders USING btree ("libraryId");


--
-- Name: IDX_library_user_access_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_library_user_access_userId" ON public.library_user_access USING btree ("userId");


--
-- Name: IDX_likes_groupId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_likes_groupId" ON public.likes USING btree ("groupId");


--
-- Name: IDX_likes_itemId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_likes_itemId" ON public.likes USING btree ("itemId");


--
-- Name: IDX_likes_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_likes_mediaId" ON public.likes USING btree ("mediaId");


--
-- Name: IDX_likes_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_likes_user" ON public.likes USING btree ("userId");


--
-- Name: IDX_livetv_channel_streams_channelId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_livetv_channel_streams_channelId" ON public.livetv_channel_streams USING btree ("channelId");


--
-- Name: IDX_livetv_channels_group; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_livetv_channels_group" ON public.livetv_channels USING btree ("groupName");


--
-- Name: IDX_livetv_channels_group_norm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_livetv_channels_group_norm" ON public.livetv_channels USING btree (lower(btrim(("groupName")::text)));


--
-- Name: IDX_livetv_channels_guide; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_livetv_channels_guide" ON public.livetv_channels USING btree ("guideChannelId");


--
-- Name: IDX_livetv_guide_sources_sourceId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_livetv_guide_sources_sourceId" ON public.livetv_guide_sources USING btree ("sourceId");


--
-- Name: IDX_livetv_programs_channel_start; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_livetv_programs_channel_start" ON public.livetv_programs USING btree ("guideChannelId", "startsAt");


--
-- Name: IDX_livetv_programs_source_channel_start; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_livetv_programs_source_channel_start" ON public.livetv_programs USING btree ("guideSourceId", "guideChannelId", "startsAt");


--
-- Name: IDX_livetv_programs_window; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_livetv_programs_window" ON public.livetv_programs USING btree ("startsAt", "endsAt");


--
-- Name: IDX_livetv_user_channel_prefs_channelId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_livetv_user_channel_prefs_channelId" ON public.livetv_user_channel_prefs USING btree ("channelId");


--
-- Name: IDX_lyrics_media_file; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_lyrics_media_file" ON public.lyrics USING btree ("mediaFileId");


--
-- Name: IDX_media_addedById; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_addedById" ON public.media USING btree ("addedById");


--
-- Name: IDX_media_credits_mediaId_editionId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_credits_mediaId_editionId" ON public.media_credits USING btree ("mediaId", "editionId");


--
-- Name: IDX_media_credits_media_role; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_credits_media_role" ON public.media_credits USING btree ("mediaId", role, "position");


--
-- Name: IDX_media_credits_person; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_credits_person" ON public.media_credits USING btree ("personId", role);


--
-- Name: IDX_media_external_id_aliases_media_kind; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_external_id_aliases_media_kind" ON public.media_external_id_aliases USING btree ("mediaId", kind);


--
-- Name: IDX_media_external_ids_lookup; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_external_ids_lookup" ON public.media_external_ids USING btree (provider, value);


--
-- Name: IDX_media_external_ids_mediaId_kind; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_external_ids_mediaId_kind" ON public.media_external_ids USING btree ("mediaId", kind);


--
-- Name: IDX_media_file_hashes_lookup; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_file_hashes_lookup" ON public.media_file_hashes USING btree (kind, hash);


--
-- Name: IDX_media_files_mediaId_createdAt; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_files_mediaId_createdAt" ON public.media_files USING btree ("mediaId", "createdAt");


--
-- Name: IDX_media_issue_comments_issue; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_issue_comments_issue" ON public.media_issue_comments USING btree ("issueId");


--
-- Name: IDX_media_issue_comments_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_issue_comments_user" ON public.media_issue_comments USING btree ("userId");


--
-- Name: IDX_media_issues_file; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_issues_file" ON public.media_issues USING btree ("mediaFileId");


--
-- Name: IDX_media_issues_item; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_issues_item" ON public.media_issues USING btree ("itemId");


--
-- Name: IDX_media_issues_media_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_issues_media_status" ON public.media_issues USING btree ("mediaId", status);


--
-- Name: IDX_media_issues_resolved_by; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_issues_resolved_by" ON public.media_issues USING btree ("resolvedById");


--
-- Name: IDX_media_issues_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_issues_user" ON public.media_issues USING btree ("userId");


--
-- Name: IDX_media_languageProfileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_languageProfileId" ON public.media USING btree ("languageProfileId");


--
-- Name: IDX_media_lastFileAddedAt; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_lastFileAddedAt" ON public.media USING btree ("lastFileAddedAt" DESC, id);


--
-- Name: IDX_media_libraryId_createdAt; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_libraryId_createdAt" ON public.media USING btree ("libraryId", "createdAt", id);


--
-- Name: IDX_media_libraryId_title; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_libraryId_title" ON public.media USING btree ("libraryId", title, id);


--
-- Name: IDX_media_originalTitle_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_originalTitle_trgm" ON public.media USING gin (public.f_unaccent(("originalTitle")::text) public.gin_trgm_ops);


--
-- Name: IDX_media_release_dates_date; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_release_dates_date" ON public.media_release_dates USING btree (date);


--
-- Name: IDX_media_release_dates_edition_media; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_release_dates_edition_media" ON public.media_release_dates USING btree ("editionId", "mediaId");


--
-- Name: IDX_media_sortCreator; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_sortCreator" ON public.media USING btree ("sortCreator");


--
-- Name: IDX_media_title_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_media_title_trgm" ON public.media USING gin (public.f_unaccent((title)::text) public.gin_trgm_ops);


--
-- Name: IDX_metadata_snapshots_expires; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_metadata_snapshots_expires" ON public.metadata_snapshots USING btree ("expiresAt");


--
-- Name: IDX_oidc_logins_linkUserId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_oidc_logins_linkUserId" ON public.oidc_logins USING btree ("linkUserId");


--
-- Name: IDX_oidc_logins_providerId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_oidc_logins_providerId" ON public.oidc_logins USING btree ("providerId");


--
-- Name: IDX_oidc_role_mappings_roleId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_oidc_role_mappings_roleId" ON public.oidc_role_mappings USING btree ("roleId");


--
-- Name: IDX_pairing_requests_approvedByUserId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_pairing_requests_approvedByUserId" ON public.pairing_requests USING btree ("approvedByUserId");


--
-- Name: IDX_pairing_requests_clientNet; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_pairing_requests_clientNet" ON public.pairing_requests USING btree ("clientNet") WHERE ((status)::text = 'pending'::text);


--
-- Name: IDX_person_external_id_aliases_person; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_person_external_id_aliases_person" ON public.person_external_id_aliases USING btree ("personId");


--
-- Name: IDX_person_follows_libraryId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_person_follows_libraryId" ON public.person_follows USING btree ("libraryId");


--
-- Name: IDX_person_follows_personId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_person_follows_personId" ON public.person_follows USING btree ("personId");


--
-- Name: IDX_persons_name_key; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_persons_name_key" ON public.persons USING btree (public.name_key((name)::text));


--
-- Name: IDX_playback_history_core_user_id; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_history_core_user_id" ON public.playback_history USING btree ("userId", id) WHERE (source IS NULL);


--
-- Name: IDX_playback_history_item_playedAt; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_history_item_playedAt" ON public.playback_history USING btree ("itemId", "playedAt");


--
-- Name: IDX_playback_history_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_history_userId" ON public.playback_history USING btree ("userId");


--
-- Name: IDX_playback_qoe_events_session; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_qoe_events_session" ON public.playback_qoe_events USING btree ("sessionId");


--
-- Name: IDX_playback_qoe_sessions_device; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_qoe_sessions_device" ON public.playback_qoe_sessions USING btree ("deviceLabel");


--
-- Name: IDX_playback_qoe_sessions_last_seen; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_qoe_sessions_last_seen" ON public.playback_qoe_sessions USING btree ("lastSeenAt");


--
-- Name: IDX_playback_qoe_sessions_playback; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_qoe_sessions_playback" ON public.playback_qoe_sessions USING btree ("userId", "playbackId");


--
-- Name: IDX_playback_qoe_sessions_playback_verdict; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_qoe_sessions_playback_verdict" ON public.playback_qoe_sessions USING btree ("playbackVerdict");


--
-- Name: IDX_playback_states_history; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_states_history" ON public.playback_states USING btree ("userId", "playedAt" DESC) WHERE ("playedAt" IS NOT NULL);


--
-- Name: IDX_playback_states_itemId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_states_itemId" ON public.playback_states USING btree ("itemId");


--
-- Name: IDX_playback_states_mediaFileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playback_states_mediaFileId" ON public.playback_states USING btree ("mediaFileId");


--
-- Name: IDX_playlist_items_addedById; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playlist_items_addedById" ON public.playlist_items USING btree ("addedById");


--
-- Name: IDX_playlist_items_itemId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playlist_items_itemId" ON public.playlist_items USING btree ("itemId");


--
-- Name: IDX_playlist_items_playlist_position; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playlist_items_playlist_position" ON public.playlist_items USING btree ("playlistId", "position");


--
-- Name: IDX_playlist_saves_playlistId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playlist_saves_playlistId" ON public.playlist_saves USING btree ("playlistId");


--
-- Name: IDX_playlist_saves_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playlist_saves_user" ON public.playlist_saves USING btree ("userId");


--
-- Name: IDX_playlist_shares_playlistId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playlist_shares_playlistId" ON public.playlist_shares USING btree ("playlistId");


--
-- Name: IDX_playlist_shares_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playlist_shares_userId" ON public.playlist_shares USING btree ("userId");


--
-- Name: IDX_playlists_ownerId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_playlists_ownerId" ON public.playlists USING btree ("ownerId");


--
-- Name: IDX_plugin_scheduled_calls_runAt; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_plugin_scheduled_calls_runAt" ON public.plugin_scheduled_calls USING btree ("runAt");


--
-- Name: IDX_plugin_user_links_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_plugin_user_links_userId" ON public.plugin_user_links USING btree ("userId");


--
-- Name: IDX_podcast_details_media_kind; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_podcast_details_media_kind" ON public.podcast_details USING btree ("mediaId", kind);


--
-- Name: IDX_podcast_episodes_item_media; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_podcast_episodes_item_media" ON public.podcast_episodes USING btree ("itemId", "mediaId");


--
-- Name: IDX_podcast_episodes_published; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_podcast_episodes_published" ON public.podcast_episodes USING btree ("mediaId", "publishedAt" DESC);


--
-- Name: IDX_provider_namespaces_pluginId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_provider_namespaces_pluginId" ON public.provider_namespaces USING btree ("pluginId");


--
-- Name: IDX_recommendation_dismissals_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_recommendation_dismissals_mediaId" ON public.recommendation_dismissals USING btree ("mediaId");


--
-- Name: IDX_refresh_tokens_parentId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_refresh_tokens_parentId" ON public.refresh_tokens USING btree ("parentId");


--
-- Name: IDX_refresh_tokens_sessionId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_refresh_tokens_sessionId" ON public.refresh_tokens USING btree ("sessionId");


--
-- Name: IDX_refresh_tokens_tokenHash; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_refresh_tokens_tokenHash" ON public.refresh_tokens USING btree ("tokenHash");


--
-- Name: IDX_refresh_tokens_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_refresh_tokens_userId" ON public.refresh_tokens USING btree ("userId");


--
-- Name: IDX_request_comments_requestId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_request_comments_requestId" ON public.request_comments USING btree ("requestId");


--
-- Name: IDX_request_comments_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_request_comments_userId" ON public.request_comments USING btree ("userId");


--
-- Name: IDX_request_watchers_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_request_watchers_user" ON public.request_watchers USING btree ("userId");


--
-- Name: IDX_requests_approvedById; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_requests_approvedById" ON public.requests USING btree ("approvedById");


--
-- Name: IDX_requests_folderId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_requests_folderId" ON public.requests USING btree ("folderId");


--
-- Name: IDX_requests_languageProfileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_requests_languageProfileId" ON public.requests USING btree ("languageProfileId");


--
-- Name: IDX_requests_libraryId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_requests_libraryId" ON public.requests USING btree ("libraryId");


--
-- Name: IDX_requests_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_requests_mediaId" ON public.requests USING btree ("mediaId");


--
-- Name: IDX_requests_parentId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_requests_parentId" ON public.requests USING btree ("parentId");


--
-- Name: IDX_requests_qualityProfileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_requests_qualityProfileId" ON public.requests USING btree ("qualityProfileId");


--
-- Name: IDX_requests_title; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_requests_title" ON public.requests USING btree ("mediaType", provider, "externalId");


--
-- Name: IDX_requests_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_requests_userId" ON public.requests USING btree ("userId");


--
-- Name: IDX_series_watches_collectionId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_series_watches_collectionId" ON public.series_watches USING btree ("collectionId");


--
-- Name: IDX_series_watches_libraryId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_series_watches_libraryId" ON public.series_watches USING btree ("libraryId");


--
-- Name: IDX_series_watches_requestId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_series_watches_requestId" ON public.series_watches USING btree ("requestId");


--
-- Name: IDX_sessions_provider_sid; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_sessions_provider_sid" ON public.sessions USING btree ("providerId", sid);


--
-- Name: IDX_sessions_provider_subject; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_sessions_provider_subject" ON public.sessions USING btree ("providerId", subject);


--
-- Name: IDX_sessions_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_sessions_userId" ON public.sessions USING btree ("userId");


--
-- Name: IDX_subtitle_blacklist_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_subtitle_blacklist_mediaId" ON public.subtitle_blacklist USING btree ("mediaId");


--
-- Name: IDX_subtitle_files_itemId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_subtitle_files_itemId" ON public.subtitle_files USING btree ("itemId");


--
-- Name: IDX_subtitle_files_mediaFileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_subtitle_files_mediaFileId" ON public.subtitle_files USING btree ("mediaFileId");


--
-- Name: IDX_subtitle_files_mediaId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_subtitle_files_mediaId" ON public.subtitle_files USING btree ("mediaId");


--
-- Name: IDX_subtitle_files_translationProviderId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_subtitle_files_translationProviderId" ON public.subtitle_files USING btree ("translationProviderId");


--
-- Name: IDX_subtitle_provider_stats_providerId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_subtitle_provider_stats_providerId" ON public.subtitle_provider_stats USING btree ("providerId");


--
-- Name: IDX_track_details_isrc; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_track_details_isrc" ON public.track_details USING btree (isrc) WHERE (isrc IS NOT NULL);


--
-- Name: IDX_track_details_media; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_track_details_media" ON public.track_details USING btree ("mediaId");


--
-- Name: IDX_track_details_recording; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_track_details_recording" ON public.track_details USING btree ("recordingMbid") WHERE ("recordingMbid" IS NOT NULL);


--
-- Name: IDX_track_details_searchText_trgm; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_track_details_searchText_trgm" ON public.track_details USING gin ("searchText" public.gin_trgm_ops);


--
-- Name: IDX_user_external_ids_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_user_external_ids_user" ON public.user_external_ids USING btree ("userId");


--
-- Name: IDX_user_follows_follower; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_user_follows_follower" ON public.user_follows USING btree ("followerId");


--
-- Name: IDX_user_follows_following; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_user_follows_following" ON public.user_follows USING btree ("followingId");


--
-- Name: IDX_users_roleId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_users_roleId" ON public.users USING btree ("roleId");


--
-- Name: IDX_wants_family_qualityProfileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_wants_family_qualityProfileId" ON public.wants USING btree (family, "qualityProfileId");


--
-- Name: IDX_wants_folderId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_wants_folderId" ON public.wants USING btree ("folderId");


--
-- Name: IDX_wants_qualityProfileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_wants_qualityProfileId" ON public.wants USING btree ("qualityProfileId");


--
-- Name: IDX_watch_parties_hostId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_parties_hostId" ON public.watch_parties USING btree ("hostId");


--
-- Name: IDX_watch_parties_itemId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_parties_itemId" ON public.watch_parties USING btree ("itemId");


--
-- Name: IDX_watch_parties_owner; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_parties_owner" ON public.watch_parties USING btree ("ownerId");


--
-- Name: IDX_watch_parties_playlistId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_parties_playlistId" ON public.watch_parties USING btree ("playlistId");


--
-- Name: IDX_watch_parties_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_parties_status" ON public.watch_parties USING btree (status);


--
-- Name: IDX_watch_party_invitees_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_party_invitees_user" ON public.watch_party_invitees USING btree ("userId");


--
-- Name: IDX_watch_party_items_addedBy; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_party_items_addedBy" ON public.watch_party_items USING btree ("addedBy");


--
-- Name: IDX_watch_party_items_itemId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_party_items_itemId" ON public.watch_party_items USING btree ("itemId");


--
-- Name: IDX_watch_party_items_mediaFileId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_party_items_mediaFileId" ON public.watch_party_items USING btree ("mediaFileId");


--
-- Name: IDX_watch_party_messages_userId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_party_messages_userId" ON public.watch_party_messages USING btree ("userId");


--
-- Name: IDX_watch_party_proposals_itemId; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_party_proposals_itemId" ON public.watch_party_proposals USING btree ("itemId");


--
-- Name: IDX_watch_party_proposals_proposedBy; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_party_proposals_proposedBy" ON public.watch_party_proposals USING btree ("proposedBy");


--
-- Name: IDX_watch_party_votes_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_watch_party_votes_user" ON public.watch_party_votes USING btree ("userId");


--
-- Name: IDX_works_composer; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_works_composer" ON public.works USING btree ("composerPersonId");


--
-- Name: IDX_works_parent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_works_parent" ON public.works USING btree ("parentWorkId");


--
-- Name: IDX_works_search_vector; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX "IDX_works_search_vector" ON public.works USING gin ("searchVector");


--
-- Name: UQ_acquisition_queue_open_ref; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_acquisition_queue_open_ref" ON public.acquisition_queue USING btree ("pluginId", ref) WHERE ("finishedAt" IS NULL);


--
-- Name: UQ_cleanup_candidates_scope; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_cleanup_candidates_scope" ON public.cleanup_candidates USING btree ("mediaId", "groupId", "itemId") NULLS NOT DISTINCT;


--
-- Name: UQ_cleanup_exclusions_scope; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_cleanup_exclusions_scope" ON public.cleanup_exclusions USING btree ("mediaId", "groupId", "itemId") NULLS NOT DISTINCT;


--
-- Name: UQ_derived_audio_file_kind; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_derived_audio_file_kind" ON public.derived_audio USING btree ("mediaFileId", kind);


--
-- Name: UQ_device_tokens_abs_login; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_device_tokens_abs_login" ON public.device_tokens USING btree ("userId") WHERE ((kind = 'abs'::public.device_token_kind) AND (secret IS NOT NULL));


--
-- Name: UQ_item_markers_item_kind; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_item_markers_item_kind" ON public.item_markers USING btree ("itemId", kind) WHERE (kind <> 'chapter'::text);


--
-- Name: UQ_jobs_active_file; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_jobs_active_file" ON public.jobs USING btree ("mediaFileId") WHERE (("mediaFileId" IS NOT NULL) AND (state = ANY (ARRAY['queued'::text, 'leased'::text, 'staged'::text, 'committing'::text])));


--
-- Name: UQ_likes_group; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_likes_group" ON public.likes USING btree ("userId", "groupId") WHERE ("groupId" IS NOT NULL);


--
-- Name: UQ_likes_item; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_likes_item" ON public.likes USING btree ("userId", "itemId") WHERE ("itemId" IS NOT NULL);


--
-- Name: UQ_likes_media; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_likes_media" ON public.likes USING btree ("userId", "mediaId") WHERE (("groupId" IS NULL) AND ("itemId" IS NULL));


--
-- Name: UQ_livetv_group_access_user_group; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_livetv_group_access_user_group" ON public.livetv_group_access USING btree ("userId", "groupName");


--
-- Name: UQ_livetv_guide_channel_source_id; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_livetv_guide_channel_source_id" ON public.livetv_guide_channels USING btree ("guideSourceId", "channelId");


--
-- Name: UQ_livetv_pref_user_channel; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_livetv_pref_user_channel" ON public.livetv_user_channel_prefs USING btree ("userId", "channelId");


--
-- Name: UQ_livetv_stream_source_external; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_livetv_stream_source_external" ON public.livetv_channel_streams USING btree ("sourceId", "externalId");


--
-- Name: UQ_lyrics_item_layer; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_lyrics_item_layer" ON public.lyrics USING btree ("itemId", kind, lang, source);


--
-- Name: UQ_lyrics_preferred; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_lyrics_preferred" ON public.lyrics USING btree ("itemId", kind, lang) WHERE preferred;


--
-- Name: UQ_media_external_ids_anchor; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_media_external_ids_anchor" ON public.media_external_ids USING btree (kind, provider, value) WHERE (provider = ANY (ARRAY['tmdb'::text, 'openlibrary'::text, 'musicbrainz'::text]));


--
-- Name: UQ_media_file_scans_media_file; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_media_file_scans_media_file" ON public.media_file_scans USING btree ("mediaFileId");


--
-- Name: UQ_notification_connections_fliks_relay; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_notification_connections_fliks_relay" ON public.notification_connections USING btree (type) WHERE ((type)::text = 'fliks-relay'::text);


--
-- Name: UQ_pairing_requests_pending_code; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_pairing_requests_pending_code" ON public.pairing_requests USING btree (code) WHERE ((status)::text = 'pending'::text);


--
-- Name: UQ_playlists_plugin_owner_name; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_playlists_plugin_owner_name" ON public.playlists USING btree ("ownerId", "pluginId", name) WHERE ("pluginId" IS NOT NULL);


--
-- Name: UQ_recommendation_dismissals_user_media; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX "UQ_recommendation_dismissals_user_media" ON public.recommendation_dismissals USING btree ("userId", "mediaId");


--
-- Name: idx_media_search_vector; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_media_search_vector ON public.media USING gin ("searchVector");


--
-- Name: idx_persons_search_vector; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_persons_search_vector ON public.persons USING gin ("searchVector");


--
-- Name: item_groups item_groups_sync_delete; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER item_groups_sync_delete AFTER DELETE ON public.item_groups REFERENCING OLD TABLE AS old_rows FOR EACH STATEMENT EXECUTE FUNCTION public.item_groups_sync_delete();


--
-- Name: item_groups item_groups_sync_insert; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER item_groups_sync_insert AFTER INSERT ON public.item_groups REFERENCING NEW TABLE AS new_rows FOR EACH STATEMENT EXECUTE FUNCTION public.item_groups_sync_insert();


--
-- Name: item_groups item_groups_sync_update; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER item_groups_sync_update AFTER UPDATE ON public.item_groups REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows FOR EACH STATEMENT EXECUTE FUNCTION public.item_groups_sync_update();


--
-- Name: item_parts item_parts_chapters; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER item_parts_chapters AFTER INSERT ON public.item_parts FOR EACH ROW EXECUTE FUNCTION public.item_parts_chapters();


--
-- Name: item_parts item_version_aliases_drop; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER item_version_aliases_drop AFTER DELETE ON public.item_parts FOR EACH ROW EXECUTE FUNCTION public.item_version_aliases_drop();


--
-- Name: media_files media_files_cancel_jobs_delete; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER media_files_cancel_jobs_delete BEFORE DELETE ON public.media_files FOR EACH ROW EXECUTE FUNCTION public.cancel_jobs_of_media_file();


--
-- Name: media_files media_files_cancel_jobs_move; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER media_files_cancel_jobs_move BEFORE UPDATE OF "folderId", "relativePath" ON public.media_files FOR EACH ROW WHEN (((old."folderId" IS DISTINCT FROM new."folderId") OR ((old."relativePath")::text IS DISTINCT FROM (new."relativePath")::text))) EXECUTE FUNCTION public.cancel_jobs_of_media_file();


--
-- Name: media_files media_files_chapters; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER media_files_chapters AFTER UPDATE OF "streamInfo" ON public.media_files FOR EACH ROW WHEN (((old."streamInfo" -> 'chapters'::text) IS DISTINCT FROM (new."streamInfo" -> 'chapters'::text))) EXECUTE FUNCTION public.media_files_chapters();


--
-- Name: media_files media_files_last_added; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER media_files_last_added AFTER INSERT OR DELETE ON public.media_files FOR EACH ROW EXECUTE FUNCTION public.media_files_last_added();


--
-- Name: media_files media_files_last_added_update; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER media_files_last_added_update AFTER UPDATE OF "mediaId", "createdAt" ON public.media_files FOR EACH ROW WHEN (((old."mediaId" IS DISTINCT FROM new."mediaId") OR (old."createdAt" IS DISTINCT FROM new."createdAt"))) EXECUTE FUNCTION public.media_files_last_added();


--
-- Name: media media_search_vector; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER media_search_vector BEFORE INSERT OR UPDATE OF title, "originalTitle", "alternativeTitles", overview ON public.media FOR EACH ROW EXECUTE FUNCTION public.media_search_vector_update();


--
-- Name: persons persons_search_vector; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER persons_search_vector BEFORE INSERT OR UPDATE OF name, "sortName" ON public.persons FOR EACH ROW EXECUTE FUNCTION public.persons_search_vector_update();


--
-- Name: playback_states playback_states_version; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER playback_states_version BEFORE INSERT OR UPDATE OF "mediaFileId" ON public.playback_states FOR EACH ROW EXECUTE FUNCTION public.playback_states_version();


--
-- Name: media series_monitored_insert; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER series_monitored_insert BEFORE INSERT ON public.media FOR EACH ROW WHEN ((new.type = 'series'::text)) EXECUTE FUNCTION public.media_series_monitored();


--
-- Name: media series_monitored_update; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER series_monitored_update BEFORE UPDATE ON public.media FOR EACH ROW WHEN ((new.type = 'series'::text)) EXECUTE FUNCTION public.media_series_monitored();


--
-- Name: acquisition_queue set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.acquisition_queue FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: album_details set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.album_details FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: annotations set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.annotations FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: app_settings set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.app_settings FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: auto_approval_rules set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.auto_approval_rules FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: book_details set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.book_details FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: book_merges set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.book_merges FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: book_sends set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.book_sends FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: cleanup_rules set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.cleanup_rules FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: collections set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.collections FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: comic_details set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.comic_details FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: commands set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.commands FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: content_recommendations set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.content_recommendations FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: custom_formats set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.custom_formats FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: derived_audio set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.derived_audio FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: editions set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.editions FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: email_devices set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.email_devices FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: item_credits set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.item_credits FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: item_groups set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.item_groups FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: item_markers set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.item_markers FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: items set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.items FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: language_profiles set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.language_profiles FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: libraries set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.libraries FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: library_folders set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.library_folders FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: library_user_access set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.library_user_access FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: likes set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.likes FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: livetv_channel_streams set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.livetv_channel_streams FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: livetv_channels set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.livetv_channels FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: livetv_group_access set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.livetv_group_access FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: livetv_guide_channels set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.livetv_guide_channels FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: livetv_guide_sources set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.livetv_guide_sources FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: livetv_programs set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.livetv_programs FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: livetv_sources set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.livetv_sources FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: livetv_user_channel_prefs set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.livetv_user_channel_prefs FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: lyrics set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.lyrics FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: media set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.media FOR EACH ROW EXECUTE FUNCTION public.media_set_updated_at();


--
-- Name: media_credits set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.media_credits FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: media_file_hashes set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.media_file_hashes FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: media_file_scans set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.media_file_scans FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: media_files set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.media_files FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: media_issue_comments set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.media_issue_comments FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: media_issues set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.media_issues FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: media_servers set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.media_servers FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: movie_details set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.movie_details FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: notification_connections set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.notification_connections FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: pairing_requests set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.pairing_requests FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: person_follows set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.person_follows FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: persons set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.persons FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: playback_states set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.playback_states FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: playlist_items set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.playlist_items FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: playlist_saves set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.playlist_saves FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: playlist_shares set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.playlist_shares FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: playlists set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.playlists FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: plugin_packages set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.plugin_packages FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: plugin_registrations set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.plugin_registrations FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: plugin_sources set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.plugin_sources FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: podcast_details set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.podcast_details FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: provider_namespaces set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.provider_namespaces FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: push_subscriptions set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.push_subscriptions FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: quality_definitions set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.quality_definitions FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: quality_profiles set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.quality_profiles FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: recommendation_dismissals set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.recommendation_dismissals FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: refresh_tokens set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.refresh_tokens FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: remote_control_grants set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.remote_control_grants FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: request_comments set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.request_comments FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: requests set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.requests FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: roles set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.roles FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: series_details set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.series_details FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: series_watches set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.series_watches FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: subtitle_blacklist set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.subtitle_blacklist FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: subtitle_files set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.subtitle_files FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: subtitle_providers set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.subtitle_providers FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: translation_providers set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.translation_providers FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: user_follows set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.user_follows FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: users set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.users FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: wants set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.wants FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: works set_updated_at; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER set_updated_at BEFORE UPDATE ON public.works FOR EACH ROW EXECUTE FUNCTION public.set_updated_at();


--
-- Name: persons sort_creator; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER sort_creator AFTER UPDATE OF name, "sortName" ON public.persons FOR EACH ROW WHEN ((((old.name)::text IS DISTINCT FROM (new.name)::text) OR (old."sortName" IS DISTINCT FROM new."sortName"))) EXECUTE FUNCTION public.persons_sort_creator();


--
-- Name: media_credits sort_creator_delete; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER sort_creator_delete AFTER DELETE ON public.media_credits FOR EACH ROW WHEN ((old.role = 'author'::text)) EXECUTE FUNCTION public.media_credits_sort_creator();


--
-- Name: media_credits sort_creator_insert; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER sort_creator_insert AFTER INSERT ON public.media_credits FOR EACH ROW WHEN ((new.role = 'author'::text)) EXECUTE FUNCTION public.media_credits_sort_creator();


--
-- Name: media_credits sort_creator_update; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER sort_creator_update AFTER UPDATE ON public.media_credits FOR EACH ROW WHEN (((old.role = 'author'::text) OR (new.role = 'author'::text))) EXECUTE FUNCTION public.media_credits_sort_creator();


--
-- Name: track_details track_details_search_text; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER track_details_search_text BEFORE INSERT OR UPDATE OF "itemId", "mediaId", label ON public.track_details FOR EACH ROW EXECUTE FUNCTION public.track_details_search_text();


--
-- Name: items track_search_text; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER track_search_text AFTER UPDATE OF title, "mediaId" ON public.items FOR EACH ROW WHEN ((((old.title)::text IS DISTINCT FROM (new.title)::text) OR (old."mediaId" IS DISTINCT FROM new."mediaId"))) EXECUTE FUNCTION public.items_track_search_text();


--
-- Name: media track_search_text; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER track_search_text AFTER UPDATE OF title ON public.media FOR EACH ROW WHEN (((old.title)::text IS DISTINCT FROM (new.title)::text)) EXECUTE FUNCTION public.track_search_text_refresh();


--
-- Name: persons track_search_text; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER track_search_text AFTER UPDATE OF name ON public.persons FOR EACH ROW WHEN (((old.name)::text IS DISTINCT FROM (new.name)::text)) EXECUTE FUNCTION public.persons_track_search_text();


--
-- Name: media_credits track_search_text_delete; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER track_search_text_delete AFTER DELETE ON public.media_credits FOR EACH ROW WHEN ((old.role = 'artist'::text)) EXECUTE FUNCTION public.track_search_text_refresh();


--
-- Name: media_credits track_search_text_insert; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER track_search_text_insert AFTER INSERT ON public.media_credits FOR EACH ROW WHEN ((new.role = 'artist'::text)) EXECUTE FUNCTION public.track_search_text_refresh();


--
-- Name: media_credits track_search_text_update; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER track_search_text_update AFTER UPDATE ON public.media_credits FOR EACH ROW WHEN (((old.role = 'artist'::text) OR (new.role = 'artist'::text))) EXECUTE FUNCTION public.track_search_text_refresh();


--
-- Name: works works_search_vector; Type: TRIGGER; Schema: public; Owner: -
--

CREATE TRIGGER works_search_vector BEFORE INSERT OR UPDATE OF title ON public.works FOR EACH ROW EXECUTE FUNCTION public.works_search_vector_update();


--
-- Name: livetv_user_channel_prefs FK_060071713679f7fee42720c6753; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_user_channel_prefs
    ADD CONSTRAINT "FK_060071713679f7fee42720c6753" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: subtitle_provider_stats FK_0bd2f50e4e0a883545fde657094; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_provider_stats
    ADD CONSTRAINT "FK_0bd2f50e4e0a883545fde657094" FOREIGN KEY ("providerId") REFERENCES public.subtitle_providers(id) ON DELETE CASCADE;


--
-- Name: playlist_items FK_0f9dbadfd3458af1e6bc49c93e3; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_items
    ADD CONSTRAINT "FK_0f9dbadfd3458af1e6bc49c93e3" FOREIGN KEY ("addedById") REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: libraries FK_1127dccf41a2959b675a0aa8891; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.libraries
    ADD CONSTRAINT "FK_1127dccf41a2959b675a0aa8891" FOREIGN KEY ("defaultQualityProfileId") REFERENCES public.quality_profiles(id) ON DELETE SET NULL;


--
-- Name: playlist_items FK_1a5c30e99b5283b5653ee29b6b5; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_items
    ADD CONSTRAINT "FK_1a5c30e99b5283b5653ee29b6b5" FOREIGN KEY ("playlistId") REFERENCES public.playlists(id) ON DELETE CASCADE;


--
-- Name: subtitle_files FK_295bae34d5648dd18b16747db4a; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_files
    ADD CONSTRAINT "FK_295bae34d5648dd18b16747db4a" FOREIGN KEY ("translationProviderId") REFERENCES public.translation_providers(id) ON DELETE SET NULL;


--
-- Name: content_recommendations FK_2e975a73e827bc421da61575b7a; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.content_recommendations
    ADD CONSTRAINT "FK_2e975a73e827bc421da61575b7a" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: library_user_access FK_32958f30dee035e832a2234763d; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.library_user_access
    ADD CONSTRAINT "FK_32958f30dee035e832a2234763d" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: users FK_368e146b785b574f42ae9e53d5e; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT "FK_368e146b785b574f42ae9e53d5e" FOREIGN KEY ("roleId") REFERENCES public.roles(id) ON DELETE SET NULL;


--
-- Name: subtitle_files FK_38e603e48e77e016bc9cc88cafd; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_files
    ADD CONSTRAINT "FK_38e603e48e77e016bc9cc88cafd" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: requests FK_4340ea3e8eb488c8cb4edbcc468; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.requests
    ADD CONSTRAINT "FK_4340ea3e8eb488c8cb4edbcc468" FOREIGN KEY ("qualityProfileId") REFERENCES public.quality_profiles(id) ON DELETE SET NULL;


--
-- Name: livetv_channel_streams FK_59af5c2b4a5f3029361bda58aff; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_channel_streams
    ADD CONSTRAINT "FK_59af5c2b4a5f3029361bda58aff" FOREIGN KEY ("channelId") REFERENCES public.livetv_channels(id) ON DELETE CASCADE;


--
-- Name: playlist_shares FK_5d4f9a22dd268ce08eb2319d0c8; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_shares
    ADD CONSTRAINT "FK_5d4f9a22dd268ce08eb2319d0c8" FOREIGN KEY ("playlistId") REFERENCES public.playlists(id) ON DELETE CASCADE;


--
-- Name: item_groups FK_5e53591a9fd2dbb7f297863ecc6; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_groups
    ADD CONSTRAINT "FK_5e53591a9fd2dbb7f297863ecc6" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: refresh_tokens FK_610102b60fea1455310ccd299de; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_tokens
    ADD CONSTRAINT "FK_610102b60fea1455310ccd299de" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: playlist_shares FK_62c91d23418a7ae8115f07f64d9; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_shares
    ADD CONSTRAINT "FK_62c91d23418a7ae8115f07f64d9" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_follows FK_6300484b604263eaae8a6aab88d; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_follows
    ADD CONSTRAINT "FK_6300484b604263eaae8a6aab88d" FOREIGN KEY ("followerId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: role_default_libraries FK_642c4b48b2c022d0baae6cc1226; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.role_default_libraries
    ADD CONSTRAINT "FK_642c4b48b2c022d0baae6cc1226" FOREIGN KEY ("roleId") REFERENCES public.roles(id) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: library_user_access FK_644d5c1672d256a02073eec76d6; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.library_user_access
    ADD CONSTRAINT "FK_644d5c1672d256a02073eec76d6" FOREIGN KEY ("libraryId") REFERENCES public.libraries(id) ON DELETE CASCADE;


--
-- Name: likes FK_65ef9a90fa855c14dd0cd896c8b; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes
    ADD CONSTRAINT "FK_65ef9a90fa855c14dd0cd896c8b" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: libraries FK_68b96c817fab521697d7a087685; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.libraries
    ADD CONSTRAINT "FK_68b96c817fab521697d7a087685" FOREIGN KEY ("defaultLanguageProfileId") REFERENCES public.language_profiles(id) ON DELETE SET NULL;


--
-- Name: requests FK_6ac8127d11e259d8feb3a1c77c4; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.requests
    ADD CONSTRAINT "FK_6ac8127d11e259d8feb3a1c77c4" FOREIGN KEY ("languageProfileId") REFERENCES public.language_profiles(id) ON DELETE SET NULL;


--
-- Name: media FK_724fe2622945e05c195981e5093; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media
    ADD CONSTRAINT "FK_724fe2622945e05c195981e5093" FOREIGN KEY ("addedById") REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: livetv_channel_streams FK_7c1c468ee5ade7295749ab9e1e9; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_channel_streams
    ADD CONSTRAINT "FK_7c1c468ee5ade7295749ab9e1e9" FOREIGN KEY ("sourceId") REFERENCES public.livetv_sources(id) ON DELETE CASCADE;


--
-- Name: user_follows FK_7c6c27f12c4e972eab4b3aaccbf; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_follows
    ADD CONSTRAINT "FK_7c6c27f12c4e972eab4b3aaccbf" FOREIGN KEY ("followingId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: role_default_libraries FK_7f3a35a769725163823e1162a98; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.role_default_libraries
    ADD CONSTRAINT "FK_7f3a35a769725163823e1162a98" FOREIGN KEY ("libraryId") REFERENCES public.libraries(id) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: request_comments FK_83f2ec25950f32fb4930d0b733f; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.request_comments
    ADD CONSTRAINT "FK_83f2ec25950f32fb4930d0b733f" FOREIGN KEY ("requestId") REFERENCES public.requests(id) ON DELETE CASCADE;


--
-- Name: requests FK_93dd6ea962d8a48df3f7448bdd5; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.requests
    ADD CONSTRAINT "FK_93dd6ea962d8a48df3f7448bdd5" FOREIGN KEY ("approvedById") REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: playlist_saves FK_957d1f3537c85497076254ac1e8; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_saves
    ADD CONSTRAINT "FK_957d1f3537c85497076254ac1e8" FOREIGN KEY ("playlistId") REFERENCES public.playlists(id) ON DELETE CASCADE;


--
-- Name: livetv_guide_channels FK_9919469c4f149762ee9c3265564; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_guide_channels
    ADD CONSTRAINT "FK_9919469c4f149762ee9c3265564" FOREIGN KEY ("guideSourceId") REFERENCES public.livetv_guide_sources(id) ON DELETE CASCADE;


--
-- Name: content_recommendations FK_a28f439c529ee2c6540d329e544; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.content_recommendations
    ADD CONSTRAINT "FK_a28f439c529ee2c6540d329e544" FOREIGN KEY ("senderId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: playlists FK_aa5d498a2f045be2fb71ef98d45; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlists
    ADD CONSTRAINT "FK_aa5d498a2f045be2fb71ef98d45" FOREIGN KEY ("ownerId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: media_file_scans FK_af6e69aca953537e68d29c82d0c; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_file_scans
    ADD CONSTRAINT "FK_af6e69aca953537e68d29c82d0c" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE CASCADE;


--
-- Name: album_details FK_album_details_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.album_details
    ADD CONSTRAINT "FK_album_details_media" FOREIGN KEY ("mediaId", kind) REFERENCES public.media(id, type) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: playback_states FK_badc34ed0e95631af673a5d981d; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_states
    ADD CONSTRAINT "FK_badc34ed0e95631af673a5d981d" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: requests FK_be846ad4b43f40acc7034ef7f40; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.requests
    ADD CONSTRAINT "FK_be846ad4b43f40acc7034ef7f40" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: media FK_bf4a42ddf842b0536fcd81b4f2b; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media
    ADD CONSTRAINT "FK_bf4a42ddf842b0536fcd81b4f2b" FOREIGN KEY ("libraryId") REFERENCES public.libraries(id) ON DELETE RESTRICT;


--
-- Name: book_details FK_book_details_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_details
    ADD CONSTRAINT "FK_book_details_media" FOREIGN KEY ("mediaId", kind) REFERENCES public.media(id, type) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: book_merges FK_book_merges_folder; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_merges
    ADD CONSTRAINT "FK_book_merges_folder" FOREIGN KEY ("folderId") REFERENCES public.library_folders(id) ON DELETE CASCADE;


--
-- Name: request_comments FK_c03e315afb98705e644633d80b7; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.request_comments
    ADD CONSTRAINT "FK_c03e315afb98705e644633d80b7" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: requests FK_c6cb47d29a66465e0489a770be8; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.requests
    ADD CONSTRAINT "FK_c6cb47d29a66465e0489a770be8" FOREIGN KEY ("libraryId") REFERENCES public.libraries(id) ON DELETE SET NULL;


--
-- Name: livetv_group_access FK_c8018529d697ca2f8b6db09a809; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_group_access
    ADD CONSTRAINT "FK_c8018529d697ca2f8b6db09a809" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: likes FK_cfd8e81fac09d7339a32e57d904; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes
    ADD CONSTRAINT "FK_cfd8e81fac09d7339a32e57d904" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: cleanup_candidates FK_cleanup_candidates_group; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_candidates
    ADD CONSTRAINT "FK_cleanup_candidates_group" FOREIGN KEY ("groupId") REFERENCES public.item_groups(id) ON DELETE CASCADE;


--
-- Name: cleanup_candidates FK_cleanup_candidates_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_candidates
    ADD CONSTRAINT "FK_cleanup_candidates_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: cleanup_exclusions FK_cleanup_exclusions_group; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_exclusions
    ADD CONSTRAINT "FK_cleanup_exclusions_group" FOREIGN KEY ("groupId") REFERENCES public.item_groups(id) ON DELETE CASCADE;


--
-- Name: cleanup_exclusions FK_cleanup_exclusions_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_exclusions
    ADD CONSTRAINT "FK_cleanup_exclusions_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: collection_entries FK_collection_entries_collections; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_entries
    ADD CONSTRAINT "FK_collection_entries_collections" FOREIGN KEY ("collectionId") REFERENCES public.collections(id) ON DELETE CASCADE;


--
-- Name: collection_entries FK_collection_entries_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_entries
    ADD CONSTRAINT "FK_collection_entries_item" FOREIGN KEY ("itemId", "mediaId") REFERENCES public.items(id, "mediaId") ON DELETE CASCADE;


--
-- Name: collection_entries FK_collection_entries_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_entries
    ADD CONSTRAINT "FK_collection_entries_media" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: collection_external_ids FK_collection_external_ids_collections; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.collection_external_ids
    ADD CONSTRAINT "FK_collection_external_ids_collections" FOREIGN KEY ("collectionId") REFERENCES public.collections(id) ON DELETE CASCADE;


--
-- Name: comic_details FK_comic_details_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.comic_details
    ADD CONSTRAINT "FK_comic_details_media" FOREIGN KEY ("mediaId", kind) REFERENCES public.media(id, type) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: comic_issues FK_comic_issues_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.comic_issues
    ADD CONSTRAINT "FK_comic_issues_item" FOREIGN KEY ("itemId", "mediaId") REFERENCES public.items(id, "mediaId") ON DELETE CASCADE;


--
-- Name: content_recommendations FK_content_recommendations_group; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.content_recommendations
    ADD CONSTRAINT "FK_content_recommendations_group" FOREIGN KEY ("groupId") REFERENCES public.item_groups(id) ON DELETE CASCADE;


--
-- Name: content_recommendations FK_content_recommendations_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.content_recommendations
    ADD CONSTRAINT "FK_content_recommendations_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: requests FK_d9b24c2cc987bf39be9bd481fc5; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.requests
    ADD CONSTRAINT "FK_d9b24c2cc987bf39be9bd481fc5" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE SET NULL;


--
-- Name: media_files FK_d9ebcae21d44cc576a4f569486d; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_files
    ADD CONSTRAINT "FK_d9ebcae21d44cc576a4f569486d" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: derived_audio FK_derived_audio_media_file; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.derived_audio
    ADD CONSTRAINT "FK_derived_audio_media_file" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE CASCADE;


--
-- Name: subtitle_blacklist FK_e0508dc1dd297c4cc01044f228c; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_blacklist
    ADD CONSTRAINT "FK_e0508dc1dd297c4cc01044f228c" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE SET NULL;


--
-- Name: livetv_programs FK_e286f77ce01c33b14526a8090d7; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_programs
    ADD CONSTRAINT "FK_e286f77ce01c33b14526a8090d7" FOREIGN KEY ("guideSourceId") REFERENCES public.livetv_guide_sources(id) ON DELETE CASCADE;


--
-- Name: livetv_guide_sources FK_e84c176ef1ef24a8c523d86bc95; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_guide_sources
    ADD CONSTRAINT "FK_e84c176ef1ef24a8c523d86bc95" FOREIGN KEY ("sourceId") REFERENCES public.livetv_sources(id) ON DELETE CASCADE;


--
-- Name: edition_external_ids FK_edition_external_ids_edition; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.edition_external_ids
    ADD CONSTRAINT "FK_edition_external_ids_edition" FOREIGN KEY ("editionId", "mediaId") REFERENCES public.editions(id, "mediaId") ON DELETE CASCADE;


--
-- Name: edition_field_sources FK_edition_field_sources_edition; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.edition_field_sources
    ADD CONSTRAINT "FK_edition_field_sources_edition" FOREIGN KEY ("editionId") REFERENCES public.editions(id) ON DELETE CASCADE;


--
-- Name: editions FK_editions_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.editions
    ADD CONSTRAINT "FK_editions_media" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: content_recommendations FK_ee17496f10af9bad93ad1b94f2d; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.content_recommendations
    ADD CONSTRAINT "FK_ee17496f10af9bad93ad1b94f2d" FOREIGN KEY ("recipientId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: livetv_user_channel_prefs FK_f4cc72c18df00113d4e17fa598c; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.livetv_user_channel_prefs
    ADD CONSTRAINT "FK_f4cc72c18df00113d4e17fa598c" FOREIGN KEY ("channelId") REFERENCES public.livetv_channels(id) ON DELETE CASCADE;


--
-- Name: subtitle_files FK_fad8b97f2b3863e76aae917e94d; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_files
    ADD CONSTRAINT "FK_fad8b97f2b3863e76aae917e94d" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE CASCADE;


--
-- Name: media FK_fb0eb80298f112ac0bfb103da0e; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media
    ADD CONSTRAINT "FK_fb0eb80298f112ac0bfb103da0e" FOREIGN KEY ("languageProfileId") REFERENCES public.language_profiles(id) ON DELETE SET NULL;


--
-- Name: playlist_saves FK_fe0902ebcd7a31e03080d4bf4af; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_saves
    ADD CONSTRAINT "FK_fe0902ebcd7a31e03080d4bf4af" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: item_credits FK_item_credits_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_credits
    ADD CONSTRAINT "FK_item_credits_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: item_credits FK_item_credits_person; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_credits
    ADD CONSTRAINT "FK_item_credits_person" FOREIGN KEY ("personId") REFERENCES public.persons(id) ON DELETE CASCADE;


--
-- Name: item_markers FK_item_markers_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_markers
    ADD CONSTRAINT "FK_item_markers_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: item_markers FK_item_markers_part; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_markers
    ADD CONSTRAINT "FK_item_markers_part" FOREIGN KEY ("itemId", "mediaFileId") REFERENCES public.item_parts("itemId", "mediaFileId") ON DELETE CASCADE;


--
-- Name: item_parts FK_item_parts_file; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_parts
    ADD CONSTRAINT "FK_item_parts_file" FOREIGN KEY ("mediaFileId", "mediaId") REFERENCES public.media_files(id, "mediaId") ON DELETE CASCADE;


--
-- Name: item_parts FK_item_parts_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_parts
    ADD CONSTRAINT "FK_item_parts_item" FOREIGN KEY ("itemId", "mediaId") REFERENCES public.items(id, "mediaId") ON DELETE CASCADE;


--
-- Name: item_works FK_item_works_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_works
    ADD CONSTRAINT "FK_item_works_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: item_works FK_item_works_work; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_works
    ADD CONSTRAINT "FK_item_works_work" FOREIGN KEY ("workId") REFERENCES public.works(id) ON DELETE CASCADE;


--
-- Name: items FK_items_edition; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.items
    ADD CONSTRAINT "FK_items_edition" FOREIGN KEY ("editionId", "mediaId") REFERENCES public.editions(id, "mediaId") ON DELETE CASCADE;


--
-- Name: items FK_items_group; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.items
    ADD CONSTRAINT "FK_items_group" FOREIGN KEY ("groupId", "mediaId") REFERENCES public.item_groups(id, "mediaId") ON DELETE CASCADE;


--
-- Name: library_folders FK_library_folders_library; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.library_folders
    ADD CONSTRAINT "FK_library_folders_library" FOREIGN KEY ("libraryId") REFERENCES public.libraries(id) ON DELETE CASCADE;


--
-- Name: likes FK_likes_group; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes
    ADD CONSTRAINT "FK_likes_group" FOREIGN KEY ("groupId") REFERENCES public.item_groups(id) ON DELETE CASCADE;


--
-- Name: likes FK_likes_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.likes
    ADD CONSTRAINT "FK_likes_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: lyrics FK_lyrics_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lyrics
    ADD CONSTRAINT "FK_lyrics_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: lyrics_lookups FK_lyrics_lookups_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lyrics_lookups
    ADD CONSTRAINT "FK_lyrics_lookups_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: lyrics FK_lyrics_media_file; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.lyrics
    ADD CONSTRAINT "FK_lyrics_media_file" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE SET NULL;


--
-- Name: media_credits FK_media_credits_edition; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_credits
    ADD CONSTRAINT "FK_media_credits_edition" FOREIGN KEY ("editionId", "mediaId") REFERENCES public.editions(id, "mediaId") ON DELETE CASCADE;


--
-- Name: media_credits FK_media_credits_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_credits
    ADD CONSTRAINT "FK_media_credits_media" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: media_credits FK_media_credits_person; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_credits
    ADD CONSTRAINT "FK_media_credits_person" FOREIGN KEY ("personId") REFERENCES public.persons(id) ON DELETE CASCADE;


--
-- Name: media_external_id_aliases FK_media_external_id_aliases_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_external_id_aliases
    ADD CONSTRAINT "FK_media_external_id_aliases_media" FOREIGN KEY ("mediaId", kind) REFERENCES public.media(id, type) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: media_external_ids FK_media_external_ids_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_external_ids
    ADD CONSTRAINT "FK_media_external_ids_media" FOREIGN KEY ("mediaId", kind) REFERENCES public.media(id, type) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: media_field_sources FK_media_field_sources_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_field_sources
    ADD CONSTRAINT "FK_media_field_sources_media" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: media_file_hashes FK_media_file_hashes_file; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_file_hashes
    ADD CONSTRAINT "FK_media_file_hashes_file" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE CASCADE;


--
-- Name: media_files FK_media_files_folder; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_files
    ADD CONSTRAINT "FK_media_files_folder" FOREIGN KEY ("folderId") REFERENCES public.library_folders(id) ON DELETE RESTRICT;


--
-- Name: media_release_dates FK_media_release_dates_edition; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_release_dates
    ADD CONSTRAINT "FK_media_release_dates_edition" FOREIGN KEY ("editionId", "mediaId") REFERENCES public.editions(id, "mediaId") ON DELETE CASCADE;


--
-- Name: media_release_dates FK_media_release_dates_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_release_dates
    ADD CONSTRAINT "FK_media_release_dates_media" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: movie_details FK_movie_details_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.movie_details
    ADD CONSTRAINT "FK_movie_details_media" FOREIGN KEY ("mediaId", kind) REFERENCES public.media(id, type) ON DELETE CASCADE;


--
-- Name: pairing_requests FK_pairing_requests_approved_by; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.pairing_requests
    ADD CONSTRAINT "FK_pairing_requests_approved_by" FOREIGN KEY ("approvedByUserId") REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: pairing_requests FK_pairing_requests_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.pairing_requests
    ADD CONSTRAINT "FK_pairing_requests_user" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: person_external_id_aliases FK_person_external_id_aliases_person; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.person_external_id_aliases
    ADD CONSTRAINT "FK_person_external_id_aliases_person" FOREIGN KEY ("personId") REFERENCES public.persons(id) ON DELETE CASCADE;


--
-- Name: person_external_ids FK_person_external_ids_person; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.person_external_ids
    ADD CONSTRAINT "FK_person_external_ids_person" FOREIGN KEY ("personId") REFERENCES public.persons(id) ON DELETE CASCADE;


--
-- Name: playback_history FK_playback_history_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_history
    ADD CONSTRAINT "FK_playback_history_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: playback_qoe_events FK_playback_qoe_events_session; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_qoe_events
    ADD CONSTRAINT "FK_playback_qoe_events_session" FOREIGN KEY ("sessionId") REFERENCES public.playback_qoe_sessions("sessionId") ON DELETE CASCADE;


--
-- Name: playback_states FK_playback_states_file; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_states
    ADD CONSTRAINT "FK_playback_states_file" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE SET NULL;


--
-- Name: playback_states FK_playback_states_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_states
    ADD CONSTRAINT "FK_playback_states_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: playlist_items FK_playlist_items_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playlist_items
    ADD CONSTRAINT "FK_playlist_items_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: podcast_details FK_podcast_details_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.podcast_details
    ADD CONSTRAINT "FK_podcast_details_media" FOREIGN KEY ("mediaId", kind) REFERENCES public.media(id, type) ON UPDATE CASCADE ON DELETE CASCADE;


--
-- Name: podcast_episodes FK_podcast_episodes_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.podcast_episodes
    ADD CONSTRAINT "FK_podcast_episodes_item" FOREIGN KEY ("itemId", "mediaId") REFERENCES public.items(id, "mediaId") ON DELETE CASCADE;


--
-- Name: recommendation_dismissals FK_recommendation_dismissals_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.recommendation_dismissals
    ADD CONSTRAINT "FK_recommendation_dismissals_media" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: recommendation_dismissals FK_recommendation_dismissals_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.recommendation_dismissals
    ADD CONSTRAINT "FK_recommendation_dismissals_user" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: refresh_tokens FK_refresh_tokens_session; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.refresh_tokens
    ADD CONSTRAINT "FK_refresh_tokens_session" FOREIGN KEY ("sessionId") REFERENCES public.sessions(id) ON DELETE CASCADE;


--
-- Name: remote_control_grants FK_remote_control_grants_grantee; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.remote_control_grants
    ADD CONSTRAINT "FK_remote_control_grants_grantee" FOREIGN KEY ("granteeUserId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: remote_control_grants FK_remote_control_grants_owner; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.remote_control_grants
    ADD CONSTRAINT "FK_remote_control_grants_owner" FOREIGN KEY ("ownerUserId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: requests FK_requests_folder; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.requests
    ADD CONSTRAINT "FK_requests_folder" FOREIGN KEY ("folderId") REFERENCES public.library_folders(id) ON DELETE SET NULL;


--
-- Name: series_details FK_series_details_media; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.series_details
    ADD CONSTRAINT "FK_series_details_media" FOREIGN KEY ("mediaId", kind) REFERENCES public.media(id, type) ON DELETE CASCADE;


--
-- Name: subtitle_files FK_subtitle_files_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.subtitle_files
    ADD CONSTRAINT "FK_subtitle_files_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE SET NULL;


--
-- Name: track_details FK_track_details_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.track_details
    ADD CONSTRAINT "FK_track_details_item" FOREIGN KEY ("itemId", "mediaId") REFERENCES public.items(id, "mediaId") ON DELETE CASCADE;


--
-- Name: user_quotas FK_user_quotas_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_quotas
    ADD CONSTRAINT "FK_user_quotas_user" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: wants FK_wants_folder; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wants
    ADD CONSTRAINT "FK_wants_folder" FOREIGN KEY ("folderId") REFERENCES public.library_folders(id) ON DELETE SET NULL;


--
-- Name: wants FK_wants_quality_profile; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wants
    ADD CONSTRAINT "FK_wants_quality_profile" FOREIGN KEY ("qualityProfileId", family) REFERENCES public.quality_profiles(id, family) ON DELETE SET NULL ("qualityProfileId");


--
-- Name: watch_parties FK_watch_parties_host; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_parties
    ADD CONSTRAINT "FK_watch_parties_host" FOREIGN KEY ("hostId") REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: watch_parties FK_watch_parties_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_parties
    ADD CONSTRAINT "FK_watch_parties_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: watch_parties FK_watch_parties_owner; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_parties
    ADD CONSTRAINT "FK_watch_parties_owner" FOREIGN KEY ("ownerId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: watch_parties FK_watch_parties_playlist; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_parties
    ADD CONSTRAINT "FK_watch_parties_playlist" FOREIGN KEY ("playlistId") REFERENCES public.playlists(id) ON DELETE SET NULL;


--
-- Name: watch_party_invitees FK_watch_party_invitees_party; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_invitees
    ADD CONSTRAINT "FK_watch_party_invitees_party" FOREIGN KEY ("partyId") REFERENCES public.watch_parties(id) ON DELETE CASCADE;


--
-- Name: watch_party_invitees FK_watch_party_invitees_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_invitees
    ADD CONSTRAINT "FK_watch_party_invitees_user" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: watch_party_items FK_watch_party_items_addedBy; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_items
    ADD CONSTRAINT "FK_watch_party_items_addedBy" FOREIGN KEY ("addedBy") REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: watch_party_items FK_watch_party_items_file; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_items
    ADD CONSTRAINT "FK_watch_party_items_file" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE SET NULL;


--
-- Name: watch_party_items FK_watch_party_items_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_items
    ADD CONSTRAINT "FK_watch_party_items_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: watch_party_items FK_watch_party_items_party; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_items
    ADD CONSTRAINT "FK_watch_party_items_party" FOREIGN KEY ("partyId") REFERENCES public.watch_parties(id) ON DELETE CASCADE;


--
-- Name: watch_party_messages FK_watch_party_messages_party; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_messages
    ADD CONSTRAINT "FK_watch_party_messages_party" FOREIGN KEY ("partyId") REFERENCES public.watch_parties(id) ON DELETE CASCADE;


--
-- Name: watch_party_messages FK_watch_party_messages_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_messages
    ADD CONSTRAINT "FK_watch_party_messages_user" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: watch_party_proposals FK_watch_party_proposals_item; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_proposals
    ADD CONSTRAINT "FK_watch_party_proposals_item" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: watch_party_proposals FK_watch_party_proposals_party; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_proposals
    ADD CONSTRAINT "FK_watch_party_proposals_party" FOREIGN KEY ("partyId") REFERENCES public.watch_parties(id) ON DELETE CASCADE;


--
-- Name: watch_party_proposals FK_watch_party_proposals_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_proposals
    ADD CONSTRAINT "FK_watch_party_proposals_user" FOREIGN KEY ("proposedBy") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: watch_party_votes FK_watch_party_votes_proposal; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_votes
    ADD CONSTRAINT "FK_watch_party_votes_proposal" FOREIGN KEY ("proposalId") REFERENCES public.watch_party_proposals(id) ON DELETE CASCADE;


--
-- Name: watch_party_votes FK_watch_party_votes_user; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.watch_party_votes
    ADD CONSTRAINT "FK_watch_party_votes_user" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: works FK_works_composer; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.works
    ADD CONSTRAINT "FK_works_composer" FOREIGN KEY ("composerPersonId") REFERENCES public.persons(id) ON DELETE SET NULL;


--
-- Name: works FK_works_parent; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.works
    ADD CONSTRAINT "FK_works_parent" FOREIGN KEY ("parentWorkId") REFERENCES public.works(id) ON DELETE SET NULL;


--
-- Name: account_sessions account_sessions_itemId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.account_sessions
    ADD CONSTRAINT "account_sessions_itemId_fkey" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: account_sessions account_sessions_mediaFileId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.account_sessions
    ADD CONSTRAINT "account_sessions_mediaFileId_fkey" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE SET NULL;


--
-- Name: account_sessions account_sessions_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.account_sessions
    ADD CONSTRAINT "account_sessions_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: acquisition_events acquisition_events_groupId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.acquisition_events
    ADD CONSTRAINT "acquisition_events_groupId_fkey" FOREIGN KEY ("groupId") REFERENCES public.item_groups(id) ON DELETE CASCADE;


--
-- Name: acquisition_events acquisition_events_itemId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.acquisition_events
    ADD CONSTRAINT "acquisition_events_itemId_fkey" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: acquisition_events acquisition_events_mediaId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.acquisition_events
    ADD CONSTRAINT "acquisition_events_mediaId_fkey" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: acquisition_events acquisition_events_queueId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.acquisition_events
    ADD CONSTRAINT "acquisition_events_queueId_fkey" FOREIGN KEY ("queueId") REFERENCES public.acquisition_queue(id) ON DELETE SET NULL;


--
-- Name: acquisition_queue acquisition_queue_mediaId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.acquisition_queue
    ADD CONSTRAINT "acquisition_queue_mediaId_fkey" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: annotations annotations_itemId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.annotations
    ADD CONSTRAINT "annotations_itemId_fkey" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: annotations annotations_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.annotations
    ADD CONSTRAINT "annotations_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: api_key_libraries api_key_libraries_apiKeyId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.api_key_libraries
    ADD CONSTRAINT "api_key_libraries_apiKeyId_fkey" FOREIGN KEY ("apiKeyId") REFERENCES public.api_keys(id) ON DELETE CASCADE;


--
-- Name: api_key_libraries api_key_libraries_libraryId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.api_key_libraries
    ADD CONSTRAINT "api_key_libraries_libraryId_fkey" FOREIGN KEY ("libraryId") REFERENCES public.libraries(id) ON DELETE CASCADE;


--
-- Name: book_merges book_merges_editionId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_merges
    ADD CONSTRAINT "book_merges_editionId_fkey" FOREIGN KEY ("editionId") REFERENCES public.editions(id) ON DELETE CASCADE;


--
-- Name: book_merges book_merges_mediaId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_merges
    ADD CONSTRAINT "book_merges_mediaId_fkey" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: book_sends book_sends_deviceId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_sends
    ADD CONSTRAINT "book_sends_deviceId_fkey" FOREIGN KEY ("deviceId") REFERENCES public.email_devices(id) ON DELETE SET NULL;


--
-- Name: book_sends book_sends_fileId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_sends
    ADD CONSTRAINT "book_sends_fileId_fkey" FOREIGN KEY ("fileId") REFERENCES public.media_files(id) ON DELETE SET NULL;


--
-- Name: book_sends book_sends_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.book_sends
    ADD CONSTRAINT "book_sends_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: cleanup_candidates cleanup_candidates_mediaId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_candidates
    ADD CONSTRAINT "cleanup_candidates_mediaId_fkey" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: cleanup_candidates cleanup_candidates_ruleId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_candidates
    ADD CONSTRAINT "cleanup_candidates_ruleId_fkey" FOREIGN KEY ("ruleId") REFERENCES public.cleanup_rules(id) ON DELETE CASCADE;


--
-- Name: cleanup_exclusions cleanup_exclusions_mediaId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_exclusions
    ADD CONSTRAINT "cleanup_exclusions_mediaId_fkey" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: cleanup_exclusions cleanup_exclusions_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.cleanup_exclusions
    ADD CONSTRAINT "cleanup_exclusions_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: device_tokens device_tokens_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.device_tokens
    ADD CONSTRAINT "device_tokens_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: discovered_works discovered_works_mediaId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.discovered_works
    ADD CONSTRAINT "discovered_works_mediaId_fkey" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE SET NULL;


--
-- Name: download_grants download_grants_mediaFileId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.download_grants
    ADD CONSTRAINT "download_grants_mediaFileId_fkey" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE CASCADE;


--
-- Name: download_grants download_grants_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.download_grants
    ADD CONSTRAINT "download_grants_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: email_devices email_devices_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.email_devices
    ADD CONSTRAINT "email_devices_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: item_external_ids item_external_ids_itemId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_external_ids
    ADD CONSTRAINT "item_external_ids_itemId_fkey" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: item_version_aliases item_version_aliases_itemId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.item_version_aliases
    ADD CONSTRAINT "item_version_aliases_itemId_fkey" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE CASCADE;


--
-- Name: jobs jobs_mediaFileId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.jobs
    ADD CONSTRAINT "jobs_mediaFileId_fkey" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE SET NULL;


--
-- Name: kobo_sync_items kobo_sync_items_tokenId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kobo_sync_items
    ADD CONSTRAINT "kobo_sync_items_tokenId_fkey" FOREIGN KEY ("tokenId") REFERENCES public.device_tokens(id) ON DELETE CASCADE;


--
-- Name: kosync_progress kosync_progress_mediaFileId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kosync_progress
    ADD CONSTRAINT "kosync_progress_mediaFileId_fkey" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE CASCADE;


--
-- Name: kosync_progress kosync_progress_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kosync_progress
    ADD CONSTRAINT "kosync_progress_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: libraries libraries_optimizeProfileId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.libraries
    ADD CONSTRAINT "libraries_optimizeProfileId_fkey" FOREIGN KEY ("optimizeProfileId") REFERENCES public.optimize_profiles(id) ON DELETE SET NULL;


--
-- Name: media_issue_comments media_issue_comments_issueId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issue_comments
    ADD CONSTRAINT "media_issue_comments_issueId_fkey" FOREIGN KEY ("issueId") REFERENCES public.media_issues(id) ON DELETE CASCADE;


--
-- Name: media_issue_comments media_issue_comments_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issue_comments
    ADD CONSTRAINT "media_issue_comments_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: media_issues media_issues_itemId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issues
    ADD CONSTRAINT "media_issues_itemId_fkey" FOREIGN KEY ("itemId") REFERENCES public.items(id) ON DELETE SET NULL;


--
-- Name: media_issues media_issues_mediaFileId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issues
    ADD CONSTRAINT "media_issues_mediaFileId_fkey" FOREIGN KEY ("mediaFileId") REFERENCES public.media_files(id) ON DELETE SET NULL;


--
-- Name: media_issues media_issues_mediaId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issues
    ADD CONSTRAINT "media_issues_mediaId_fkey" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: media_issues media_issues_resolvedById_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issues
    ADD CONSTRAINT "media_issues_resolvedById_fkey" FOREIGN KEY ("resolvedById") REFERENCES public.users(id) ON DELETE SET NULL;


--
-- Name: media_issues media_issues_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_issues
    ADD CONSTRAINT "media_issues_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: media_moves media_moves_mediaId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.media_moves
    ADD CONSTRAINT "media_moves_mediaId_fkey" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- Name: oidc_logins oidc_logins_linkUserId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oidc_logins
    ADD CONSTRAINT "oidc_logins_linkUserId_fkey" FOREIGN KEY ("linkUserId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: oidc_logins oidc_logins_providerId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oidc_logins
    ADD CONSTRAINT "oidc_logins_providerId_fkey" FOREIGN KEY ("providerId") REFERENCES public.oidc_providers(id) ON DELETE CASCADE;


--
-- Name: oidc_role_mappings oidc_role_mappings_providerId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oidc_role_mappings
    ADD CONSTRAINT "oidc_role_mappings_providerId_fkey" FOREIGN KEY ("providerId") REFERENCES public.oidc_providers(id) ON DELETE CASCADE;


--
-- Name: oidc_role_mappings oidc_role_mappings_roleId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.oidc_role_mappings
    ADD CONSTRAINT "oidc_role_mappings_roleId_fkey" FOREIGN KEY ("roleId") REFERENCES public.roles(id) ON DELETE CASCADE;


--
-- Name: person_follows person_follows_libraryId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.person_follows
    ADD CONSTRAINT "person_follows_libraryId_fkey" FOREIGN KEY ("libraryId") REFERENCES public.libraries(id) ON DELETE CASCADE;


--
-- Name: person_follows person_follows_personId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.person_follows
    ADD CONSTRAINT "person_follows_personId_fkey" FOREIGN KEY ("personId") REFERENCES public.persons(id) ON DELETE CASCADE;


--
-- Name: person_follows person_follows_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.person_follows
    ADD CONSTRAINT "person_follows_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: playback_history playback_history_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.playback_history
    ADD CONSTRAINT "playback_history_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: plugin_user_links plugin_user_links_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.plugin_user_links
    ADD CONSTRAINT "plugin_user_links_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: push_subscriptions push_subscriptions_sessionId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.push_subscriptions
    ADD CONSTRAINT "push_subscriptions_sessionId_fkey" FOREIGN KEY ("sessionId") REFERENCES public.sessions(id) ON DELETE CASCADE;


--
-- Name: request_watchers request_watchers_requestId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.request_watchers
    ADD CONSTRAINT "request_watchers_requestId_fkey" FOREIGN KEY ("requestId") REFERENCES public.requests(id) ON DELETE CASCADE;


--
-- Name: request_watchers request_watchers_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.request_watchers
    ADD CONSTRAINT "request_watchers_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: requests requests_parentId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.requests
    ADD CONSTRAINT "requests_parentId_fkey" FOREIGN KEY ("parentId") REFERENCES public.requests(id) ON DELETE CASCADE;


--
-- Name: series_watches series_watches_collectionId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.series_watches
    ADD CONSTRAINT "series_watches_collectionId_fkey" FOREIGN KEY ("collectionId") REFERENCES public.collections(id) ON DELETE CASCADE;


--
-- Name: series_watches series_watches_libraryId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.series_watches
    ADD CONSTRAINT "series_watches_libraryId_fkey" FOREIGN KEY ("libraryId") REFERENCES public.libraries(id) ON DELETE CASCADE;


--
-- Name: series_watches series_watches_requestId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.series_watches
    ADD CONSTRAINT "series_watches_requestId_fkey" FOREIGN KEY ("requestId") REFERENCES public.requests(id) ON DELETE CASCADE;


--
-- Name: series_watches series_watches_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.series_watches
    ADD CONSTRAINT "series_watches_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: sessions sessions_providerId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sessions
    ADD CONSTRAINT "sessions_providerId_fkey" FOREIGN KEY ("providerId") REFERENCES public.oidc_providers(id) ON DELETE CASCADE;


--
-- Name: sessions sessions_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sessions
    ADD CONSTRAINT "sessions_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_external_ids user_external_ids_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_external_ids
    ADD CONSTRAINT "user_external_ids_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_identities user_identities_providerId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_identities
    ADD CONSTRAINT "user_identities_providerId_fkey" FOREIGN KEY ("providerId") REFERENCES public.oidc_providers(id) ON DELETE CASCADE;


--
-- Name: user_identities user_identities_userId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.user_identities
    ADD CONSTRAINT "user_identities_userId_fkey" FOREIGN KEY ("userId") REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: wants wants_mediaId_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.wants
    ADD CONSTRAINT "wants_mediaId_fkey" FOREIGN KEY ("mediaId") REFERENCES public.media(id) ON DELETE CASCADE;


--
-- PostgreSQL database dump complete
--


