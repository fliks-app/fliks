//! Seek-bar sprite backfill and cache cleanup (spec rule 52); the sprite itself is a `GenerateSprite` task.
use crate::{
    state::AppState,
    tasks::{Origin, band},
};

/// One file per minute past the cursor, enqueued for its sprite: the engine answers a cached sheet at once.
/// Only while the import setting allows generation.
pub(super) fn spawn_backfill(st: AppState) {
    tokio::spawn(async move {
        let mut cursor = 0;
        loop {
            tokio::time::sleep(super::BACKFILL_EVERY).await;
            if st.stream.booted.elapsed() < super::scan::BOOT_DELAY
                || super::scan::backfill_busy(&st, "GenerateSprite").await
            {
                continue;
            }
            if !crate::ingest::setting_on(&st.db, "sprites_auto_generate_on_import")
                .await
                .unwrap_or(true)
            {
                continue;
            }
            let next = sqlx::query_scalar!(
                r#"SELECT id FROM media_files
                   WHERE id > $1 AND "streamInfo" -> 'video' -> 0 IS NOT NULL
                   ORDER BY id LIMIT 1"#,
                cursor
            )
            .fetch_optional(&st.db)
            .await;
            match next {
                Ok(Some(id)) => {
                    cursor = id;
                    if let Err(e) = super::media_jobs::enqueue_sprite(
                        &st,
                        id,
                        false,
                        band::BACKGROUND,
                        Origin::system(),
                        super::Link::Alone,
                    )
                    .await
                    {
                        tracing::warn!("Sprite backfill: file #{id} skipped: {e:?}");
                    }
                }
                Ok(None) => return,
                Err(e) => tracing::warn!("Sprite backfill: {e}"),
            }
        }
    });
}

/// Sprites used to sit directly in the data dir, next to the avatars.
pub(super) fn spawn_legacy_cleanup() {
    if crate::paths::cache_dir() == crate::paths::data_dir() {
        return;
    }
    tokio::spawn(async {
        for name in ["thumbnails", "thumbnails-tmp"] {
            let dir = crate::paths::data_dir().join(name);
            if let Err(e) = tokio::fs::remove_dir_all(&dir).await
                && e.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!("Failed to remove legacy dir \"{}\": {e}", dir.display());
            }
        }
    });
}
