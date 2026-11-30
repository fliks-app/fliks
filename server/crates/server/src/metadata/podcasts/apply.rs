//! The write of a provider's show and episodes, shared by import and refresh (`docs/spec/podcasts.md`).
use super::{Fetched, fetch};
use crate::{
    http::AppError,
    media::{
        podcasts::merge_episodes,
        service::{fields::write_provider_fields, search_added},
    },
    state::AppState,
};
use fliks_domain::{external_id::Namespace, media::kind::MediaKind, metadata::limiter::Priority};
use serde_json::Value;

/// Writes `f` to the podcast `media`, linked to `(ns, id)`: the show fields that are not locked,
/// then the episodes merged by guid. Returns the number of new episodes.
pub async fn write(
    st: &AppState,
    media: i32,
    ns: Namespace,
    f: &Fetched,
) -> Result<usize, AppError> {
    let s = &f.show;
    let Some((mut tx, _)) = write_provider_fields(
        st,
        (media, MediaKind::Podcast, ns),
        s.poster_url.as_deref(),
        vec![
            ("title", Some(Value::from(s.title.clone()))),
            ("overview", s.overview.clone().map(Value::from)),
        ],
        false,
    )
    .await?
    else {
        return Ok(0);
    };
    sqlx::query(
        r#"INSERT INTO podcast_details ("mediaId", author, "feedUrl", "originalLanguage", "refreshedAt")
           VALUES ($1, $2, $3, $4, now())
           ON CONFLICT ("mediaId") DO UPDATE SET author = COALESCE($2, podcast_details.author),
             "feedUrl" = COALESCE($3, podcast_details."feedUrl"),
             "originalLanguage" = COALESCE($4, podcast_details."originalLanguage"), "refreshedAt" = now()"#,
    )
    .bind(media)
    .bind(&s.author)
    .bind(&s.feed_url)
    .bind(&s.language)
    .execute(&mut *tx)
    .await?;
    let added = merge_episodes(&mut tx, media, &f.episodes).await?;
    tx.commit().await?;
    Ok(added)
}

/// The provider id of a show: its first id of a plugin namespace.
async fn linked(st: &AppState, media: i32) -> Result<Option<(Namespace, String)>, AppError> {
    let ids: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT provider::text, value FROM media_external_ids WHERE "mediaId" = $1 ORDER BY provider"#,
    )
    .bind(media)
    .fetch_all(&st.db)
    .await?;
    let known = st.namespaces();
    Ok(ids.into_iter().find_map(|(p, v)| {
        let ns = known.parse(&p).filter(|n| n.core().is_none())?;
        Some((ns, v))
    }))
}

/// Reads the provider the show is linked to again and writes it; `None` when it holds no podcast
/// provider id, else the number of new episodes.
pub async fn refresh(st: &AppState, media: i32, prio: Priority) -> Result<Option<usize>, AppError> {
    let Some((ns, id)) = linked(st, media).await? else {
        return Ok(None);
    };
    let library: Option<i32> = sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
        .bind(media)
        .fetch_optional(&st.db)
        .await?
        .flatten();
    let lang = match library {
        Some(l) => crate::metadata::library_language(st, l).await?,
        None => st.metadata.lang.resolve(None).await?,
    };
    let fetched = fetch(st, ns, &id, &lang, prio).await?;
    let added = write(st, media, ns, &fetched).await?;
    if added > 0 {
        search_added(st, media).await;
    }
    Ok(Some(added))
}
