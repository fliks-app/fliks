-- Shares (`shares.md`). A link share has a token and maybe a password; a member share has neither.
CREATE TABLE "shares" (
  "id" serial PRIMARY KEY,
  "createdAt" timestamptz NOT NULL DEFAULT now(),
  "ownerId" integer NOT NULL REFERENCES "users"("id") ON DELETE CASCADE,
  "name" text NOT NULL CONSTRAINT "CK_shares_name" CHECK (char_length("name") BETWEEN 1 AND 120),
  "message" text CONSTRAINT "CK_shares_message" CHECK (char_length("message") <= 500),
  "token" text CONSTRAINT "UQ_shares_token" UNIQUE,
  "passwordHash" text,
  "stamp" text NOT NULL,
  "expiresAt" timestamptz,
  "maxViewers" integer NOT NULL DEFAULT 2 CONSTRAINT "CK_shares_maxViewers" CHECK ("maxViewers" BETWEEN 1 AND 20),
  "opens" integer NOT NULL DEFAULT 0,
  "lastOpenedAt" timestamptz,
  CONSTRAINT "CK_shares_password_of_link" CHECK ("token" IS NOT NULL OR "passwordHash" IS NULL)
);
CREATE INDEX "IDX_shares_ownerId" ON "shares" ("ownerId");

-- `ON UPDATE CASCADE`: a target follows its group or item when a book merge moves it to another media.
CREATE TABLE "share_targets" (
  "id" serial PRIMARY KEY,
  "shareId" integer NOT NULL REFERENCES "shares"("id") ON DELETE CASCADE,
  "mediaId" integer NOT NULL REFERENCES "media"("id") ON DELETE CASCADE,
  "groupId" integer,
  "itemId" integer,
  CONSTRAINT "FK_share_targets_group" FOREIGN KEY ("groupId", "mediaId")
    REFERENCES "item_groups"("id", "mediaId") ON UPDATE CASCADE ON DELETE CASCADE,
  CONSTRAINT "FK_share_targets_item" FOREIGN KEY ("itemId", "mediaId")
    REFERENCES "items"("id", "mediaId") ON UPDATE CASCADE ON DELETE CASCADE,
  CONSTRAINT "CK_share_targets_one" CHECK ("groupId" IS NULL OR "itemId" IS NULL),
  CONSTRAINT "UQ_share_targets" UNIQUE NULLS NOT DISTINCT ("shareId", "mediaId", "groupId", "itemId")
);
CREATE INDEX "IDX_share_targets_mediaId" ON "share_targets" ("mediaId");
CREATE INDEX "IDX_share_targets_group_media" ON "share_targets" ("groupId", "mediaId");
CREATE INDEX "IDX_share_targets_item_media" ON "share_targets" ("itemId", "mediaId");

CREATE TABLE "share_members" (
  "shareId" integer NOT NULL REFERENCES "shares"("id") ON DELETE CASCADE,
  "userId" integer NOT NULL REFERENCES "users"("id") ON DELETE CASCADE,
  "dismissedAt" timestamptz,
  CONSTRAINT "PK_share_members" PRIMARY KEY ("shareId", "userId")
);
CREATE INDEX "IDX_share_members_userId" ON "share_members" ("userId");

ALTER TABLE "roles"
  ADD COLUMN "shareMembers" boolean NOT NULL DEFAULT false,
  ADD COLUMN "sharePublic" boolean NOT NULL DEFAULT false;
ALTER TABLE "users"
  ADD COLUMN "shareMembers" boolean,
  ADD COLUMN "sharePublic" boolean;

-- The one definition of what a share contains: a whole media, a group (later episodes included) or an item.
CREATE FUNCTION share_covers(share integer, item integer) RETURNS boolean LANGUAGE sql STABLE PARALLEL SAFE AS $$
  SELECT EXISTS (
    SELECT 1 FROM items i JOIN share_targets t ON t."mediaId" = i."mediaId"
     WHERE i.id = item AND t."shareId" = share
       AND (t."itemId" = i.id OR t."groupId" = i."groupId" OR (t."groupId" IS NULL AND t."itemId" IS NULL)))
$$;
