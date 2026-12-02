//! `GET /api/libraries/{id}/watch` and `POST /api/libraries/{id}/watch/confirm`.
use super::{service::Status, store};
use crate::{
    http::{AppError, auth::Authed, validate::PathParams},
    libraries::{accessible_library_ids, db::not_found},
    state::AppState,
};
use axum::{Json, extract::State};
use fliks_domain::acl::{Action, Subject};
use serde_json::{Value, json};

/// 404 for a library the caller cannot reach, like the library routes.
async fn library(
    st: &AppState,
    a: &Authed,
    id: PathParams<String>,
) -> Result<store::Lib, AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    let id = crate::libraries::routes::id_of(id)?;
    if !accessible_library_ids(&st.db, a).await?.contains(&id) {
        return Err(not_found(id));
    }
    store::library(st, id).await?.ok_or_else(|| not_found(id))
}

#[utoipa::path(get, path = "/api/libraries/{id}/watch", responses((status = 200)))]
pub async fn watch_status(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
) -> Result<Json<Value>, AppError> {
    let lib = library(&st, &a, id).await?;
    let folders: Vec<Value> = lib
        .folders
        .iter()
        .filter(|_| lib.mode != "off")
        .map(|f| {
            let status = st.watch.status(f.id).unwrap_or_else(Status::starting);
            let mut v = json!({"folderId": f.id, "path": f.path});
            if let (Some(o), Value::Object(s)) = (
                v.as_object_mut(),
                serde_json::to_value(status).unwrap_or_default(),
            ) {
                o.extend(s);
            }
            v
        })
        .collect();
    Ok(Json(
        json!({"mode": lib.mode, "userId": lib.user_id, "folders": folders}),
    ))
}

#[utoipa::path(post, path = "/api/libraries/{id}/watch/confirm", responses((status = 200)))]
pub async fn watch_confirm(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
) -> Result<Json<Value>, AppError> {
    let lib = library(&st, &a, id).await?;
    Ok(Json(json!({"confirmed": st.watch.confirm(lib.id)})))
}
