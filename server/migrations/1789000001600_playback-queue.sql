ALTER TABLE playlists ADD COLUMN queue text CHECK (queue IN ('video'));
CREATE UNIQUE INDEX playlists_owner_queue_key ON playlists ("ownerId", queue) WHERE queue IS NOT NULL;
