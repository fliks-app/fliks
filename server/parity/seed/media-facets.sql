-- Parity seed delta "media-facets" (docs/spec/media-query.md rule 38a), on base: a value of every facet.
ALTER TABLE media DISABLE TRIGGER set_updated_at;
ALTER TABLE media_files DISABLE TRIGGER set_updated_at;
UPDATE media m SET runtime = v.runtime, "ageRating" = v.age FROM (VALUES
 (1, 95, 12::smallint), (2, 128, 16::smallint), (18, 45, NULL::smallint)
) AS v(id, runtime, age) WHERE m.id = v.id;
INSERT INTO movie_details ("mediaId", "originalLanguage", "productionCountries", "productionCompanies", keywords) VALUES
 (1, 'ja', '["JP"]', '["Studio A"]', '["anime"]'),
 (2, 'en', '["US", "JP"]', '["Studio B, Inc."]', '["heist", "anime"]');
INSERT INTO series_details ("mediaId", "originalLanguage", "productionCountries", "productionCompanies", keywords) VALUES
 (18, 'ko', '["KR"]', '["Network A"]', '["anime"]');
UPDATE media_files SET quality = 'Bluray-2160p',
  "streamInfo" = jsonb_set("streamInfo", '{video}', '[{"codec": "hevc", "width": 3840, "height": 2160, "hdrFormat": "HDR10", "hdr10Plus": true}]')
  WHERE id = 1;
UPDATE media_files SET "streamInfo" = jsonb_set("streamInfo", '{video}', '[{"codec": "hevc", "width": 1920, "height": 1080, "dvProfile": 8}]')
  WHERE id = 2;
UPDATE media_files SET "streamInfo" = jsonb_set("streamInfo", '{audio}', '[{"codec": "aac", "language": "fre"}, {"codec": "aac", "language": "pt_BR"}]')
  WHERE id = 3;
INSERT INTO subtitle_files ("mediaId", language, "providerType", status) VALUES
 (1, 'fr', 'embedded', 'embedded'), (18, 'en', 'opensubtitles', 'downloaded'), (2, 'de', 'opensubtitles', 'failed');
ALTER TABLE media ENABLE TRIGGER set_updated_at;
ALTER TABLE media_files ENABLE TRIGGER set_updated_at;
