-- The home zones shared by every device of the account; NULL leaves each device its own.
ALTER TABLE "users" ADD COLUMN "homeLayout" jsonb;
