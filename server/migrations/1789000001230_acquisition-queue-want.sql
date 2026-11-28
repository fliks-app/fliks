-- The book want a transfer serves, so its events and status are told apart per want.
ALTER TABLE "acquisition_queue" ADD COLUMN "family" text, ADD COLUMN "language" text;
