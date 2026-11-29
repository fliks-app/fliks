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
