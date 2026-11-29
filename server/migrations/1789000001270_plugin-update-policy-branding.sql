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
