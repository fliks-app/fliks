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
