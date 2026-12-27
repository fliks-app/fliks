//! The progress of the caller (`abs.md` rules 17-18): `playback_states` of the audio items, as `MediaProgress`.
use super::{Abs, items, json, not_found};
use crate::{
    http::AppError,
    images::keys::Ring,
    libraries::Visibility,
    playback::{Watch, finish_context, record_watch, serialise},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    response::Response,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json as j};
use sqlx::PgPool;

fn progress_json(
    id: &str,
    user: i32,
    duration: f64,
    position: f64,
    completed: bool,
    played: DateTime<Utc>,
    started: DateTime<Utc>,
) -> Value {
    j!({
        "id": id, "userId": user.to_string(), "libraryItemId": id, "episodeId": null, "mediaItemId": id,
        "mediaItemType": "book", "duration": duration,
        "progress": if completed { 1.0 } else if duration > 0.0 { (position / duration).min(1.0) } else { 0.0 },
        "currentTime": position, "isFinished": completed, "hideFromContinueListening": false,
        "ebookLocation": null, "ebookProgress": null, "lastUpdate": played.timestamp_millis(),
        "startedAt": started.timestamp_millis(), "finishedAt": completed.then(|| played.timestamp_millis()),
    })
}

/// The progress an item row carries, when the caller has started it.
pub fn of_item(it: &items::Item, user: i32) -> Option<Value> {
    let (played, started) = it.played.zip(it.started)?;
    Some(progress_json(
        &it.id,
        user,
        it.duration,
        it.position.unwrap_or(0.0),
        it.completed.unwrap_or(false),
        played,
        started,
    ))
}

/// Every progress of the caller on an item they read.
pub async fn all(
    db: &PgPool,
    ring: &Ring,
    user: i32,
    vis: &Visibility,
) -> Result<Vec<Value>, sqlx::Error> {
    let q = items::Listing {
        progress: Some("started".into()),
        ..items::Listing::default()
    };
    Ok(items::list(db, ring, vis, user, &q)
        .await?
        .iter()
        .filter_map(|r| {
            let (played, started) = r.played.zip(r.started)?;
            Some(progress_json(
                &r.id,
                user,
                r.duration,
                r.position.unwrap_or(0.0),
                r.completed.unwrap_or(false),
                played,
                started,
            ))
        })
        .collect())
}

/// Records where the caller is in an item: the file holding `position` is the one the state names. Whether
/// the state was written (a replay older than the stored one is dropped).
pub async fn record(
    st: &AppState,
    user: i32,
    it: &items::Item,
    position: f64,
    duration: f64,
    at: Option<DateTime<Utc>>,
    external: bool,
) -> Result<bool, AppError> {
    let tracks = items::tracks(&st.db, it.item, it.version).await?;
    let Some(file) = tracks
        .iter()
        .rev()
        .find(|t| t.offset <= position)
        .or(tracks.first())
        .map(|t| t.file)
    else {
        return Ok(false);
    };
    let _one = serialise(user, it.item).await;
    let (family, last_chapter_start) = finish_context(&st.db, it.item, file).await?;
    let watch = Watch {
        position,
        duration,
        file,
        item: it.item,
        episode: None,
        client_played_at: at,
        family,
        last_chapter_start,
        progression: None,
        locator: None,
        clear_locator: false,
        external,
    };
    let saved = record_watch(&st.db, &st.hub, user, it.media, &watch).await?;
    Ok(saved.is_some_and(|s| s.written.is_some()))
}

pub async fn get_one(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    let found = items::find(&st.db, &ring, &c.vis, c.user(), &id).await?;
    let Some(p) = found.as_ref().and_then(|i| of_item(i, c.user())) else {
        return Ok(not_found());
    };
    Ok(json(p))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    current_time: Option<f64>,
    duration: Option<f64>,
    progress: Option<f64>,
    is_finished: Option<bool>,
}

pub async fn patch_one(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<String>,
    crate::http::validate::ValidJson(body): crate::http::validate::ValidJson<Patch>,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    let Some(it) = items::find(&st.db, &ring, &c.vis, c.user(), &id).await? else {
        return Ok(not_found());
    };
    let duration = body.duration.filter(|d| *d > 0.0).unwrap_or(it.duration);
    let position = if body.is_finished == Some(true) {
        duration
    } else {
        let kept = if it.completed == Some(true) {
            0.0
        } else {
            it.position.unwrap_or(0.0)
        };
        body.current_time
            .or(body.progress.map(|p| p * duration))
            .unwrap_or(kept)
    };
    record(
        &st,
        c.user(),
        &it,
        position.clamp(0.0, duration.max(0.0)),
        duration,
        None,
        true,
    )
    .await?;
    Ok(json(j!({})))
}

/// Forgets the caller's progress on an item, as ABS removes the row.
pub async fn reset(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    let Some(it) = items::find(&st.db, &ring, &c.vis, c.user(), &id).await? else {
        return Ok(not_found());
    };
    sqlx::query(r#"DELETE FROM playback_states WHERE "userId" = $1 AND "itemId" = $2"#)
        .bind(c.user())
        .bind(it.item)
        .execute(&st.db)
        .await?;
    Ok(json(j!({})))
}

pub async fn in_progress(State(st): State<AppState>, c: Abs) -> Result<Response, AppError> {
    let ring = st.image_keys.ring().await;
    let q = items::Listing {
        progress: Some("in-progress".into()),
        sort: "progress".into(),
        desc: true,
        limit: 25,
        ..items::Listing::default()
    };
    let rows = items::list(&st.db, &ring, &c.vis, c.user(), &q).await?;
    let list: Vec<Value> = rows
        .iter()
        .map(|r| {
            let mut v = items::item_json(r, None);
            v["progressLastUpdate"] = r
                .played
                .map_or(Value::Null, |p| p.timestamp_millis().into());
            v
        })
        .collect();
    Ok(json(j!({"libraryItems": list})))
}
