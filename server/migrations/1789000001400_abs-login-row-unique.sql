-- One login-issued `abs` row per user; the duplicates a concurrent first login left keep the lowest id
DELETE FROM "device_tokens" d USING "device_tokens" k
  WHERE d."kind"::text = 'abs' AND d."secret" IS NOT NULL
    AND k."kind"::text = 'abs' AND k."secret" IS NOT NULL
    AND k."userId" = d."userId" AND k."id" < d."id";
CREATE UNIQUE INDEX "UQ_device_tokens_abs_login" ON "device_tokens" ("userId")
  WHERE "kind" = 'abs' AND "secret" IS NOT NULL;
