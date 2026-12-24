//! `POST /api/media/import` for a podcast: a show of a podcast provider, followed on creation
//! (`docs/spec/podcasts.md`).
use super::{
    body::Body,
    identified::{Creation, Row, TAKEN, announce, discard, insert_row, search_added},
    import::{creation_folder, resolve_target},
};
use crate::{
    http::{AppError, auth::Authed},
    libraries::{paths_visible, visibility},
    media::{
        external_ids::{self, Link},
        hydrate, podcasts,
    },
    metadata::podcasts::{fetch, routes::podcast_provider, write},
    state::AppState,
};
use axum::{Json, http::StatusCode};
use fliks_domain::{media::kind::MediaKind, metadata::limiter::Priority};
use serde_json::Value;

const FIELDS: [&str; 5] = ["type", "provider", "externalId", "libraryId", "folderId"];

pub(crate) async fn import_podcast(
    st: &AppState,
    a: &Authed,
    v: Value,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let b = Body::new(v, &FIELDS)?;
    let name = b.required(b.str("provider")?, "provider", "must be a string")?;
    let external = b.required(b.str("externalId")?, "externalId", "must be a string")?;
    let (library, folder) = (b.id("libraryId")?.flatten(), b.id("folderId")?.flatten());
    let ns = podcast_provider(st, &name)?;
    let id = st
        .namespaces()
        .normalize(ns, &external)
        .ok_or_else(|| AppError::bad_request(vec![format!("externalId is not a {name} id")]))?;
    if external_ids::find(&st.db, MediaKind::Podcast, ns, &id)
        .await?
        .is_some()
    {
        return Err(AppError::conflict(TAKEN));
    }
    let target = resolve_target(st, a, MediaKind::Podcast, library, folder).await?;
    let media = create_podcast_from(
        st,
        &Creation {
            monitored: true,
            kind: MediaKind::Podcast,
            id: (ns, &id),
            target: &target,
            profiles: (None, None),
            user: Some(a.user.id).filter(|u| *u != 0),
            links: vec![],
            seasons: None,
            follow_new_seasons: None,
            wants: None,
            prio: Priority::Interactive,
        },
    )
    .await?;
    search_added(st, media).await;
    let vis = visibility(&st.db, a).await?;
    let acq = crate::acquisition::journal::status(&st.db, media).await?;
    let mut out = hydrate::detail(&st.db, media, paths_visible(&a.perms), &acq)
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(media))?;
    out["podcast"] = podcasts::detail(&st.db, media, Some(a.user.id), &vis, &acq).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

/// Creates the show from its provider record, monitored; a failure after the row exists deletes it.
pub(crate) async fn create_podcast_from(st: &AppState, c: &Creation<'_>) -> Result<i32, AppError> {
    let (ns, id) = c.id;
    let lang = crate::metadata::library_language(st, c.target.id).await?;
    let fetched = fetch(st, ns, id, &lang, c.prio).await?;
    let title = fetched.show.title.clone();
    let folder_name = creation_folder(st, MediaKind::Podcast, &title, None).await?;
    let same: Option<i32> = sqlx::query_scalar(
        r#"SELECT id FROM media WHERE type = 'podcast' AND "libraryId" = $1 AND "folderName" = $2 LIMIT 1"#,
    )
    .bind(c.target.id)
    .bind(&folder_name)
    .fetch_optional(&st.db)
    .await?;
    if let Some(other) = same {
        return Err(AppError::conflict(format!(
            "{TAKEN}: identify podcast #{other} against this provider instead"
        )));
    }
    let row = Row {
        kind: MediaKind::Podcast,
        title: &title,
        year: None,
        folder: &folder_name,
        overview: None,
        provider: Some(ns),
        refreshed: false,
        monitored: true,
    };
    let (media, mut tx) = insert_row(st, &row, c.target, c.user, &c.links, c.wants).await?;
    if external_ids::link(&mut tx, &st.namespaces(), media, MediaKind::Podcast, ns, id).await?
        != Link::Linked
    {
        return Err(AppError::conflict(TAKEN));
    }
    tx.commit().await?;
    if let Err(e) = write(st, media, ns, &fetched).await {
        discard(st, media, MediaKind::Podcast).await;
        return Err(e);
    }
    announce(
        st,
        (media, MediaKind::Podcast, &title),
        c.target.id,
        (c.user, None),
    )
    .await?;
    Ok(media)
}
