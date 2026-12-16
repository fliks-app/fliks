-- The text a name or title is compared by in the music search marks: the SQL twin of `fold_name` and `title_key`.
CREATE FUNCTION name_squash(text) RETURNS text LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
  SELECT regexp_replace(lower(public.f_unaccent($1)), '[^[:alnum:]]', '', 'g') $$;

-- Without its trailing "(...)" or "[...]" groups, as `title_key` strips them: each cut at the last opening
-- bracket, stopping before a group that would leave nothing.
CREATE FUNCTION title_squash(text) RETURNS text LANGUAGE plpgsql IMMUTABLE STRICT PARALLEL SAFE AS $$
DECLARE
  t text := regexp_replace($1, '^\s+|\s+$', '', 'g');
  head text;
BEGIN
  LOOP
    head := CASE
      WHEN t LIKE '%)' THEN substring(t from '^(.*)\([^(]*\)$')
      WHEN t LIKE '%]' THEN substring(t from '^(.*)\[[^\[]*\]$')
    END;
    head := regexp_replace(head, '\s+$', '');
    EXIT WHEN head IS NULL OR public.name_squash(head) = '';
    t := head;
  END LOOP;
  RETURN public.name_squash(t);
END $$;

CREATE INDEX idx_media_album_title_squash ON media (title_squash(title)) WHERE type = 'album';
CREATE INDEX idx_items_title_squash ON items (title_squash(title)) WHERE title IS NOT NULL;
CREATE INDEX idx_persons_name_squash ON persons (name_squash(name));
