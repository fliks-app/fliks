//! Playback of a share (`shares.md` rules 31-36).
use crate::{
    access::share::{self, AnyShare, ShareAuthed, ShareViewer},
    auth_token::ShareScope,
    http::{
        AppError,
        validate::{PathParams, ValidJson},
    },
    state::AppState,
    sync::MutexExt,
};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{Arc, Mutex},
};
use tokio::sync::OwnedMutexGuard;
use utoipa::OpenApi;

const SESSIONS_PER_GUEST: usize = 3;

#[derive(OpenApi)]
#[openapi(paths(stream_token, cast_info, beat))]
pub struct Doc;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/share/stream-token", post(stream_token))
        .route("/api/share/cast-info", post(cast_info))
        .route("/api/share/sessions/{sid}/beat", put(beat))
}

/// What the running server remembers about shares; a restart forgets it.
#[derive(Clone, Default)]
pub struct Rooms {
    locks: Arc<Mutex<HashMap<i32, Arc<tokio::sync::Mutex<()>>>>>,
    page_jobs: Arc<Mutex<HashMap<i32, Arc<tokio::sync::Mutex<()>>>>>,
    /// Owner keys an admin stopped.
    stopped: Arc<Mutex<HashSet<String>>>,
}

impl Rooms {
    /// One opening, edit or ending of a share at a time.
    pub(super) async fn lock(&self, share: i32) -> OwnedMutexGuard<()> {
        lock_share(&self.locks, share).await
    }

    /// A share holds one comic page or EPUB job at a time, so a public link cannot take every slot.
    pub async fn page_job(&self, share: i32) -> OwnedMutexGuard<()> {
        lock_share(&self.page_jobs, share).await
    }

    pub fn is_stopped(&self, owner_key: &str) -> bool {
        self.stopped.lock_clean().contains(owner_key)
    }
}

async fn lock_share(
    locks: &Mutex<HashMap<i32, Arc<tokio::sync::Mutex<()>>>>,
    share: i32,
) -> OwnedMutexGuard<()> {
    let room = {
        let mut locks = locks.lock_clean();
        // A guard and a waiter each hold a clone: the rest is nobody's.
        locks.retain(|_, l| Arc::strong_count(l) > 1);
        locks.entry(share).or_default().clone()
    };
    room.lock_owned().await
}

fn prefix(share: i32) -> String {
    format!("share-{share}-")
}

/// The share of a guest's owner key; `None` for an account's.
pub fn share_of(owner_key: &str) -> Option<i32> {
    let (share, _) = owner_key.strip_prefix("share-")?.split_once('-')?;
    share.parse().ok()
}

/// Lets `v` open a session on `file`; the share stays locked until the caller has registered it.
pub async fn admit(
    st: &AppState,
    v: &ShareViewer,
    file: i32,
) -> Result<OwnedMutexGuard<()>, AppError> {
    let room = st.rooms.lock(v.share.id).await;
    // Read again: an open queued behind a change of the share must see it.
    let share = share::load(&st.db, v.share.id, &v.share.stamp, v.share.member)
        .await?
        .ok_or_else(|| AppError::bare(StatusCode::UNAUTHORIZED))?;
    if !share.covers_file(&st.db, file).await? {
        return Err(AppError::not_found(format!("MediaFile #{file} not found")));
    }
    let key = v.owner_key();
    if st.rooms.is_stopped(&key) {
        return Err(AppError::coded(
            StatusCode::CONFLICT,
            "share_stopped",
            json!({}),
        ));
    }
    let prefix = prefix(share.id);
    let watching: HashSet<String> = st
        .presence
        .list()
        .into_iter()
        .map(|l| l.owner_key)
        .filter(|k| k.starts_with(&prefix))
        .collect();
    let limit = share.max_viewers;
    if !watching.contains(&key) && watching.len() >= usize::try_from(limit).unwrap_or(0) {
        return Err(AppError::coded(
            StatusCode::CONFLICT,
            "share_at_capacity",
            json!({ "limit": limit }),
        ));
    }
    Ok(room)
}

/// Ends the oldest sessions of a guest past the cap; `replaced` is already ending.
pub async fn trim(st: &AppState, owner_key: &str, replaced: Option<&str>) {
    let mine: Vec<String> = st
        .presence
        .list()
        .into_iter()
        .filter(|l| l.owner_key == owner_key && Some(l.session_id.as_str()) != replaced)
        .map(|l| l.session_id)
        .collect();
    for sid in &mine[..mine.len().saturating_sub(SESSIONS_PER_GUEST)] {
        end(st, sid).await;
    }
}

async fn end(st: &AppState, sid: &str) {
    if let Some(s) = st.presence.stop(sid) {
        st.qoe.end_session(&s.session_id).await;
    }
    if st.engine.runtime()
        && let Err(e) = st.engine.delete_session(sid, None).await
    {
        tracing::warn!("engine session {sid} not deleted: {e}");
    }
}

/// Ends the sessions of the guests `of` picks, and drops what the engine cached for them.
async fn end_guests(st: &AppState, of: impl Fn(&str) -> bool) {
    let mut owners = BTreeSet::new();
    for l in st.presence.list() {
        if of(&l.owner_key) {
            end(st, &l.session_id).await;
            owners.insert(l.owner_key);
        }
    }
    for owner in &owners {
        st.engine.revoke_key(owner).await;
    }
}

/// Ends every live guest of `share`: deleted, new link or password, shorter expiry, removed target or member.
pub async fn revoke_share(st: &AppState, share: i32) {
    let st = st.clone();
    // Its own task: a caller that hangs up must not leave the guests running.
    let ended = tokio::spawn(async move {
        let _room = st.rooms.lock(share).await;
        let prefix = prefix(share);
        end_guests(&st, |k| k.starts_with(&prefix)).await;
    });
    if let Err(e) = ended.await {
        tracing::error!("share {share}: revoke failed: {e}");
    }
}

/// The admin stop of one guest, who stays refused until the server restarts.
pub async fn stop_guest(st: &AppState, share: i32, owner_key: &str) {
    // Marked before the lock: opens already queued fail in `admit` instead of starting.
    st.rooms.stopped.lock_clean().insert(owner_key.to_owned());
    let _room = st.rooms.lock(share).await;
    end_guests(st, |k| k == owner_key).await;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FileBody {
    media_file_id: u32,
}

/// A token bound to the covered file `file`, for `scope`.
async fn bound_token(
    st: &AppState,
    v: &ShareViewer,
    file: u32,
    scope: ShareScope,
) -> Result<crate::auth_token::Signed, AppError> {
    let covered = match i32::try_from(file) {
        Ok(id) => v.share.covers_file(&st.db, id).await?,
        Err(_) => false,
    };
    if !covered {
        return Err(AppError::not_found(format!("MediaFile #{file} not found")));
    }
    v.share.token(st, &v.guest, Some((file, scope)))
}

#[utoipa::path(post, path = "/api/share/stream-token", responses((status = 201)))]
pub(super) async fn stream_token(
    State(st): State<AppState>,
    ShareAuthed(v): ShareAuthed,
    ValidJson(body): ValidJson<FileBody>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let t = bound_token(&st, &v, body.media_file_id, ShareScope::Stream).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"streamToken": t.token, "expiresAt": t.exp * 1000})),
    ))
}

#[utoipa::path(post, path = "/api/share/cast-info", responses((status = 201)))]
pub(super) async fn cast_info(
    State(st): State<AppState>,
    ShareAuthed(v): ShareAuthed,
    headers: HeaderMap,
    ValidJson(body): ValidJson<FileBody>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let t = bound_token(&st, &v, body.media_file_id, ShareScope::Cast).await?;
    let base = crate::http::public_base(&st, &headers).await;
    Ok((
        StatusCode::CREATED,
        Json(json!({"token": t.token, "streamBaseUrl": base})),
    ))
}

#[utoipa::path(put, path = "/api/share/sessions/{sid}/beat", responses((status = 200), (status = 403)))]
pub(super) async fn beat(
    State(st): State<AppState>,
    AnyShare(v): AnyShare,
    PathParams(sid): PathParams<String>,
    ValidJson(body): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    if let (Some(file), Some(live)) = (v.bound_file, st.presence.peek(&sid))
        && live.media_file_id != file
    {
        return Err(AppError::forbidden("Not your session"));
    }
    let lost = crate::playback::guest_beat(&st, &v.owner_key(), &sid, &body).await?;
    Ok(Json(match lost {
        true => json!({"sessionLost": true}),
        false => json!({}),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_lock_is_kept_only_while_held() {
        let rooms = Rooms::default();
        drop(rooms.lock(1).await);
        let _two = rooms.lock(2).await;
        let _three = rooms.lock(3).await;
        let kept = rooms.locks.lock_clean();
        assert!(!kept.contains_key(&1) && kept.len() == 2);
    }
}
