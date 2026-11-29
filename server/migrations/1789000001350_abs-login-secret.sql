-- A login-issued `abs` row keeps its token sealed, so a later login returns it instead of adding a row
ALTER TABLE "device_tokens" DROP CONSTRAINT "CK_device_tokens_secret",
  ADD CONSTRAINT "CK_device_tokens_secret" CHECK ("secret" IS NULL OR "kind"::text IN ('subsonic', 'abs'));
