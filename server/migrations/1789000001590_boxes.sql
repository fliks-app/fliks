-- A TV box: an administrator may sign it in for someone else, and it says how it is doing.
ALTER TABLE "pairing_requests"
  ADD COLUMN "forUserId" integer REFERENCES "users"("id") ON DELETE CASCADE;

ALTER TABLE "sessions"
  ADD COLUMN "deviceId" text,
  ADD COLUMN "deviceName" text,
  ADD COLUMN "approvedByUserId" integer REFERENCES "users"("id") ON DELETE SET NULL,
  ADD COLUMN "boxHealth" jsonb;

-- The last reports of a box, gone with the sessions that sent them. `text` is untrusted.
CREATE TABLE "box_reports" (
  "id" serial PRIMARY KEY,
  "sessionId" integer NOT NULL REFERENCES "sessions"("id") ON DELETE CASCADE,
  "text" text NOT NULL,
  "createdAt" timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX "IDX_box_reports_sessionId" ON "box_reports" ("sessionId");
CREATE INDEX "IDX_pairing_requests_forUserId" ON "pairing_requests" ("forUserId");
CREATE INDEX "IDX_sessions_approvedByUserId" ON "sessions" ("approvedByUserId");
