-- Stable unguessable keys in image URLs. A key is HMAC-SHA256(secret, image identity), kept as the two
-- precomputed pads of the standard HMAC: sha256(opad || sha256(ipad || identity)). `purpose = 'abs'`
-- signs the ids of audiobook items and is never touched by the image rotation.
CREATE TABLE "image_keys" (
  "purpose" text NOT NULL CHECK ("purpose" IN ('image', 'abs')),
  "generation" integer NOT NULL,
  "ipad" bytea NOT NULL CHECK (octet_length("ipad") = 64),
  "opad" bytea NOT NULL CHECK (octet_length("opad") = 64),
  "createdAt" timestamptz NOT NULL DEFAULT now(),
  "retiresAt" timestamptz,
  CONSTRAINT "PK_image_keys" PRIMARY KEY ("purpose", "generation")
);

-- Generation 1 of both purposes: 32 random bytes (two uuids, 244 random bits) zero-padded to the
-- 64-byte block and XORed with 0x36 / 0x5c.
INSERT INTO "image_keys" ("purpose", "generation", "ipad", "opad")
SELECT s.purpose, 1,
       decode((SELECT string_agg(lpad(to_hex((CASE WHEN i < 32 THEN get_byte(s.k, i) ELSE 0 END) # 54), 2, '0'), '' ORDER BY i)
                 FROM generate_series(0, 63) i), 'hex'),
       decode((SELECT string_agg(lpad(to_hex((CASE WHEN i < 32 THEN get_byte(s.k, i) ELSE 0 END) # 92), 2, '0'), '' ORDER BY i)
                 FROM generate_series(0, 63) i), 'hex')
  FROM (SELECT p AS purpose, uuid_send(gen_random_uuid()) || uuid_send(gen_random_uuid()) AS k
          FROM unnest(ARRAY['image', 'abs']) p) s;

-- The key of an identity under the current `image` secret (a function of its own so that `image_url`, free
-- of sub-selects, is inlined into the calling query).
-- Calls and tables are schema-qualified: pg_restore and pg_dump evaluate the CHECKs with an empty search_path.
CREATE FUNCTION public."image_key"(ident text) RETURNS text
LANGUAGE sql STABLE PARALLEL SAFE SECURITY INVOKER AS $f$
SELECT translate(rtrim(encode(substr(sha256(opad || sha256(ipad || convert_to(ident, 'UTF8'))), 1, 16), 'base64'), '='), '+/', '-_')
  FROM public."image_keys" WHERE purpose = 'image' ORDER BY generation DESC LIMIT 1
$f$;

-- A canonical `/api/images/...` path (kind, id, variant) gains `/<key>`; an http(s) URL becomes
-- `/api/images/remote/<key>/<base64url>`; a keyed value and anything else come back unchanged.
-- The Rust face is `images::keys::Ring::wrap`; both replay `fixtures/image-keys/vectors.json`.
CREATE FUNCTION "image_url"(raw text) RETURNS text
LANGUAGE sql STABLE PARALLEL SAFE SECURITY INVOKER AS $f$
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
$f$;

CREATE FUNCTION "image_urls"(raw text[]) RETURNS text[]
LANGUAGE sql STABLE PARALLEL SAFE SECURITY INVOKER AS $f$
SELECT CASE WHEN raw IS NULL THEN NULL
            ELSE ARRAY(SELECT public."image_url"(u) FROM unnest(raw) WITH ORDINALITY AS t(u, n) ORDER BY n)
       END
$f$;

-- Whether a value already carries a key: a stored column never does (keys are added at emission).
CREATE FUNCTION "image_is_keyed"(raw text) RETURNS boolean
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $f$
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
$f$;

CREATE FUNCTION "image_any_keyed"(raw text[]) RETURNS boolean
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $f$
SELECT EXISTS (SELECT 1 FROM unnest(raw) u WHERE public."image_is_keyed"(u))
$f$;

ALTER TABLE "media"
  ADD CONSTRAINT "CHK_media_posterUrl_unkeyed" CHECK (NOT "image_is_keyed"("posterUrl")),
  ADD CONSTRAINT "CHK_media_fanartUrl_unkeyed" CHECK (NOT "image_is_keyed"("fanartUrl")),
  ADD CONSTRAINT "CHK_media_logoUrl_unkeyed" CHECK (NOT "image_is_keyed"("logoUrl")),
  ADD CONSTRAINT "CHK_media_additionalFanartUrls_unkeyed" CHECK (NOT "image_any_keyed"("additionalFanartUrls"));
ALTER TABLE "item_groups"
  ADD CONSTRAINT "CHK_item_groups_posterUrl_unkeyed" CHECK (NOT "image_is_keyed"("posterUrl"));
ALTER TABLE "items"
  ADD CONSTRAINT "CHK_items_stillUrl_unkeyed" CHECK (NOT "image_is_keyed"("stillUrl"));
ALTER TABLE "persons"
  ADD CONSTRAINT "CHK_persons_avatarUrl_unkeyed" CHECK (NOT "image_is_keyed"("avatarUrl"));
ALTER TABLE "requests"
  ADD CONSTRAINT "CHK_requests_posterUrl_unkeyed" CHECK (NOT "image_is_keyed"("posterUrl")),
  ADD CONSTRAINT "CHK_requests_fanartUrl_unkeyed" CHECK (NOT "image_is_keyed"("fanartUrl"));
ALTER TABLE "users"
  ADD CONSTRAINT "CHK_users_avatar_unkeyed" CHECK (NOT "image_is_keyed"("avatar"));
ALTER TABLE "editions"
  ADD CONSTRAINT "CHK_editions_coverUrl_unkeyed" CHECK (NOT "image_is_keyed"("coverUrl"));
ALTER TABLE "playlists"
  ADD CONSTRAINT "CHK_playlists_coverImageUrl_unkeyed" CHECK (NOT "image_is_keyed"("coverImageUrl"));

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
