-- Backs the dashboard's per-folder "added in 30 days" sum, which seq-scanned media_files.
CREATE INDEX "IDX_media_files_folderId_createdAt" ON "media_files" ("folderId", "createdAt");
