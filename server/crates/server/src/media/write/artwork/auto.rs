//! The image of a slot no provider filled: sidecar art, the file's embedded picture or a captured frame, never locked.
use super::capture;
use crate::{
    images::paths::{Target, Variant},
    media::field_sources::merge_field_sources,
    state::AppState,
};
use fliks_domain::{external_id::Namespace, media::kind::MediaKind, metadata::field::Field};
use fliks_engine_core::api::{JobPriority, MediaFamily};

/// Settings key set once the one-shot sweep of the existing library ran to its end.
const SWEPT: &str = "images.autoSweep";

/// What asks for the check: an import waits for the provider of an identified media, a rescan
/// reads only the sidecar art.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum When {
    Import,
    Refresh,
    Rescan,
    Sweep,
}

/// Kind, poster, fanart, refreshed, identified.
type Row = (String, Option<String>, Option<String>, bool, bool);

fn empty(url: &Option<String>) -> bool {
    url.as_deref().is_none_or(str::is_empty)
}

/// Fills the empty slots of one media, best effort: a failure is logged and the slot stays empty.
pub(crate) async fn fill(st: &AppState, media: i32, when: When) {
    if let Err(e) = fill_media(st, media, when).await {
        tracing::warn!("automatic images of media #{media}: {e}");
    }
}

async fn row(st: &AppState, media: i32) -> Result<Option<Row>, String> {
    sqlx::query_as(
        r#"SELECT m.type, m."posterUrl", m."fanartUrl", m."metadataRefreshedAt" IS NOT NULL,
             EXISTS (SELECT 1 FROM media_external_ids x WHERE x."mediaId" = m.id)
           FROM media m WHERE m.id = $1"#,
    )
    .bind(media)
    .fetch_optional(&st.db)
    .await
    .map_err(|e| e.to_string())
}

async fn fill_media(st: &AppState, media: i32, when: When) -> Result<(), String> {
    let _one = st.ingest.covers.lock(media).await;
    let Some((kind, _, _, refreshed, identified)) = row(st, media).await? else {
        return Ok(());
    };
    let Some(kind @ (MediaKind::Movie | MediaKind::Series)) = MediaKind::parse(&kind) else {
        return Ok(());
    };
    if when == When::Import && identified && !refreshed {
        return Ok(());
    }
    if let Some(art) = crate::ingest::record::artwork_of(st, media).await {
        crate::media::service::store_local_artwork(st, media, &art).await;
    }
    if when == When::Rescan || !st.engine.enabled() {
        return Ok(());
    }
    // Read again: a slot the sidecar art just filled is no longer empty.
    let Some((_, poster, fanart, ..)) = row(st, media).await? else {
        return Ok(());
    };
    let locked = crate::media::field_sources::locked_fields(&st.db, media)
        .await
        .map_err(|e| e.to_string())?;
    let covers = st.engine.job_applies("Cover", MediaFamily::Video).await;
    let frames = capture::can_frame(st);
    if covers && empty(&poster) && !locked.contains(&Field::PosterUrl) {
        let files = ids(
            st,
            r#"SELECT DISTINCT f.id FROM media_files f WHERE f."mediaId" = $1
               AND f."streamInfo"->'cover' IS NOT NULL ORDER BY f.id"#,
            media,
        )
        .await?;
        if let Some(bytes) = first_cover(st, &files).await {
            put_media(st, media, Variant::Poster, bytes).await?;
        }
    }
    if frames && kind == MediaKind::Movie && empty(&fanart) && !locked.contains(&Field::FanartUrl) {
        let file: Option<i32> = sqlx::query_scalar(
            r#"SELECT p."mediaFileId" FROM item_parts p JOIN items i ON i.id = p."itemId"
               WHERE i."mediaId" = $1 AND i."groupId" IS NULL ORDER BY p.version, p.position LIMIT 1"#,
        )
        .bind(media)
        .fetch_optional(&st.db)
        .await
        .map_err(|e| e.to_string())?;
        if let Some(file) = file
            && let Some(bytes) = frame(st, file).await
        {
            put_media(st, media, Variant::Fanart, bytes).await?;
        }
    }
    if kind == MediaKind::Series {
        if covers {
            seasons(st, media).await?;
        }
        if frames {
            episodes(st, media).await?;
        }
    }
    Ok(())
}

async fn ids(st: &AppState, sql: &str, id: i32) -> Result<Vec<i32>, String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(id)
        .fetch_all(&st.db)
        .await
        .map_err(|e| e.to_string())
}

async fn first_cover(st: &AppState, files: &[i32]) -> Option<Vec<u8>> {
    for &f in files {
        match capture::embedded(st, f, JobPriority::Low).await {
            Ok(Some(bytes)) => return Some(bytes),
            Ok(None) => {}
            Err(e) => tracing::warn!("embedded picture of file #{f}: {e}"),
        }
    }
    None
}

async fn frame(st: &AppState, file: i32) -> Option<Vec<u8>> {
    capture::frame(st, file, None, JobPriority::Low)
        .await
        .inspect_err(|e| tracing::warn!("frame of file #{file}: {e}"))
        .ok()
}

/// A media image stored as provenance `file`: a provider image that comes later replaces it.
async fn put_media(
    st: &AppState,
    media: i32,
    variant: Variant,
    bytes: Vec<u8>,
) -> Result<(), String> {
    let (column, field) = match variant {
        Variant::Fanart => ("fanartUrl", Field::FanartUrl),
        _ => ("posterUrl", Field::PosterUrl),
    };
    let Some(url) = st
        .images
        .store_bytes(bytes, &Target::media(media, variant))
        .await
    else {
        return Ok(());
    };
    let mut tx = st.db.begin().await.map_err(|e| e.to_string())?;
    let set = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"UPDATE media SET "{column}" = $2 WHERE id = $1 AND COALESCE("{column}", '') = ''"#
    )))
    .bind(media)
    .bind(&url)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;
    if set.rows_affected() > 0 {
        merge_field_sources(&mut tx, media, &[(field, Namespace::FILE)])
            .await
            .map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())
}

/// A season poster from the embedded picture of one of its files.
async fn seasons(st: &AppState, media: i32) -> Result<(), String> {
    let groups = ids(
        st,
        r#"SELECT g.id FROM item_groups g WHERE g."mediaId" = $1 AND COALESCE(g."posterUrl", '') = ''
           AND NOT ('posterUrl' = ANY(g."lockedFields")) ORDER BY g.number"#,
        media,
    )
    .await?;
    for g in groups {
        let files = ids(
            st,
            r#"SELECT DISTINCT f.id FROM media_files f JOIN item_parts p ON p."mediaFileId" = f.id
               JOIN items i ON i.id = p."itemId" WHERE i."groupId" = $1
               AND f."streamInfo"->'cover' IS NOT NULL ORDER BY f.id"#,
            g,
        )
        .await?;
        if let Some(bytes) = first_cover(st, &files).await
            && let Some(url) = st.images.store_bytes(bytes, &Target::season(g)).await
        {
            sqlx::query(
                r#"UPDATE item_groups SET "posterUrl" = $2 WHERE id = $1 AND COALESCE("posterUrl", '') = ''"#,
            )
            .bind(g)
            .bind(url)
            .execute(&st.db)
            .await
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// An episode still from a frame of its first file.
async fn episodes(st: &AppState, media: i32) -> Result<(), String> {
    let rows: Vec<(i32, i32)> = sqlx::query_as(
        r#"SELECT i.id, (SELECT p."mediaFileId" FROM item_parts p WHERE p."itemId" = i.id
                         ORDER BY p.version, p.position LIMIT 1)
           FROM items i WHERE i."mediaId" = $1 AND i."groupId" IS NOT NULL
             AND COALESCE(i."stillUrl", '') = '' AND NOT ('stillUrl' = ANY(i."lockedFields"))
             AND EXISTS (SELECT 1 FROM item_parts p WHERE p."itemId" = i.id)
           ORDER BY i.id"#,
    )
    .bind(media)
    .fetch_all(&st.db)
    .await
    .map_err(|e| e.to_string())?;
    for (item, file) in rows {
        if let Some(bytes) = frame(st, file).await
            && let Some(url) = st.images.store_bytes(bytes, &Target::episode(item)).await
        {
            sqlx::query(
                r#"UPDATE items SET "stillUrl" = $2 WHERE id = $1 AND COALESCE("stillUrl", '') = ''"#,
            )
            .bind(item)
            .bind(url)
            .execute(&st.db)
            .await
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// The one-shot sweep: every movie and series with a file and an empty slot, once per library
/// (`scheduler.md` rule 36). An engine that stops midway leaves the flag unset for the next boot.
pub(crate) async fn sweep(st: &AppState) -> Result<(), String> {
    let media: Vec<i32> = sqlx::query_scalar(
        r#"SELECT m.id FROM media m WHERE m.type IN ('movie', 'series')
             AND EXISTS (SELECT 1 FROM media_files f WHERE f."mediaId" = m.id)
             AND (COALESCE(m."posterUrl", '') = '' OR COALESCE(m."fanartUrl", '') = ''
               OR EXISTS (SELECT 1 FROM item_groups g WHERE g."mediaId" = m.id AND COALESCE(g."posterUrl", '') = '')
               OR EXISTS (SELECT 1 FROM items i WHERE i."mediaId" = m.id AND i."groupId" IS NOT NULL
                          AND COALESCE(i."stillUrl", '') = ''))
           ORDER BY m.id"#,
    )
    .fetch_all(&st.db)
    .await
    .map_err(|e| e.to_string())?;
    tracing::info!("FillMissingImages: started, {} media to check", media.len());
    for id in &media {
        if !st.engine.enabled() {
            return Err("the engine stopped".to_owned());
        }
        fill(st, *id, When::Sweep).await;
    }
    let mut tx = st.db.begin().await.map_err(|e| e.to_string())?;
    crate::settings::set_in(&mut tx, SWEPT, Some("true"))
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())
}

/// Whether the sweep still has to run.
pub(crate) async fn swept(st: &AppState) -> bool {
    crate::settings::flag(&st.db, SWEPT, false).await
}
