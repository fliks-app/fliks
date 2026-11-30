//! `POST /api/media/:id/rescan` and `/analyze` (rules 59-61): detached work, answered at once.
use super::{
    artwork::auto::{When, fill},
    gate,
};
use crate::media::service::already_running;
use crate::{
    events::{DomainEvent, SseEvent},
    http::{
        AppError,
        auth::{ApiAuthed, Authed, Caller},
        validate::{PathParams, ValidJson, from_value},
    },
    ingest::{load_media, post_import, rescan},
    state::AppState,
};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use fliks_domain::acl::Action;
use serde_json::{Value, json};
use std::collections::HashMap;

#[utoipa::path(post, path = "/api/media/{id}/rescan", responses((status = 201)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn rescan(
    State(st): State<AppState>,
    a: ApiAuthed,
    id: Result<PathParams<i32>, AppError>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let force = q.get("force").is_some_and(|v| v == "true");
    let id = gate(&st, &a, Action::Update, id).await?;
    let media = load_media(&st.db, id)
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(id))?;
    let user = a.user_id();
    tracing::info!("Rescan requested for media #{id} \"{}\"", media.title);
    if let Some(user) = user {
        st.hub.emit_to_user(
            user,
            SseEvent::RescanStarted {
                media_id: i64::from(id),
                title: media.title.clone(),
            },
        );
    }
    let key = format!("Rescan:{id}");
    let subj = crate::events::Subject::media(id, &media.title, Some(media.media_type));
    if !st
        .hub
        .activity()
        .claim(&key, "Rescan", Some(subj), None, None, None)
    {
        return Err(already_running());
    }
    let st2 = st.clone();
    tokio::spawn(async move {
        let guard = st2.ingest.media.lock(id).await;
        let r = rescan::rescan_files(&st2, &guard, id, force).await;
        drop(guard);
        if r.is_ok() {
            fill(&st2, id, When::Rescan).await;
        }
        st2.hub.activity().remove(&key);
        let title = media.title.clone();
        match r {
            Ok(c) => {
                if let Some(user) = user {
                    st2.hub.emit_to_user(
                        user,
                        SseEvent::RescanCompleted {
                            media_id: i64::from(id),
                            title,
                            added: c.added,
                            removed: c.removed,
                            updated: c.updated,
                            subtitle_removed_missing: Some(c.subtitle_removed_missing),
                            subtitle_removed_duplicates: Some(c.subtitle_removed_duplicates),
                        },
                    );
                }
                if let Some(lib) = media.library_id {
                    st2.hub.emit_domain(DomainEvent::LibraryScanCompleted {
                        library_id: i64::from(lib),
                        added: c.added,
                        updated: c.updated,
                    });
                }
                post_import::scan_sources(&st2, id).await;
            }
            Err(e) => {
                tracing::error!("Rescan of media #{id} failed: {e:?}");
                if let Some(user) = user {
                    st2.hub.emit_to_user(
                        user,
                        SseEvent::RescanFailed {
                            media_id: i64::from(id),
                            title,
                            error: e.text(),
                        },
                    );
                }
            }
        }
    });
    Ok((StatusCode::CREATED, Json(json!({"ok": true}))))
}

/// No claim, no event: two analyses of one media both run (rule 60).
#[utoipa::path(post, path = "/api/media/{id}/analyze", responses((status = 201)))]
pub async fn analyze(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    ValidJson(v): ValidJson<Value>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let id = gate(&st, &a, Action::Update, id).await?;
    let opts: rescan::Analyze = from_value(v)?;
    let media = load_media(&st.db, id)
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(id))?;
    tracing::info!("Analyze requested for media #{id} \"{}\"", media.title);
    let st2 = st.clone();
    tokio::spawn(async move {
        if let Err(e) = rescan::analyze(&st2, id, opts).await {
            tracing::error!("Analyze of media #{id} failed: {e:?}");
        }
    });
    Ok((StatusCode::CREATED, Json(json!({"ok": true}))))
}
