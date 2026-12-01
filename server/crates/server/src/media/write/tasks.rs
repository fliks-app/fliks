//! `POST /api/media/:id/rescan` and `/analyze` (rules 59-61): enqueue a task, answered at once.
use super::gate;
use crate::media::service::already_running;
use crate::{
    http::{
        AppError,
        auth::{ApiAuthed, Authed, Caller},
        validate::{PathParams, ValidJson, from_value},
    },
    ingest::{load_media, rescan},
    state::AppState,
    tasks::{self, NewTask, Origin, Outcome, band, store::Entry},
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
    tracing::info!("Rescan requested for media #{id} \"{}\"", media.title);
    let subject = crate::events::Subject::media(id, &media.title, Some(media.media_type));
    let new = NewTask::new("Rescan")
        .media(id, None)
        .subject(json!(subject))
        .payload(json!({"mediaId": id, "force": force}))
        .priority(band::USER)
        .origin(Origin::manual(a.user_id()));
    let out = tasks::enqueue_as(&st, new, Entry::Route)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    if out.outcome == Outcome::Refused {
        return Err(already_running());
    }
    Ok((StatusCode::CREATED, Json(json!({"ok": true}))))
}

/// Two analyses of one media join (rule 60).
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
    if opts.any() {
        let subject = crate::events::Subject::media(id, &media.title, Some(media.media_type));
        let new = NewTask::new("Analyze")
            .media(id, None)
            .subject(json!(subject))
            .payload(json!({"mediaId": id, "options": opts}))
            .priority(band::USER)
            .origin(Origin::manual(a.user_id()));
        tasks::enqueue_as(&st, new, Entry::Route)
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;
    }
    Ok((StatusCode::CREATED, Json(json!({"ok": true}))))
}
