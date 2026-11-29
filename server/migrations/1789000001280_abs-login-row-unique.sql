-- One login-issued `abs` row per user; a separate version because the `abs` enum value is added by the previous one
CREATE UNIQUE INDEX "UQ_device_tokens_abs_login" ON "device_tokens" ("userId")
  WHERE "kind" = 'abs' AND "secret" IS NOT NULL;
