-- A paused lease says why: the engine's pause reason replaces the bare flag (paused = not null).
ALTER TABLE worker_jobs ADD COLUMN "pauseReason" text;
UPDATE worker_jobs SET "pauseReason" = 'unknown' WHERE paused;
ALTER TABLE worker_jobs DROP COLUMN paused;
