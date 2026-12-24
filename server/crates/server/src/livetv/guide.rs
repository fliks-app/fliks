//! The guide (`livetv-guide.md`): guide source CRUD, the streamed XMLTV sync, the match report and the
//! user reads (`on-now`, `guide`, `programs/:id`, `search`).
use super::{
    admin,
    dto::{Body, Opt},
    feed::{self, Item},
    lineup,
    model::{GUIDE_SOURCE_COLS, GuideSource, SOURCE_COLS, Source},
    net::{self, Identity, Opts, Validators},
    sync::{SyncError, accepted, enqueue, enqueue_task, find_source, setting_int, wants_async},
};
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson, int_param},
    },
    jobs::Command,
    state::AppState,
    tasks,
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Duration, Utc};
use fliks_domain::livetv::{
    guide::{self as matching, Candidate, Matchable},
    xmltv::Options as XmltvOptions,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};

/// A programme without a `stop` is assumed to fill a half-hour slot.
const DEFAULT_PROGRAMME_MINUTES: i64 = 30;
const CHUNK: usize = 1000;
const I32: std::ops::RangeInclusive<i64> = i32::MIN as i64..=i32::MAX as i64;

fn not_found(id: i32) -> AppError {
    AppError::not_found(format!("Guide source #{id} not found"))
}

async fn find(db: &PgPool, id: i32) -> sqlx::Result<Option<GuideSource>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GUIDE_SOURCE_COLS} FROM livetv_guide_sources WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(db)
    .await
}

#[utoipa::path(get, path = "/api/livetv/admin/guide-sources", responses((status = 200)))]
pub async fn list(
    State(st): State<AppState>,
    a: Authed,
) -> Result<Json<Vec<GuideSource>>, AppError> {
    admin(&a)?;
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {GUIDE_SOURCE_COLS} FROM livetv_guide_sources ORDER BY name, id"
        )))
        .fetch_all(&st.db)
        .await?,
    ))
}

fn http_url(s: &str) -> bool {
    lineup::is_fetchable_url(s)
}

/// What the merged row of a create or an update must satisfy.
fn row_errors(
    url: &Option<String>,
    interval: i64,
    offset: i64,
    language: &Option<String>,
    priority: i64,
) -> Vec<String> {
    let mut out = vec![];
    if url
        .as_deref()
        .is_some_and(|u| !u.is_empty() && !http_url(u))
    {
        out.push("url must be a URL address".to_owned());
    }
    if interval < 1 {
        out.push("refreshIntervalHours must not be less than 1".into());
    }
    if !(-1440..=1440).contains(&offset) {
        out.push("timezoneOffsetMinutes must be between -1440 and 1440".into());
    }
    if language.as_deref().is_some_and(|l| l.chars().count() > 16) {
        out.push("language must be shorter than or equal to 16 characters".into());
    }
    for (key, n) in [("refreshIntervalHours", interval), ("priority", priority)] {
        if !I32.contains(&n) {
            out.push(format!("{key} must be a 32-bit integer"));
        }
    }
    out
}

/// What `kind` needs, reported only for the fields the payload sets (a stored row is never re-judged).
fn link_errors(
    kind: Option<&str>,
    url: Option<&str>,
    source_id: Option<i64>,
    sets: [bool; 3],
) -> Vec<String> {
    let [kind_set, url_set, source_set] = sets;
    let mut out = vec![];
    if kind == Some("xmltv") && (kind_set || url_set) && url.is_none_or(|u| u.trim().is_empty()) {
        out.push("url must be set when kind is xmltv".to_owned());
    }
    if kind == Some("source") && (kind_set || source_set) && source_id.is_none() {
        out.push("sourceId must be set when kind is source".to_owned());
    }
    out
}

async fn source_exists(db: &PgPool, id: i64) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM livetv_sources WHERE id = $1)")
        .bind(i32::try_from(id).unwrap_or(-1))
        .fetch_one(db)
        .await
}

#[utoipa::path(post, path = "/api/livetv/admin/guide-sources", responses((status = 201)))]
pub async fn create(
    State(st): State<AppState>,
    a: Authed,
    ValidJson(body): ValidJson<Value>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    admin(&a)?;
    let mut b = Body::new(
        &body,
        &[
            "name",
            "kind",
            "url",
            "sourceId",
            "refreshIntervalHours",
            "timezoneOffsetMinutes",
            "language",
            "priority",
            "enabled",
        ],
    );
    let name = b.string("name");
    let kind = b.one_of("kind", &["xmltv", "source"]);
    let url = b.opt_url("url", http_url);
    let source_id = b.opt_int("sourceId", None);
    let interval = b.opt_int("refreshIntervalHours", None);
    let offset = b.opt_int("timezoneOffsetMinutes", None);
    let language = b.opt_string("language");
    let priority = b.opt_int("priority", None);
    let enabled = b.opt_bool("enabled");
    let merged = row_errors(
        &url.clone().val(),
        interval.clone().val().unwrap_or(12),
        offset.clone().val().unwrap_or(0),
        &language.clone().val(),
        priority.clone().val().unwrap_or(0),
    );
    b.errors.extend(merged);
    b.errors.extend(link_errors(
        kind.as_deref(),
        url.clone().val().as_deref(),
        source_id.clone().val(),
        [true; 3],
    ));
    if let Some(id) = source_id.clone().val()
        && !source_exists(&st.db, id).await?
    {
        b.reject("sourceId must belong to an existing live TV source");
    }
    reject_nulls(
        &mut b,
        &[
            ("refreshIntervalHours", &interval),
            ("timezoneOffsetMinutes", &offset),
            ("priority", &priority),
        ],
    );
    if enabled == Opt::Null {
        b.reject("enabled must be a boolean value");
    }
    b.finish()?;
    let row: GuideSource = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO livetv_guide_sources (name, kind, url, "sourceId", "refreshIntervalHours", "timezoneOffsetMinutes", language, priority, enabled)
           VALUES ($1, $2, $3, $4, COALESCE($5, 12), COALESCE($6, 0), $7, COALESCE($8, 0), COALESCE($9, true))
           RETURNING {GUIDE_SOURCE_COLS}"#
    )))
    .bind(name)
    .bind(kind)
    .bind(url.val())
    .bind(source_id.clone().val().map(|n| n as i32))
    .bind(interval.val().map(|n| n as i32))
    .bind(offset.val().map(|n| n as i32))
    .bind(language.val())
    .bind(priority.val().map(|n| n as i32))
    .bind(enabled.val())
    .fetch_one(&st.db)
    .await?;
    let mut v = serde_json::to_value(&row).expect("guide source");
    v["source"] = source_id.val().map_or(Value::Null, |id| json!({"id": id}));
    Ok((StatusCode::CREATED, Json(v)))
}

fn reject_nulls(b: &mut Body, fields: &[(&str, &Opt<i64>)]) {
    for (key, v) in fields {
        if **v == Opt::Null {
            b.reject(format!("{key} must be an integer number"));
        }
    }
}

#[utoipa::path(patch, path = "/api/livetv/admin/guide-sources/{id}", responses((status = 200)))]
pub async fn update(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
    ValidJson(body): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    admin(&a)?;
    let id = int_param(&id.0)?;
    let mut b = Body::new(
        &body,
        &[
            "name",
            "kind",
            "url",
            "sourceId",
            "refreshIntervalHours",
            "timezoneOffsetMinutes",
            "language",
            "priority",
            "enabled",
        ],
    );
    let name = b.opt_string("name");
    let kind = b.opt_one_of("kind", &["xmltv", "source"]);
    let url = b.opt_string("url");
    let source_id = b.opt_int("sourceId", None);
    let interval = b.opt_int("refreshIntervalHours", None);
    let offset = b.opt_int("timezoneOffsetMinutes", None);
    let language = b.opt_string("language");
    let priority = b.opt_int("priority", None);
    let enabled = b.opt_bool("enabled");
    // A null on a NOT NULL column is a 400.
    for (key, null) in [
        ("name", name == Opt::Null),
        ("kind", kind == Opt::Null),
        ("enabled", enabled == Opt::Null),
    ] {
        if null {
            b.reject(format!("{key} must not be null"));
        }
    }
    reject_nulls(
        &mut b,
        &[
            ("refreshIntervalHours", &interval),
            ("timezoneOffsetMinutes", &offset),
            ("priority", &priority),
        ],
    );
    b.finish()?;
    let stored = find(&st.db, id).await?.ok_or_else(|| not_found(id))?;
    let mut errors = row_errors(
        &url.clone().val().or(stored.url.clone()),
        interval
            .clone()
            .val()
            .unwrap_or(i64::from(stored.refresh_interval_hours)),
        offset
            .clone()
            .val()
            .unwrap_or(i64::from(stored.timezone_offset_minutes)),
        &language.clone().val().or(stored.language.clone()),
        priority.clone().val().unwrap_or(i64::from(stored.priority)),
    );
    let kind_now = kind.clone().val().unwrap_or(stored.kind.clone());
    let url_now = if url.present() {
        url.clone().val()
    } else {
        stored.url.clone()
    };
    let source_now = if source_id.present() {
        source_id.clone().val()
    } else {
        stored.source_id.map(i64::from)
    };
    errors.extend(link_errors(
        Some(&kind_now),
        url_now.as_deref(),
        source_now,
        [kind.present(), url.present(), source_id.present()],
    ));
    if let Some(sid) = source_id.clone().val()
        && !source_exists(&st.db, sid).await?
    {
        errors.push("sourceId must belong to an existing live TV source".into());
    }
    if !errors.is_empty() {
        return Err(AppError::bad_request(errors));
    }
    // Loaded before the save: the answer's nested source is the parent as it was.
    let parent: Option<Source> = match stored.source_id {
        Some(pid) => {
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT {SOURCE_COLS} FROM livetv_sources WHERE id = $1"
            )))
            .bind(pid)
            .fetch_optional(&st.db)
            .await?
        }
        None => None,
    };
    // A value that really changes invalidates the validators of the last read.
    let changed = kind.clone().val().is_some_and(|k| k != stored.kind)
        || (url.present() && url.clone().val() != stored.url)
        || (source_id.present() && source_id.clone().val().map(|n| n as i32) != stored.source_id)
        || offset
            .clone()
            .val()
            .is_some_and(|n| n != i64::from(stored.timezone_offset_minutes))
        || (language.present() && language.clone().val() != stored.language);
    let saved: GuideSource = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"UPDATE livetv_guide_sources SET name = COALESCE($2, name), kind = COALESCE($3, kind),
             url = CASE WHEN $4 THEN $5 ELSE url END, "sourceId" = CASE WHEN $6 THEN $7 ELSE "sourceId" END,
             "refreshIntervalHours" = COALESCE($8, "refreshIntervalHours"),
             "timezoneOffsetMinutes" = COALESCE($9, "timezoneOffsetMinutes"),
             language = CASE WHEN $10 THEN $11 ELSE language END, priority = COALESCE($12, priority),
             enabled = COALESCE($13, enabled),
             etag = CASE WHEN $14 THEN NULL ELSE etag END,
             "lastModified" = CASE WHEN $14 THEN NULL ELSE "lastModified" END
           WHERE id = $1 RETURNING {GUIDE_SOURCE_COLS}"#
    )))
    .bind(id)
    .bind(name.val())
    .bind(kind.val())
    .bind(url.present())
    .bind(url.val())
    .bind(source_id.present())
    .bind(source_id.clone().val().map(|n| n as i32))
    .bind(interval.val().map(|n| n as i32))
    .bind(offset.val().map(|n| n as i32))
    .bind(language.present())
    .bind(language.val())
    .bind(priority.val().map(|n| n as i32))
    .bind(enabled.val())
    .bind(changed)
    .fetch_one(&st.db)
    .await?;
    let mut v = serde_json::to_value(&saved).expect("guide source");
    v["source"] = if source_id.present() {
        source_id.val().map_or(Value::Null, |n| json!({"id": n}))
    } else {
        parent.map_or(Value::Null, |p| serde_json::to_value(p).expect("source"))
    };
    Ok(Json(v))
}

#[utoipa::path(delete, path = "/api/livetv/admin/guide-sources/{id}", responses((status = 200)))]
pub async fn remove(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
) -> Result<StatusCode, AppError> {
    admin(&a)?;
    let id = int_param(&id.0)?;
    let done = sqlx::query("DELETE FROM livetv_guide_sources WHERE id = $1")
        .bind(id)
        .execute(&st.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(not_found(id));
    }
    super::recordings::schedule::guide_changed(&st).await;
    Ok(StatusCode::OK)
}

// ---- sync ---------------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GuideSyncResult {
    pub ok: bool,
    pub program_count: usize,
    pub channels_touched: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Runs as a task and waits for its end; a sync already queued or running for the source is `Running`.
pub async fn sync(st: &AppState, id: i32) -> Result<GuideSyncResult, SyncError> {
    find(&st.db, id).await?.ok_or(SyncError::NotFound(id))?;
    let task = enqueue_task(
        st,
        "LiveTvGuideSync",
        json!({"guideSourceId": id}),
        true,
        false,
    )
    .await?;
    let ended = tasks::wait_for(st, task)
        .await
        .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
    Ok(match (ended.state, &ended.result) {
        (tasks::TaskState::Done, Some(r)) => {
            serde_json::from_value(r.clone()).unwrap_or_else(|_| failed(String::new()))
        }
        _ => failed(
            ended
                .error
                .as_ref()
                .and_then(|e| e["key"].as_str())
                .unwrap_or_default()
                .to_owned(),
        ),
    })
}

fn failed(error: String) -> GuideSyncResult {
    GuideSyncResult {
        ok: false,
        program_count: 0,
        channels_touched: 0,
        error: Some(error),
    }
}

/// The async twin of `sync`: the queued row of a sync that runs on.
pub async fn start(st: &AppState, id: i32) -> Result<Command, SyncError> {
    find(&st.db, id).await?.ok_or(SyncError::NotFound(id))?;
    enqueue(st, "LiveTvGuideSync", json!({"guideSourceId": id}), true).await
}

/// The task body: a sync that ended `ok:false` is a failed task.
pub async fn task_body(st: &AppState, id: i32) -> Result<Option<Value>, String> {
    match run_claimed(st, id).await {
        Ok(r) if r.ok => Ok(serde_json::to_value(r).ok()),
        Ok(r) => Err(r.error.unwrap_or_default()),
        Err(e) => Err(format!("{e:?}")),
    }
}

async fn run_claimed(st: &AppState, id: i32) -> Result<GuideSyncResult, SyncError> {
    let source = find(&st.db, id).await?.ok_or(SyncError::NotFound(id))?;
    match run(st, &source).await {
        Ok(r) => {
            super::recordings::schedule::guide_changed(st).await;
            Ok(r)
        }
        Err(message) => {
            sqlx::query(r#"UPDATE livetv_guide_sources SET "lastSyncAt" = now(), "lastSyncStatus" = 'error', "lastSyncError" = $2 WHERE id = $1"#)
                .bind(id)
                .bind(&message)
                .execute(&st.db)
                .await?;
            tracing::warn!("Guide sync #{id} failed: {message}");
            Ok(failed(message))
        }
    }
}

#[utoipa::path(post, path = "/api/livetv/admin/guide-sources/{id}/sync", responses((status = 201), (status = 202), (status = 409)))]
pub async fn sync_route(
    State(st): State<AppState>,
    a: Authed,
    headers: HeaderMap,
    id: PathParams<String>,
) -> Result<Response, AppError> {
    admin(&a)?;
    let id = int_param(&id.0)?;
    let done = if wants_async(&headers) {
        start(&st, id).await.map(accepted)
    } else {
        sync(&st, id)
            .await
            .map(|r| (StatusCode::CREATED, Json(r)).into_response())
    };
    done.map_err(|e| match e {
        SyncError::Running => AppError::conflict("errors.already_running"),
        SyncError::NotFound(id) => not_found(id),
        SyncError::Db(e) => e.into(),
    })
}

/// The feed url of a guide source: its own, or its parent source's guide (rule 9).
async fn feed_url(db: &PgPool, g: &GuideSource) -> Result<(String, bool, Option<Source>), String> {
    if g.kind == "xmltv" {
        let url = g
            .url
            .clone()
            .filter(|u| !u.is_empty())
            .ok_or("Guide source has no URL")?;
        return Ok((url, false, None));
    }
    let sid = g
        .source_id
        .ok_or("Guide source has no parent Live TV source")?;
    let parent = find_source(db, sid)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Live TV source #{sid} not found"))?;
    let (url, vetted) = lineup::guide_url(&parent).await?;
    Ok((url, vetted, Some(parent)))
}

#[derive(sqlx::FromRow)]
struct ChannelMatchRow {
    id: i32,
    name: String,
    enabled: bool,
    #[sqlx(rename = "guideChannelId")]
    guide_channel_id: Option<String>,
    #[sqlx(rename = "guideMatchKind")]
    guide_match_kind: Option<String>,
}

/// Persists the feed's channels, matches the lineup against every enabled feed's channels (by priority) and
/// answers which guide ids are wanted: those of enabled channels (rule 33).
async fn match_pass(
    db: &PgPool,
    guide_source_id: i32,
    feed: &[fliks_domain::livetv::xmltv::Channel],
) -> Result<HashSet<String>, String> {
    let e = |e: sqlx::Error| e.to_string();
    let mut tx = db.begin().await.map_err(e)?;
    sqlx::query(r#"DELETE FROM livetv_guide_channels WHERE "guideSourceId" = $1"#)
        .bind(guide_source_id)
        .execute(&mut *tx)
        .await
        .map_err(e)?;
    if !feed.is_empty() {
        sqlx::query(
            r#"INSERT INTO livetv_guide_channels ("guideSourceId", "channelId", "displayNames", "iconUrl")
               SELECT $1, t.id, t.names, t.icon FROM UNNEST($2::text[], $3::jsonb[], $4::text[]) AS t(id, names, icon)"#,
        )
        .bind(guide_source_id)
        .bind(feed.iter().map(|c| c.id.clone()).collect::<Vec<_>>())
        .bind(feed.iter().map(|c| json!(c.display_names)).collect::<Vec<_>>())
        .bind(feed.iter().map(|c| c.icon_url.clone()).collect::<Vec<_>>())
        .execute(&mut *tx)
        .await
        .map_err(e)?;
    }
    tx.commit().await.map_err(e)?;
    let channels: Vec<ChannelMatchRow> = sqlx::query_as(
        r#"SELECT id, name, enabled, "guideChannelId", "guideMatchKind" FROM livetv_channels ORDER BY id"#,
    )
    .fetch_all(db)
    .await
    .map_err(e)?;
    let matchable: Vec<Matchable> = channels
        .iter()
        .map(|c| Matchable {
            id: c.id,
            name: c.name.clone(),
            guide_channel_id: c.guide_channel_id.clone(),
            guide_match_kind: c.guide_match_kind.clone(),
        })
        .collect();
    let union: Vec<(String, sqlx::types::Json<Vec<String>>)> = sqlx::query_as(
        r#"SELECT gc."channelId", gc."displayNames" FROM livetv_guide_channels gc
           JOIN livetv_guide_sources gs ON gs.id = gc."guideSourceId"
           WHERE gs.enabled OR gs.id = $1 ORDER BY gs.priority DESC, gs.id, gc.id"#,
    )
    .bind(guide_source_id)
    .fetch_all(db)
    .await
    .map_err(e)?;
    let candidates: Vec<Candidate> = union
        .into_iter()
        .map(|(id, names)| Candidate {
            id,
            display_names: names.0,
        })
        .collect();
    let report = matching::match_guide_channels(&matchable, &candidates);
    if !report.assignments.is_empty() {
        sqlx::query(
            r#"UPDATE livetv_channels c SET "guideChannelId" = t.guide, "guideMatchKind" = t.kind
               FROM UNNEST($1::int[], $2::text[], $3::text[]) AS t(id, guide, kind) WHERE c.id = t.id"#,
        )
        .bind(report.assignments.iter().map(|a| a.channel_id).collect::<Vec<_>>())
        .bind(report.assignments.iter().map(|a| a.guide_channel_id.clone()).collect::<Vec<_>>())
        .bind(report.assignments.iter().map(|a| a.kind.as_str()).collect::<Vec<_>>())
        .execute(db)
        .await
        .map_err(e)?;
    }
    let assigned: HashMap<i32, &str> = report
        .assignments
        .iter()
        .map(|a| (a.channel_id, a.guide_channel_id.as_str()))
        .collect();
    let wanted = channels
        .iter()
        .filter(|c| c.enabled)
        .filter_map(|c| {
            assigned
                .get(&c.id)
                .map(|g| (*g).to_owned())
                .or(c.guide_channel_id.clone())
        })
        .filter(|g| !g.is_empty())
        .collect();
    Ok(wanted)
}

type Row = Box<fliks_domain::livetv::xmltv::Programme>;
/// An accepted programme with its end: `None` until the swap derives it from the next start.
type Accepted = (Row, Option<DateTime<Utc>>);

/// The connection-local table the feed streams into; the swap into `livetv_programs` is one short transaction.
const STAGE: &str = "livetv_programs_stage";

/// Inserts one chunk of accepted programmes (`INSERT ... SELECT FROM UNNEST`) into the stage.
async fn insert_chunk(
    conn: &mut sqlx::PgConnection,
    guide_source_id: i32,
    rows: &[Accepted],
) -> sqlx::Result<()> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO {STAGE} ("guideSourceId", "guideChannelId", "startsAt", "endsAt", title, subtitle, description,
             categories, "iconUrl", "seasonNumber", "episodeNumber", "seriesId", "isNew", "isLive", rating, year)
           SELECT $1, t.channel, t.starts, t.ends, t.title, t.subtitle, t.descr, t.categories, t.icon, t.season, t.episode,
                  t.series, t.is_new, t.is_live, t.rating, t.year
           FROM UNNEST($2::text[], $3::timestamptz[], $4::timestamptz[], $5::text[], $6::text[], $7::text[], $8::jsonb[],
                       $9::text[], $10::int[], $11::int[], $12::text[], $13::bool[], $14::bool[], $15::text[], $16::int[])
                AS t(channel, starts, ends, title, subtitle, descr, categories, icon, season, episode, series, is_new, is_live, rating, year)"#
    )))
    .bind(guide_source_id)
    .bind(rows.iter().map(|r| r.0.channel_id.clone()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.starts_at).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.1).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.title.clone()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.subtitle.clone()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.description.clone()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| json!(r.0.categories)).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.icon_url.clone()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.season_number).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.episode_number).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.series_id.clone()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.is_new).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.is_live).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.rating.clone()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.0.year).collect::<Vec<_>>())
    .execute(conn)
    .await
    .map(drop)
}

async fn run(st: &AppState, g: &GuideSource) -> Result<GuideSyncResult, String> {
    let db = &st.db;
    let dberr = |e: sqlx::Error| e.to_string();
    let (url, vetted, parent) = feed_url(db, g).await?;
    let past = setting_int(db, "livetv_guide_days_past", 2)
        .await
        .map_err(dberr)?;
    let future = setting_int(db, "livetv_guide_days_future", 7)
        .await
        .map_err(dberr)?;
    let now = Utc::now();
    let (window_start, window_end) = (now - Duration::days(past), now + Duration::days(future));
    let identity = Identity {
        user_agent: parent.as_ref().and_then(|p| p.user_agent.as_deref()),
        referer: parent.as_ref().and_then(|p| p.referer.as_deref()),
    };
    let validators = Validators {
        etag: g.etag.as_deref(),
        last_modified: g.last_modified.as_deref(),
    };
    let reply = net::get(&url, &identity, &validators, Opts::GUIDE.vetted(vetted)).await?;
    if reply.not_modified() {
        sqlx::query(r#"UPDATE livetv_guide_sources SET "lastSyncAt" = now(), "lastSyncStatus" = 'ok', "lastSyncError" = NULL WHERE id = $1"#)
            .bind(g.id)
            .execute(db)
            .await
            .map_err(dberr)?;
        tracing::info!("Guide sync \"{}\": not modified, nothing to do", g.name);
        return Ok(GuideSyncResult {
            ok: true,
            program_count: g.program_count as usize,
            channels_touched: 0,
            error: None,
        });
    }
    let (etag, last_modified) = reply.validators();
    let opts = XmltvOptions {
        offset_minutes: g.timezone_offset_minutes,
        language: g.language.clone().filter(|l| !l.is_empty()),
        ..XmltvOptions::default()
    };
    let idle = Opts::GUIDE.idle;
    let target = net::target_of(reply.response.url());
    let (mut items, reader) = feed::start(reply.response, opts, net::MAX_BODY, move |e| {
        net::describe(e, idle, &target)
    });
    let mut channels: Vec<fliks_domain::livetv::xmltv::Channel> = vec![];
    let mut touched: HashSet<String> = HashSet::new();
    let (mut accepted, mut chunk): (usize, Vec<Accepted>) = (0, vec![]);
    let mut stage: Option<sqlx::pool::PoolConnection<sqlx::Postgres>> = None;
    let streamed: Result<(), String> = async {
        while let Some(item) = items.recv().await {
            match item {
                Item::Channel(c) => {
                    // A repeated channel id keeps its first occurrence.
                    if !channels.iter().any(|x| x.id == c.id) {
                        channels.push(c);
                    }
                }
                Item::ChannelsDone {
                    programmes_follow,
                    wanted,
                } => {
                    if channels.is_empty() && !programmes_follow {
                        return Err("empty guide feed".into());
                    }
                    let ids = match_pass(db, g.id, &channels).await?;
                    let _ = wanted.send(std::sync::Arc::new(ids));
                }
                Item::Programme(p) => {
                    let default_end = p.starts_at + Duration::minutes(DEFAULT_PROGRAMME_MINUTES);
                    if p.starts_at >= window_end || p.ends_at.unwrap_or(default_end) <= window_start
                    {
                        continue;
                    }
                    touched.insert(p.channel_id.clone());
                    accepted += 1;
                    let ends = p.ends_at;
                    chunk.push((p, ends));
                    if chunk.len() >= CHUNK {
                        flush(db, &mut stage, g.id, &mut chunk).await?;
                    }
                }
            }
        }
        reader
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        flush(db, &mut stage, g.id, &mut chunk).await
    }
    .await;
    let swapped = match (streamed, stage.as_mut()) {
        (Ok(()), Some(conn)) => swap(conn, g.id, &touched, window_start, window_end).await,
        (streamed, _) => streamed,
    };
    if let Some(mut conn) = stage
        && let Err(e) = sqlx::query(sqlx::AssertSqlSafe(format!("DROP TABLE IF EXISTS {STAGE}")))
            .execute(&mut *conn)
            .await
    {
        tracing::warn!("guide stage not dropped: {e}");
    }
    swapped?;
    sqlx::query(
        r#"UPDATE livetv_guide_sources SET "lastSyncAt" = now(), "lastSyncStatus" = 'ok', "lastSyncError" = NULL,
           "programCount" = $2, etag = $3, "lastModified" = $4 WHERE id = $1"#,
    )
    .bind(g.id)
    .bind(accepted as i32)
    .bind(etag)
    .bind(last_modified)
    .execute(db)
    .await
    .map_err(dberr)?;
    tracing::info!(
        "Guide sync \"{}\": {accepted} program(s) across {} channel(s)",
        g.name,
        touched.len()
    );
    Ok(GuideSyncResult {
        ok: true,
        program_count: accepted,
        channels_touched: touched.len(),
        error: None,
    })
}

/// Writes the chunk into the stage, creating it on the first one.
async fn flush(
    db: &PgPool,
    stage: &mut Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
    guide_source_id: i32,
    chunk: &mut Vec<Accepted>,
) -> Result<(), String> {
    if chunk.is_empty() {
        return Ok(());
    }
    let dberr = |e: sqlx::Error| e.to_string();
    if stage.is_none() {
        let mut conn = db.acquire().await.map_err(dberr)?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TEMP TABLE IF NOT EXISTS {STAGE} AS SELECT * FROM livetv_programs WITH NO DATA"
        )))
        .execute(&mut *conn)
        .await
        .map_err(dberr)?;
        sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE {STAGE}")))
            .execute(&mut *conn)
            .await
            .map_err(dberr)?;
        *stage = Some(conn);
    }
    let conn = stage.as_mut().expect("opened");
    insert_chunk(conn, guide_source_id, chunk)
        .await
        .map_err(dberr)?;
    chunk.clear();
    Ok(())
}

/// Replaces the touched channels' window with the stage in one short transaction (rule 37). A missing `stop`
/// ends where the channel's next programme starts, the default slot after the last one.
async fn swap(
    conn: &mut sqlx::PgConnection,
    guide_source_id: i32,
    touched: &HashSet<String>,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
) -> Result<(), String> {
    let dberr = |e: sqlx::Error| e.to_string();
    let ids: Vec<String> = touched.iter().cloned().collect();
    let mut tx = sqlx::Connection::begin(conn).await.map_err(dberr)?;
    sqlx::query(
        r#"DELETE FROM livetv_programs WHERE "guideSourceId" = $1 AND "guideChannelId" = ANY($2)
           AND "startsAt" < $3 AND "endsAt" > $4"#,
    )
    .bind(guide_source_id)
    .bind(&ids)
    .bind(window_end)
    .bind(window_start)
    .execute(&mut *tx)
    .await
    .map_err(dberr)?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO livetv_programs ("guideSourceId", "guideChannelId", "startsAt", "endsAt", title, subtitle, description,
             categories, "iconUrl", "seasonNumber", "episodeNumber", "seriesId", "isNew", "isLive", rating, year)
           SELECT "guideSourceId", "guideChannelId", "startsAt",
                  COALESCE("endsAt", lead("startsAt") OVER (PARTITION BY "guideChannelId" ORDER BY "startsAt"),
                           "startsAt" + make_interval(mins => $1)),
                  title, subtitle, description, categories, "iconUrl", "seasonNumber", "episodeNumber", "seriesId",
                  "isNew", "isLive", rating, year
           FROM {STAGE} ORDER BY "startsAt""#
    )))
    .bind(DEFAULT_PROGRAMME_MINUTES as i32)
    .execute(&mut *tx)
    .await
    .map_err(dberr)?;
    tx.commit().await.map_err(dberr)
}

pub use super::guide_reads::*;
