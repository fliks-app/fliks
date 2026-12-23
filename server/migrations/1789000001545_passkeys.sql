-- Passkeys (WebAuthn credentials) that sign a user in without a password.
CREATE TABLE "passkeys" (
  "id" serial PRIMARY KEY,
  "userId" integer NOT NULL REFERENCES "users"("id") ON DELETE CASCADE,
  "credentialId" bytea NOT NULL UNIQUE,
  "userHandle" bytea NOT NULL,
  "credential" jsonb NOT NULL,
  "name" text NOT NULL,
  "lastUsedAt" timestamptz,
  "createdAt" timestamptz NOT NULL DEFAULT now(),
  "updatedAt" timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX "IDX_passkeys_userId" ON "passkeys" ("userId");
CREATE TRIGGER set_updated_at BEFORE UPDATE ON "passkeys" FOR EACH ROW EXECUTE FUNCTION set_updated_at();
