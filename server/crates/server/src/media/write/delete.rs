//! Media, file and library delete routes (rules 66, 75-77): the services are in `media::service`.
use super::gate;
use crate::{
    events::SseEvent,
    http::{AppError, auth::Authed, validate::PathParams},
    ingest::{MediaRow, fsx, load_media},
    libraries::folders,
    media::service::{delete_media_file, media_dirs_to_remove, remove_media},
    state::AppState,
};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use fliks_domain::acl::{Action, Subject};
use serde_json::{Value, json};
use std::collections::HashMap;

/// Takes the folders of a deleted library off disk, except one that is reserved or that another library covers.
async fn remove_library_folders(st: &AppState, user: i32, paths: Vec<String>) {
    for path in paths {
        match remove_library_folder(st, &path).await {
            Ok(()) => tracing::info!("Deleted library folder on disk: {path}"),
            Err(why) => {
                tracing::error!("Library folder \"{path}\" not deleted: {why}");
                // No media to name: clients only show the title.
                st.hub.emit_to_user(
                    user,
                    SseEvent::MediaFilesDeleteFailed {
                        media_id: 0,
                        title: path,
                    },
                );
            }
        }
    }
}

async fn remove_library_folder(st: &AppState, path: &str) -> Result<(), String> {
    if folders::reserved(path).await {
        return Err("reserved folder".into());
    }
    let mut c = st.db.acquire().await.map_err(|e| e.to_string())?;
    let other = folders::overlapping(&mut c, path, None, None)
        .await
        .map_err(|e| e.to_string())?;
    drop(c);
    if let Some((id, other)) = other {
        return Err(format!("overlaps \"{other}\" of library #{id}"));
    }
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || fsx::remove_library_dir(&path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

fn delete_failed(st: &AppState, user: i32, m: &MediaRow) {
    st.hub.emit_to_user(
        user,
        SseEvent::MediaFilesDeleteFailed {
            media_id: i64::from(m.id),
            title: m.title.clone(),
        },
    );
}

/// `DELETE /api/media/:id` (rule 66): the folder goes after the response, contained (rule 70).
#[utoipa::path(delete, path = "/api/media/{id}", responses((status = 200)))]
pub async fn remove(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<Json<Value>, AppError> {
    let id = gate(&st, &a, Action::Delete, id).await?;
    let guard = st.ingest.media.lock(id).await;
    let (media, left) = remove_media(&st, &guard, id).await?;
    let user = a.user.id;
    let st2 = st.clone();
    tokio::spawn(async move {
        let _guard = guard;
        let m = &media;
        for dir in media_dirs_to_remove(&st2, m, &left).await {
            match dir {
                Ok(d) => {
                    let path = d.dir.clone();
                    match tokio::task::spawn_blocking(move || d.remove()).await {
                        Ok(Ok(())) => {
                            tracing::info!("Deleted media folder on disk: {}", path.display())
                        }
                        Ok(Err(e)) => {
                            tracing::error!(
                                "Media file deletion failed: id={} title=\"{}\" path=\"{}\" error={e}",
                                m.id,
                                m.title,
                                path.display()
                            );
                            delete_failed(&st2, user, m);
                        }
                        Err(e) => tracing::error!("media folder removal task: {e}"),
                    }
                }
                Err(why) => {
                    tracing::warn!("Media #{} \"{}\": folder kept ({why})", m.id, m.title);
                    delete_failed(&st2, user, m);
                }
            }
        }
    });
    Ok(Json(json!({"ok": true})))
}

/// `DELETE /api/media/:id/files/:fileId` (rule 77): only the string `true` deletes on disk.
#[utoipa::path(delete, path = "/api/media/{id}/files/{fileId}", responses((status = 200)))]
pub async fn remove_file(
    State(st): State<AppState>,
    a: Authed,
    ids: Result<PathParams<(i32, i32)>, AppError>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<StatusCode, AppError> {
    a.require(Action::Delete, Subject::Media)?;
    let PathParams((id, file)) = ids?;
    let vis = crate::libraries::visibility(&st.db, &a).await?;
    crate::libraries::assert_media_accessible(&st.db, id, &vis).await?;
    let guard = st.ingest.media.lock(id).await;
    let media = load_media(&st.db, id)
        .await?
        .ok_or_else(|| crate::libraries::media_not_found(id))?;
    delete_media_file(
        &st,
        &media,
        file,
        q.get("deleteOnDisk").is_some_and(|v| v == "true"),
    )
    .await?;
    drop(guard);
    Ok(StatusCode::OK)
}

/// `DELETE /api/libraries/:id` (rules 75-76): every media row; only the string `true` in
/// `deleteFolders` takes the folders off disk, once the rows are gone. Not transactional.
#[utoipa::path(delete, path = "/api/libraries/{id}", responses((status = 200)))]
pub async fn remove_library(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<StatusCode, AppError> {
    a.require(Action::Manage, Subject::Settings)?;
    let delete_folders = q.get("deleteFolders").is_some_and(|v| v == "true");
    if delete_folders {
        a.require(Action::Delete, Subject::Media)?;
    }
    let PathParams(id) = id?;
    sqlx::query_scalar!("SELECT id FROM libraries WHERE id = $1", id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| AppError::not_found(format!("Library #{id} not found")))?;
    let _watch = st.watch.pause_library(&st, id).await;
    let ids = sqlx::query_scalar!(
        r#"SELECT id FROM media WHERE "libraryId" = $1 ORDER BY id"#,
        id
    )
    .fetch_all(&st.db)
    .await?;
    let mut n = 0;
    for m in ids {
        let guard = st.ingest.media.lock(m).await;
        let here =
            sqlx::query_scalar::<_, Option<i32>>(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
                .bind(m)
                .fetch_optional(&st.db)
                .await?
                .flatten();
        if here != Some(id) {
            continue;
        }
        remove_media(&st, &guard, m).await?;
        n += 1;
    }
    let paths = if delete_folders {
        sqlx::query_scalar::<_, String>(
            r#"SELECT path FROM library_folders WHERE "libraryId" = $1 ORDER BY position, id"#,
        )
        .bind(id)
        .fetch_all(&st.db)
        .await?
    } else {
        vec![]
    };
    sqlx::query!("DELETE FROM libraries WHERE id = $1", id)
        .execute(&st.db)
        .await?;
    st.hub.invalidate_scopes();
    tracing::info!(
        "Library #{id} deleted: {n} media row(s) removed, {}",
        if delete_folders {
            "folders to delete"
        } else {
            "files kept"
        }
    );
    if delete_folders {
        let user = a.user.id;
        tokio::spawn(async move { remove_library_folders(&st, user, paths).await });
    }
    Ok(StatusCode::OK)
}
