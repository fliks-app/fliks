-- The country rating of a movie or series as text; `ageRating` (S0) is its minimum age in years, derived from it
ALTER TABLE media ADD COLUMN "contentRating" text;

-- Access policy (parental controls and playback or download limits): NULL = unlimited on roles, inherit on users
ALTER TABLE roles
  ADD COLUMN "maxStreams" integer CHECK ("maxStreams" >= 1),
  ADD COLUMN "maxTranscodes" integer CHECK ("maxTranscodes" >= 1),
  ADD COLUMN "maxBitrateKbps" integer CHECK ("maxBitrateKbps" >= 1),
  ADD COLUMN "maxHeight" integer CHECK ("maxHeight" >= 1),
  ADD COLUMN "maxAge" smallint CHECK ("maxAge" BETWEEN 0 AND 99),
  ADD COLUMN "downloadsConcurrent" integer CHECK ("downloadsConcurrent" >= 1),
  ADD COLUMN "downloadsPerPeriod" integer CHECK ("downloadsPerPeriod" >= 1),
  ADD COLUMN "downloadPeriodDays" integer CHECK ("downloadPeriodDays" >= 1),
  ADD COLUMN "downloadRateKbps" integer CHECK ("downloadRateKbps" >= 1),
  ADD COLUMN "unratedVisible" boolean NOT NULL DEFAULT false,
  ADD COLUMN "downloadsAllowed" boolean NOT NULL DEFAULT true;

ALTER TABLE users
  ADD COLUMN "maxStreams" integer CHECK ("maxStreams" >= 1),
  ADD COLUMN "maxTranscodes" integer CHECK ("maxTranscodes" >= 1),
  ADD COLUMN "maxBitrateKbps" integer CHECK ("maxBitrateKbps" >= 1),
  ADD COLUMN "maxHeight" integer CHECK ("maxHeight" >= 1),
  ADD COLUMN "maxAge" smallint CHECK ("maxAge" BETWEEN 0 AND 99),
  ADD COLUMN "downloadsConcurrent" integer CHECK ("downloadsConcurrent" >= 1),
  ADD COLUMN "downloadsPerPeriod" integer CHECK ("downloadsPerPeriod" >= 1),
  ADD COLUMN "downloadPeriodDays" integer CHECK ("downloadPeriodDays" >= 1),
  ADD COLUMN "downloadRateKbps" integer CHECK ("downloadRateKbps" >= 1),
  ADD COLUMN "unratedVisible" boolean,
  ADD COLUMN "downloadsAllowed" boolean;
