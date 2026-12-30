//! Live TV recordings (`livetv-recordings.md`): the row is the truth and `drive` makes the engine match it.
mod drive;
pub mod import;
pub mod retention;
pub mod routes;
pub(super) mod schedule;
#[cfg(test)]
mod tests;

use super::access::permissions;
use crate::{
    events::{Scope, SseEvent},
    http::{auth::Authed, json::iso_ms},
    libraries::{accessible_library_ids, library_ids_of},
    settings,
    state::AppState,
};
use axum::{
    Router,
    routing::{get, patch, post},
};
use chrono::{DateTime, Duration, Utc};
use fliks_domain::{
    acl::{Action, Subject},
    livetv::{
        access::{RESTRICTED_KEY, read_group_set},
        names::fold_group_key,
        recording_plan::Status,
    },
};
use serde::Serialize;
use sqlx::{FromRow, PgPool};
use std::collections::HashSet;

pub(super) use drive::{poke, spawn, synced};
pub(super) use schedule::sweep;

pub const PAD_BEFORE_KEY: &str = "livetv_recording_pad_before";
pub const PAD_AFTER_KEY: &str = "livetv_recording_pad_after";

/// Every column of `livetv_recordings`; `stagingDir` never leaves the server.
#[derive(Debug, Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Recording {
    pub id: i32,
    #[serde(with = "iso_ms")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    pub updated_at: DateTime<Utc>,
    pub channel_id: Option<i32>,
    pub channel_name: String,
    pub group_name: Option<String>,
    pub guide_channel_id: Option<String>,
    pub title: String,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    pub icon_url: Option<String>,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    pub series_key: String,
    pub episode_key: Option<String>,
    pub year: Option<i32>,
    pub media_type: String,
    #[serde(with = "iso_ms")]
    pub starts_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    pub ends_at: DateTime<Utc>,
    /// Minutes.
    pub pad_before: i32,
    pub pad_after: i32,
    pub restricted: bool,
    pub state: String,
    pub reason: Option<String>,
    pub library_id: Option<i32>,
    #[serde(skip)]
    pub staging_dir: Option<String>,
    pub bytes: i64,
    pub media_id: Option<i32>,
    pub media_file_id: Option<i32>,
}

impl Recording {
    pub fn active(&self) -> bool {
        matches!(self.state.as_str(), "scheduled" | "recording")
    }

    pub fn padded_end(&self) -> DateTime<Utc> {
        self.ends_at + Duration::minutes(i64::from(self.pad_after))
    }
}

pub async fn find(db: &PgPool, id: i32) -> sqlx::Result<Option<Recording>> {
    sqlx::query_as("SELECT * FROM livetv_recordings WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await
}

pub async fn active(db: &PgPool) -> sqlx::Result<Vec<Recording>> {
    sqlx::query_as(
        r#"SELECT * FROM livetv_recordings WHERE state IN ('scheduled', 'recording') ORDER BY "startsAt", id"#,
    )
    .fetch_all(db)
    .await
}

/// The library a recording lands in and its default folder; `None` when unset, gone or of another kind.
pub async fn library_for(
    db: &PgPool,
    restricted: bool,
    media_type: &str,
) -> sqlx::Result<Option<i32>> {
    let key = match (restricted, media_type) {
        (true, _) => "livetv_recording_restricted_library",
        (false, "movie") => "livetv_recording_movie_library",
        _ => "livetv_recording_series_library",
    };
    let Some(id) = settings::text(db, key)
        .await?
        .and_then(|v| v.parse::<i32>().ok())
    else {
        return Ok(None);
    };
    sqlx::query_scalar(
        r#"SELECT l.id FROM libraries l JOIN library_default_folders f ON f."libraryId" = l.id
           WHERE l.id = $1 AND l."mediaTypes" ? $2"#,
    )
    .bind(id)
    .bind(media_type)
    .fetch_optional(db)
    .await
}

/// Why a row has no library to land in.
fn no_library_reason(restricted: bool) -> &'static str {
    if restricted {
        "restricted"
    } else {
        "no_library"
    }
}

pub async fn restricted_groups(db: &PgPool) -> sqlx::Result<HashSet<String>> {
    let raw = settings::text(db, RESTRICTED_KEY).await?;
    Ok(read_group_set(raw.as_deref())
        .iter()
        .map(|g| fold_group_key(g))
        .collect())
}

pub fn is_restricted(groups: &HashSet<String>, group: Option<&str>) -> bool {
    group.is_some_and(|g| groups.contains(&fold_group_key(g)))
}

/// What a user may record now; `None` when gone, disabled or without `livetv.read`.
pub struct Owner {
    pub id: i32,
    pub denied: Vec<String>,
    pub libraries: Vec<i32>,
}

pub async fn owner(db: &PgPool, id: i32) -> sqlx::Result<Option<Owner>> {
    let Some(a) = Authed::load(db, id).await? else {
        return Ok(None);
    };
    if !a.perms.can(Action::Read, &Subject::LiveTvChannel) {
        return Ok(None);
    }
    Ok(Some(Owner {
        id,
        denied: super::access::denied_groups(db, id, &permissions(&a)).await?,
        libraries: library_ids_of(db, id, a.unlimited()).await?,
    }))
}

pub async fn padding(db: &PgPool) -> sqlx::Result<(i32, i32)> {
    let minutes = |v: i64| i32::try_from(v.clamp(0, MAX_PAD)).unwrap_or(0);
    Ok((
        minutes(super::sync::setting_int(db, PAD_BEFORE_KEY, 2).await?),
        minutes(super::sync::setting_int(db, PAD_AFTER_KEY, 5).await?),
    ))
}

pub const MAX_PAD: i64 = 240;

/// The planner's answer for one row, as the routes send it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub status: Status,
    #[serde(with = "iso_ms")]
    pub starts_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    pub ends_at: DateTime<Utc>,
    pub with: Vec<With>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct With {
    pub id: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(with = "iso_ms")]
    pub starts_at: DateTime<Utc>,
    #[serde(with = "iso_ms")]
    pub ends_at: DateTime<Utc>,
}

/// `GET /api/livetv/status`: whether the caller can record into each target.
pub async fn availability(st: &AppState, a: &Authed) -> sqlx::Result<serde_json::Value> {
    let open = accessible_library_ids(&st.db, a).await?;
    let state = |found: Option<i32>| match found {
        None => "unset",
        Some(l) if open.contains(&l) => "ok",
        Some(_) => "no_access",
    };
    let restricted = match library_for(&st.db, true, "series").await? {
        Some(l) => Some(l),
        None => library_for(&st.db, true, "movie").await?,
    };
    let new_flag: bool =
        sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM livetv_programs WHERE "isNew")"#)
            .fetch_one(&st.db)
            .await?;
    Ok(serde_json::json!({
        "newFlag": new_flag,
        "series": state(library_for(&st.db, false, "series").await?),
        "movie": state(library_for(&st.db, false, "movie").await?),
        "restricted": state(restricted),
    }))
}

/// Tells the clients the list moved and wakes the drive.
pub fn changed(st: &AppState) {
    st.hub
        .emit_scoped(Scope::LiveTv, SseEvent::LivetvRecordingsChanged {});
    poke(st);
}

#[derive(Default)]
pub struct Shared {
    /// One schedule write at a time: rules, reconcile, sweeps and requests.
    pub edit: tokio::sync::Mutex<()>,
    drive: drive::State,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/livetv/recordings",
            get(routes::list).post(routes::create),
        )
        .route(
            "/api/livetv/recordings/{id}",
            patch(routes::update).delete(routes::remove),
        )
        .route("/api/livetv/recordings/{id}/stop", post(routes::stop))
        .route("/api/livetv/recordings/{id}/retry", post(routes::retry))
        .route(
            "/api/livetv/recording-rules",
            get(routes::list_rules).post(routes::create_rule),
        )
        .route(
            "/api/livetv/recording-rules/{id}",
            patch(routes::update_rule).delete(routes::remove_rule),
        )
}

/// Tells the connections subscribed to it how a recording ended (rule D20).
pub async fn notify(st: &AppState, id: i32, completed: bool) -> sqlx::Result<()> {
    let Some(row) = find(&st.db, id).await? else {
        return Ok(());
    };
    let event = if completed {
        "livetv.recording_completed"
    } else {
        "livetv.recording_failed"
    };
    let payload = crate::notifications::payload!({
        "title": row.title,
        "subtitle": row.subtitle,
        "channelName": row.channel_name,
        "reason": row.reason,
    });
    crate::notifications::dispatch(&st.db, event, payload);
    Ok(())
}
