-- System keys of external services, owned by no user: only a hash of the token is kept.
CREATE TABLE "api_keys" (
  "id" serial PRIMARY KEY,
  "name" text NOT NULL,
  "hash" text NOT NULL UNIQUE,
  "scopes" jsonb NOT NULL CHECK (jsonb_typeof("scopes") = 'array'),
  "createdAt" timestamptz NOT NULL DEFAULT now(),
  "lastUsedAt" timestamptz,
  "expiresAt" timestamptz
);

CREATE TABLE "api_key_libraries" (
  "apiKeyId" integer NOT NULL REFERENCES "api_keys"("id") ON DELETE CASCADE,
  "libraryId" integer NOT NULL REFERENCES "libraries"("id") ON DELETE CASCADE,
  PRIMARY KEY ("apiKeyId", "libraryId")
);

CREATE INDEX "IDX_api_key_libraries_libraryId" ON "api_key_libraries" ("libraryId");
