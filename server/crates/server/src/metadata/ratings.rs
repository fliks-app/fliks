//! `RatingsBackfill` (`scheduler.md` rule 37): the one-shot read of the certification of every movie and series
//! that has none, once the providers deliver them (the flag stays unset until a record carried `certifications`).
use crate::{media::field_sources, state::AppState};
use fliks_domain::{
    external_id::Namespace,
    media::kind::MediaKind,
    metadata::{field::Field, limiter::Priority},
};
use sqlx::PgPool;

const DONE: &str = "ratings.backfilled";

/// Whether the backfill has already run to its end.
pub(crate) async fn done(db: &PgPool) -> bool {
    crate::settings::flag(db, DONE, false).await
}

/// Whether a metadata provider is loaded for a kind the backfill reads.
pub(crate) fn providers_ready(st: &AppState) -> bool {
    [MediaKind::Movie, MediaKind::Series]
        .into_iter()
        .any(|k| st.metadata.resolve(None, k).is_some())
}

/// Reads each candidate's certification at background priority, one media at a time. A provider outage ends the
/// run `failed` and leaves the flag unset for the next boot; a title the provider has no rating for is skipped.
pub(crate) async fn backfill(st: &AppState) -> Result<(), String> {
    if !providers_ready(st) {
        return Err("no metadata provider available".to_owned());
    }
    let media: Vec<i32> = sqlx::query_scalar(
        r#"SELECT m.id FROM media m WHERE m.type IN ('movie', 'series') AND m."contentRating" IS NULL
             AND EXISTS (SELECT 1 FROM media_external_ids x WHERE x."mediaId" = m.id)
             AND NOT EXISTS (SELECT 1 FROM media_field_sources s
                             WHERE s."mediaId" = m.id AND s.field = $1 AND s.locked)
           ORDER BY m.id"#,
    )
    .bind(Field::Certifications.as_str())
    .fetch_all(&st.db)
    .await
    .map_err(|e| e.to_string())?;
    tracing::info!("RatingsBackfill: started, {} media to check", media.len());
    let (mut written, mut carried, total) = (0, false, media.len());
    for id in media {
        match crate::metadata::service::certification(st, id, Priority::Background).await {
            Ok(c) => {
                carried |= c.carried;
                if let Some(rating) = c.rating {
                    written += u32::from(store(st, id, rating).await?);
                }
            }
            Err(e) if e.status().is_server_error() || e.status().as_u16() == 429 => {
                return Err(e.text());
            }
            Err(e) => tracing::debug!("RatingsBackfill: media #{id} skipped: {}", e.text()),
        }
    }
    tracing::info!("RatingsBackfill: {written} certification(s) written");
    if total > 0 && !carried {
        return Err("no provider record carried certifications yet".to_owned());
    }
    let mut tx = st.db.begin().await.map_err(|e| e.to_string())?;
    crate::settings::set_in(&mut tx, DONE, Some("true"))
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())
}

/// Writes the rating of a media that still has none, with its provider as the source.
async fn store(
    st: &AppState,
    id: i32,
    (provider, value, age): (Namespace, String, Option<i16>),
) -> Result<bool, String> {
    let mut tx = st.db.begin().await.map_err(|e| e.to_string())?;
    let set = sqlx::query(
        r#"UPDATE media SET "contentRating" = $2, "ageRating" = $3 WHERE id = $1 AND "contentRating" IS NULL"#,
    )
    .bind(id)
    .bind(value)
    .bind(age)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?
    .rows_affected()
        > 0;
    if set {
        field_sources::merge_field_sources(&mut tx, id, &[(Field::Certifications, provider)])
            .await
            .map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(set)
}
