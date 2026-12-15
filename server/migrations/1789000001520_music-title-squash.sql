-- The text a name or title is compared by in the music search marks: the SQL twin of `fold_name` and `title_key`.
CREATE FUNCTION name_squash(text) RETURNS text LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
  SELECT regexp_replace(lower(public.f_unaccent($1)), '[^[:alnum:]]', '', 'g') $$;

-- Without its trailing "(...)" or "[...]" groups, unless nothing else is left.
CREATE FUNCTION title_squash(text) RETURNS text LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
  SELECT COALESCE(NULLIF(public.name_squash(regexp_replace($1, '(\s*[(\[][^)\]]*[)\]])+\s*$', '')), ''), public.name_squash($1)) $$;

CREATE INDEX idx_media_album_title_squash ON media (title_squash(title)) WHERE type = 'album';
CREATE INDEX idx_items_title_squash ON items (title_squash(title)) WHERE title IS NOT NULL;
CREATE INDEX idx_persons_name_squash ON persons (name_squash(name));
