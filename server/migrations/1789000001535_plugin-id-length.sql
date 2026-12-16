-- A plugin id may be a podcast feed URL: up to 2048 bytes, still under the btree entry limit.
ALTER TABLE "media_external_ids" DROP CONSTRAINT "CK_media_external_ids_plugin_value",
  ADD CONSTRAINT "CK_media_external_ids_plugin_value" CHECK (
    "provider" NOT LIKE '%:%' OR octet_length("value") BETWEEN 1 AND 2048);

ALTER TABLE "requests" DROP CONSTRAINT "CK_requests_plugin_externalId",
  ADD CONSTRAINT "CK_requests_plugin_externalId" CHECK (
    "provider" NOT LIKE '%:%' OR octet_length("externalId") BETWEEN 1 AND 2048);

ALTER TABLE "person_external_ids" DROP CONSTRAINT "CK_person_external_ids_plugin_value",
  ADD CONSTRAINT "CK_person_external_ids_plugin_value" CHECK (
    "provider" NOT LIKE '%:%' OR octet_length("value") BETWEEN 1 AND 2048);

ALTER TABLE "collection_external_ids" DROP CONSTRAINT "CK_collection_external_ids_plugin_value",
  ADD CONSTRAINT "CK_collection_external_ids_plugin_value" CHECK (
    "provider" NOT LIKE '%:%' OR octet_length("value") BETWEEN 1 AND 2048);

ALTER TABLE "edition_external_ids" DROP CONSTRAINT "CK_edition_external_ids_plugin_value",
  ADD CONSTRAINT "CK_edition_external_ids_plugin_value" CHECK (
    "provider" NOT LIKE '%:%' OR octet_length("value") BETWEEN 1 AND 2048);
