ALTER TYPE "device_token_kind" ADD VALUE IF NOT EXISTS 'api';
ALTER TABLE "device_tokens"
  ADD COLUMN "scopes" jsonb,
  ADD COLUMN "expiresAt" timestamptz,
  ADD CONSTRAINT "CK_device_tokens_scopes" CHECK (("kind"::text = 'api') = ("scopes" IS NOT NULL)),
  ADD CONSTRAINT "CK_device_tokens_scopes_array" CHECK ("scopes" IS NULL OR jsonb_typeof("scopes") = 'array'),
  ADD CONSTRAINT "CK_device_tokens_expires" CHECK ("expiresAt" IS NULL OR "kind"::text = 'api');
