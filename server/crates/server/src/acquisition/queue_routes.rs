//! `/api/acquisition/queue` and `/api/acquisition/history` (`plugins.md` rules 73-74).
use super::journal::{self, Kind};
use super::sweep::{Ask, Outcome, Scope};
use crate::events::DomainEvent;
use crate::events::Num;
use crate::events::event::{Download, DownloadState};
use crate::http::{
    AppError,
    auth::{ApiAuthed, Authed, Caller},
    validate::PathParams,
};
use crate::libraries::{Visibility, visibility};
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use chrono::{DateTime, SecondsFormat, Utc};
use fliks_domain::acl::{Action, Subject};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::FromRow;

#[derive(utoipa::OpenApi)]
#[openapi(paths(
    progress,
    queue_list,
    history_list,
    history_delete,
    history_clear,
    queue_pause,
    queue_resume,
    queue_retry_import,
    queue_import_report,
    queue_manual_import,
    queue_remove
))]
pub struct Doc;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/acquisition/progress", get(progress))
        .route("/api/acquisition/queue", get(queue_list))
        .route("/api/acquisition/queue/{id}", delete(queue_remove))
        .route("/api/acquisition/queue/{id}/pause", post(queue_pause))
        .route("/api/acquisition/queue/{id}/resume", post(queue_resume))
        .route(
            "/api/acquisition/queue/{id}/retry-import",
            post(queue_retry_import),
        )
        .route(
            "/api/acquisition/queue/{id}/import-report",
            post(queue_import_report),
        )
        .route(
            "/api/acquisition/queue/{id}/manual-import",
            post(queue_manual_import),
        )
        .route(
            "/api/acquisition/history",
            get(history_list).delete(history_clear),
        )
        .route("/api/acquisition/history/{id}", delete(history_delete))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    page: Option<i64>,
    page_size: Option<i64>,
    q: Option<String>,
    state: Option<String>,
    blocklist: Option<bool>,
    search: Option<bool>,
    media_id: Option<i32>,
}

impl Page {
    fn window(&self) -> (i64, i64) {
        let size = self.page_size.unwrap_or(25).clamp(1, 100);
        (self.page.unwrap_or(1).max(1), size)
    }
}

#[derive(FromRow)]
struct Row {
    id: i32,
    #[sqlx(rename = "pluginId")]
    plugin_id: String,
    r#ref: String,
    #[sqlx(rename = "mediaId")]
    media_id: i32,
    #[sqlx(rename = "mediaType")]
    media_type: String,
    #[sqlx(rename = "mediaTitle")]
    media_title: String,
    #[sqlx(rename = "posterUrl")]
    poster_url: Option<String>,
    season: Option<i32>,
    episode: Option<i32>,
    #[sqlx(rename = "sourceName")]
    source_name: String,
    title: String,
    quality: String,
    method: String,
    #[sqlx(rename = "infoUrl")]
    info_url: Option<String>,
    state: String,
    progress: f64,
    size: Option<i64>,
    #[sqlx(rename = "bytesPerSecond")]
    bytes_per_second: Option<f64>,
    eta: Option<f64>,
    error: Option<String>,
    #[sqlx(rename = "createdAt")]
    created_at: DateTime<Utc>,
    #[sqlx(rename = "finishedAt")]
    finished_at: Option<DateTime<Utc>>,
}

const SELECT: &str = r#"SELECT q.id, q."pluginId", q."ref", q."mediaId", m.type AS "mediaType", m.title AS "mediaTitle",
    image_url(m."posterUrl") AS "posterUrl", q.season, q.episode, q."sourceName", q.title, q.quality, q.method, q."infoUrl", q.state, q.progress, q.size,
    q."bytesPerSecond", q.eta, q.error, q."createdAt", q."finishedAt"
  FROM acquisition_queue q JOIN media m ON m.id = q."mediaId""#;

/// A media's title, or `<title> - S01E02` for a unit.
fn label(r: &Row) -> String {
    match (r.season, r.episode) {
        (None, _) => r.media_title.clone(),
        (Some(s), None) => format!("{} - S{s:02}", r.media_title),
        (Some(s), Some(e)) => format!("{} - S{s:02}E{e:02}", r.media_title),
    }
}

fn date(d: DateTime<Utc>) -> String {
    d.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn wire(r: Row) -> Value {
    json!({
        "id": r.id,
        "pluginId": r.plugin_id,
        "ref": r.r#ref,
        "mediaId": r.media_id,
        "mediaType": r.media_type,
        "title": label(&r),
        "posterUrl": r.poster_url,
        "sourceTitle": r.title,
        "quality": r.quality,
        "source": r.source_name,
        "method": r.method,
        "infoUrl": r.info_url,
        "state": r.state,
        "progress": r.progress * 100.0,
        "size": r.size.filter(|s| *s > 0),
        "bytesPerSecond": r.bytes_per_second,
        "eta": r.eta,
        "statusMessage": r.error,
        "date": date(r.created_at),
        "finishedAt": r.finished_at.map(date),
    })
}

/// The wire rows of these ids of media `vis` shows, in id order.
pub(super) async fn rows_by_id(db: &sqlx::PgPool, ids: &[i32], vis: &Visibility) -> Vec<Value> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"{SELECT} WHERE q.id = ANY($1)
           AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4) ORDER BY q.id"#
    )))
    .bind(ids)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(db)
    .await
    .unwrap_or_default();
    rows.into_iter().map(wire).collect()
}

async fn list(
    st: &AppState,
    a: &impl Caller,
    p: &Page,
    open: bool,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Grab, Subject::Media)?;
    let vis = visibility(&st.db, a).await?;
    let (page, size) = p.window();
    let (q, state) = if open {
        (None, None)
    } else {
        let state = p.state.as_deref().filter(|s| !s.is_empty());
        if state.is_some_and(|s| !matches!(s, "imported" | "failed" | "removed")) {
            return Err(AppError::bad_request(
                "state must be imported, failed or removed",
            ));
        }
        (
            p.q.as_deref().map(str::trim).filter(|q| !q.is_empty()),
            state,
        )
    };
    let closed = if open { "IS NULL" } else { "IS NOT NULL" };
    let filter = format!(
        r#" WHERE q."finishedAt" {closed}
            AND ($1::text IS NULL OR q.title ILIKE $1 OR m.title ILIKE $1)
            AND ($2::text IS NULL OR q.state = $2)
            AND ($4::int IS NULL OR q."mediaId" = $4)
            AND q."deletedAt" IS NULL AND media_visible(m."libraryId", m.type, m."ageRating", $3, $5, $6)"#
    );
    let like = q.map(fliks_domain::media::search::contains_pattern);
    let order = if open {
        "q.id DESC"
    } else {
        r#"q."finishedAt" DESC, q.id DESC"#
    };
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT count(*) FROM acquisition_queue q JOIN media m ON m.id = q."mediaId"{filter}"#
    )))
    .bind(&like)
    .bind(state)
    .bind(&vis.libs)
    .bind(p.media_id)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_one(&st.db)
    .await?;
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT}{filter} ORDER BY {order} LIMIT $7 OFFSET $8"
    )))
    .bind(&like)
    .bind(state)
    .bind(&vis.libs)
    .bind(p.media_id)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .bind(size)
    .bind((page - 1) * size)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(json!({
        "data": rows.into_iter().map(wire).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "pageSize": size,
    })))
}

/// What is in flight now, one `download.progress` snapshot per media the caller can open: a client that
/// connects late reads this and then follows the events.
#[utoipa::path(get, path = "/api/acquisition/progress", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn progress(State(st): State<AppState>, a: ApiAuthed) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let vis = visibility(&st.db, &a).await?;
    let gates = &st.plugins.progress;
    let mut media: Vec<i32> = sqlx::query_scalar(
        r#"SELECT DISTINCT "mediaId" FROM acquisition_queue WHERE "finishedAt" IS NULL AND state = ANY($1)"#,
    )
    .bind(super::queue::IN_FLIGHT.map(String::from).to_vec())
    .fetch_all(&st.db)
    .await?;
    media.extend(gates.media_ids());
    media.extend(st.plugins.searching.media_ids());
    let visible: Vec<(i32, String)> = sqlx::query_as(
        r#"SELECT id, type FROM media
           WHERE id = ANY($1) AND media_visible("libraryId", type, "ageRating", $2, $3, $4) ORDER BY id"#,
    )
    .bind(&media)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_all(&st.db)
    .await?;
    let mut out = Vec::with_capacity(visible.len());
    for (id, kind) in visible {
        let downloads = crate::plugins::events::snapshot(&st, id).await;
        if !downloads.is_empty() {
            out.push(json!({"mediaId": id, "mediaType": kind, "downloads": downloads}));
        }
    }
    Ok(Json(Value::Array(out)))
}

#[utoipa::path(get, path = "/api/acquisition/queue", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn queue_list(
    State(st): State<AppState>,
    a: ApiAuthed,
    Query(p): Query<Page>,
) -> Result<Json<Value>, AppError> {
    list(&st, &a, &p, true).await
}

#[utoipa::path(get, path = "/api/acquisition/history", responses((status = 200)))]
pub async fn history_list(
    State(st): State<AppState>,
    a: Authed,
    Query(p): Query<Page>,
) -> Result<Json<Value>, AppError> {
    list(&st, &a, &p, false).await
}

#[utoipa::path(delete, path = "/api/acquisition/history/{id}", responses((status = 204)))]
pub async fn history_delete(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<StatusCode, AppError> {
    a.require(Action::Manage, Subject::Queue)?;
    let vis = visibility(&st.db, &a).await?;
    let done = sqlx::query(
        r#"UPDATE acquisition_queue SET "deletedAt" = now()
           WHERE id = $1 AND "finishedAt" IS NOT NULL AND "deletedAt" IS NULL
             AND "mediaId" IN (SELECT id FROM media
                               WHERE media_visible("libraryId", type, "ageRating", $2, $3, $4))"#,
    )
    .bind(id?.0)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .execute(&st.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::not_found("History entry not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, path = "/api/acquisition/history", responses((status = 204)))]
pub async fn history_clear(State(st): State<AppState>, a: Authed) -> Result<StatusCode, AppError> {
    a.require(Action::Manage, Subject::Queue)?;
    let vis = visibility(&st.db, &a).await?;
    sqlx::query(
        r#"UPDATE acquisition_queue SET "deletedAt" = now()
           WHERE "finishedAt" IS NOT NULL AND "deletedAt" IS NULL
             AND "mediaId" IN (SELECT id FROM media
                               WHERE media_visible("libraryId", type, "ageRating", $1, $2, $3))"#,
    )
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .execute(&st.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The states an action applies to, and the manifest key of its route.
fn action(name: &str) -> (&'static [&'static str], &'static str) {
    match name {
        "pause" => (&["queued", "active", "stalled"], "pause"),
        "resume" => (&["paused"], "resume"),
        "retry-import" => (&["import_failed"], "retryImport"),
        "manual-import" => (&["import_failed"], "manualImport"),
        "import-report" => (&["import_failed", "failed"], "importReport"),
        _ => (
            &[
                "queued",
                "active",
                "stalled",
                "paused",
                "importing",
                "import_failed",
            ],
            "remove",
        ),
    }
}

/// A queue row an action targets: its provider, ref, state, media and the provider's route for the action.
struct Target {
    plugin: String,
    r#ref: String,
    state: String,
    media: i32,
    route: String,
}

/// The row closed since the client read it: the refusal the user reads.
fn gone() -> AppError {
    AppError::not_found("Queue entry not found").keyed("acquisition.toast.no_transfer", json!({}))
}

/// Looks up the row (404, also for a library the caller cannot open), checks the action's states (409) and the
/// provider's route (409). The diagnosis and the manual import also see a closed row, so a refusal is a 409.
async fn find(st: &AppState, a: &impl Caller, id: i32, name: &str) -> Result<Target, AppError> {
    a.require(Action::Manage, Subject::Queue)?;
    let vis = visibility(&st.db, a).await?;
    let closed_ok = matches!(name, "import-report" | "manual-import");
    let row: Option<(String, String, String, i32)> = sqlx::query_as(
        r#"SELECT q."pluginId", q."ref", q.state, q."mediaId" FROM acquisition_queue q JOIN media m ON m.id = q."mediaId"
           WHERE q.id = $1 AND (q."finishedAt" IS NULL OR $3) AND q."deletedAt" IS NULL
             AND media_visible(m."libraryId", m.type, m."ageRating", $2, $4, $5)"#,
    )
    .bind(id)
    .bind(&vis.libs)
    .bind(closed_ok)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_optional(&st.db)
    .await?;
    target(st, name, row.ok_or_else(gone)?)
}

/// The provider route of `name` for a row in one of the action's states.
fn target(
    st: &AppState,
    name: &str,
    (plugin, r#ref, state, media): (String, String, String, i32),
) -> Result<Target, AppError> {
    let (states, key) = action(name);
    if !states.contains(&state.as_str()) {
        return Err(AppError::conflict(format!("Cannot {name} a {state} entry")));
    }
    let route = st
        .plugins
        .registry
        .queue_action_of(&plugin, key)
        .ok_or_else(|| AppError::conflict(format!("The provider offers no {name} action")))?;
    Ok(Target {
        plugin,
        r#ref,
        state,
        media,
        route,
    })
}

/// Whether a replacing grab of `media` may name the open row `id`: the removal's own lookup (403, 404, 409), a
/// row of that media, not importing.
pub(crate) async fn replaceable(
    st: &AppState,
    a: &impl Caller,
    id: i32,
    media: i32,
) -> Result<(), AppError> {
    let t = find(st, a, id, "remove").await?;
    if t.media != media {
        return Err(gone());
    }
    if t.state == "importing" {
        return Err(AppError::conflict("Cannot replace an importing entry"));
    }
    Ok(())
}

/// Whether a grab for `tg` acts for the want of the row `id`: one of its tracks or its issue, or its book want.
/// A row that names neither stands for any target (`plugins.md` rule 68).
pub(crate) async fn replaces(
    st: &AppState,
    id: i32,
    tg: &crate::plugins::runtime::fliks::plugin::types::Target,
) -> Result<bool, sqlx::Error> {
    type Want = (Option<Vec<i32>>, Option<String>, Option<String>);
    let row: Option<Want> = sqlx::query_as(
        r#"SELECT "itemIds", family, language FROM acquisition_queue WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?;
    let Some((items, family, language)) = row else {
        return Ok(true);
    };
    let item = |i: Vec<i32>| {
        tg.scope
            .iter()
            .any(|u| u.item_id.is_some_and(|n| i.contains(&(n as i32))))
    };
    let want = |f: String| {
        f == fliks_domain::media::family::Family::from(tg.family).as_str()
            && language.as_deref().unwrap_or_default() == tg.language.as_deref().unwrap_or_default()
    };
    Ok(items.is_none_or(item) && family.is_none_or(want))
}

/// Removes the open row `id` of `media` once a grab at `by` leads to another transfer (`new` is not its ref);
/// false when the row stays. Its provider is asked once, until its next snapshot.
pub(crate) async fn replace(
    st: &AppState,
    id: i32,
    media: i32,
    by: &str,
    new: Option<&str>,
) -> Result<bool, AppError> {
    let row: Option<(String, String, String, i32)> = sqlx::query_as(
        r#"SELECT "pluginId", "ref", state, "mediaId" FROM acquisition_queue
           WHERE id = $1 AND "mediaId" = $2 AND "finishedAt" IS NULL AND "deletedAt" IS NULL"#,
    )
    .bind(id)
    .bind(media)
    .fetch_optional(&st.db)
    .await?;
    let Some(row) = row else { return Ok(true) };
    let asked = (row.0.clone(), id);
    if st.plugins.sweeps.replaced().contains(&asked) {
        return Ok(true);
    }
    if row.2 == "importing" || (row.0 == by && new.is_none_or(|r| r == row.1)) {
        return Ok(false);
    }
    let t = target(st, "remove", row)?;
    call(st, &t, json!({"ref": t.r#ref})).await?;
    st.plugins.sweeps.replaced().insert(asked);
    Ok(true)
}

/// POSTs the provider's action route with `body`; its answer is the route's JSON.
async fn call(st: &AppState, t: &Target, body: Value) -> Result<Value, AppError> {
    st.plugins
        .call_route(&t.plugin, "POST", t.route.clone(), vec![], body)
        .await
        .map_err(|e| match e {
            crate::acquisition::sweep::RouteError::Unavailable => {
                AppError::plain(StatusCode::SERVICE_UNAVAILABLE, "PLUGIN_UNAVAILABLE")
            }
            crate::acquisition::sweep::RouteError::Busy => {
                AppError::plain(StatusCode::SERVICE_UNAVAILABLE, "PLUGIN_BUSY")
            }
            crate::acquisition::sweep::RouteError::TimedOut => {
                AppError::plain(StatusCode::GATEWAY_TIMEOUT, "PLUGIN_TIMEOUT")
            }
            crate::acquisition::sweep::RouteError::InFlight => {
                AppError::plain(StatusCode::CONFLICT, "ALREADY_IN_FLIGHT")
            }
            e @ crate::acquisition::sweep::RouteError::Cooling(_) => {
                AppError::with_message(StatusCode::BAD_GATEWAY, e.to_string())
            }
            crate::acquisition::sweep::RouteError::Failed(m) => {
                AppError::with_message(StatusCode::BAD_GATEWAY, m)
            }
        })
}

/// Calls the owning provider's route for `name` (rule 74); the row changes through its next `queue.set`.
/// `extra` holds the action's own body fields next to the `ref`; `search` asks for the row's unit again.
async fn act(
    st: &AppState,
    a: &impl Caller,
    id: i32,
    name: &'static str,
    extra: Value,
    search: bool,
) -> Result<StatusCode, AppError> {
    let t = find(st, a, id, name).await?;
    // The handler is dropped when its client leaves; an action under way completes.
    tokio::spawn(carry(st.clone(), t, id, name, extra, search))
        .await
        .map_err(|e| AppError::internal(format!("queue action failed: {e}")))?
}

async fn carry(
    st: AppState,
    t: Target,
    id: i32,
    name: &'static str,
    mut body: Value,
    search: bool,
) -> Result<StatusCode, AppError> {
    body["ref"] = json!(t.r#ref);
    let blocklist = body["blocklist"] == true;
    // Listed before the row goes, so its unit is never told idle in between.
    let again = match search {
        true => Some(Again::begin(&st, id, t.media).await?),
        false => None,
    };
    call(&st, &t, body).await?;
    if name == "remove" {
        st.plugins.sweeps.replaced().insert((t.plugin, id));
    }
    let kind = match (name, blocklist) {
        (_, true) => Some(Kind::Blocklisted),
        ("retry-import", _) => Some(Kind::RetryImport),
        ("manual-import", _) => Some(Kind::ManualImport),
        _ => None,
    };
    if let Some(kind) = kind {
        journal::record_action(&st.db, id, kind).await;
    }
    if let Some(again) = again {
        tokio::spawn(again.run(st));
    } else if blocklist {
        st.hub.emit_domain(DomainEvent::MediaAcquisitionRequested {
            media_ids: vec![i64::from(t.media)],
            reason: "blocklisted".into(),
        });
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The search for another release of a queue row's unit, listed in the progress of its media while it lives.
struct Again {
    media: i32,
    targets: Vec<crate::plugins::runtime::fliks::plugin::types::Target>,
    listed: crate::plugins::events::SearchGuard,
}

impl Again {
    async fn begin(st: &AppState, id: i32, media: i32) -> Result<Self, AppError> {
        type Unit = (
            Option<i32>,
            Option<i32>,
            Option<Vec<i32>>,
            Option<String>,
            Option<String>,
        );
        let (season, episode, items, family, language): Unit = sqlx::query_as(
            r#"SELECT season, episode, "itemIds", family, language FROM acquisition_queue WHERE id = $1"#,
        )
        .bind(id)
        .fetch_one(&st.db)
        .await?;
        let items = items.unwrap_or_default();
        let language = language.filter(|l| !l.is_empty());
        let units = {
            let mut conn = st.db.acquire().await?;
            journal::units_of(&mut conn, media, season, episode, &items).await?
        };
        let wished = family
            .as_deref()
            .and_then(fliks_domain::media::family::Family::parse);
        let mut targets = vec![];
        // A row whose episode or tracks are gone would name its whole season or title: the sweep decides there.
        let of_item = episode.is_some() || !items.is_empty();
        for (group, item) in units.into_iter().filter(|u| u.1.is_some() || !of_item) {
            let unit = (group.map(|n| n as u32), item.map(|n| n as u32));
            match super::unit_targets(st, media, wished, language.clone(), unit).await {
                Ok(t) => targets.extend(t),
                Err(e) => tracing::warn!("acquisition: queue row {id} names no target: {e:?}"),
            }
        }
        let search = Download {
            r#ref: format!("search:queue:{id}"),
            season_number: season.map(i64::from),
            episode_number: episode.map(i64::from),
            item_ids: items.into_iter().map(i64::from).collect(),
            progress: Num(0.0),
            dlspeed: Num(0.0),
            eta: Num(0.0),
            state: DownloadState::Searching,
            size: None,
            queue_id: Some(id.into()),
            want: family.map(|f| (f, language.unwrap_or_default()).into()),
        };
        let listed = crate::plugins::events::SearchGuard::list(st, media, search).await;
        Ok(Self {
            media,
            targets,
            listed,
        })
    }

    /// Asks for the unit as its user did, then for the rest of the media as any sweep.
    async fn run(self, st: AppState) {
        let ask = Ask {
            manual: true,
            ..Ask::default()
        };
        let mut settled = vec![];
        for tg in self.targets {
            match st.plugins.acquire_with(&tg, &ask).await {
                // Left to the sweep, which tries again.
                Outcome::Busy | Outcome::Error(_) => {}
                _ => settled.push(tg),
            }
        }
        drop(self.listed);
        let rest = Scope::rest(&settled);
        st.plugins
            .request_scoped(&st, vec![(self.media as u32, rest)]);
    }
}

/// Files and log lines of a report kept, so a provider cannot flood the client.
const REPORT_FILES: usize = 1000;
const REPORT_LOG: usize = 500;

/// The report shape the client reads: only the declared fields, bounded.
fn report(raw: &Value) -> Value {
    let verdict = |v: &Value| match v.as_str() {
        Some(v @ ("imported" | "refused" | "skipped")) => v.to_owned(),
        _ => "skipped".to_owned(),
    };
    let files: Vec<Value> = raw["files"]
        .as_array()
        .into_iter()
        .flatten()
        .take(REPORT_FILES)
        .map(|f| {
            json!({"path": f["path"].as_str().unwrap_or_default(), "size": f["size"].as_i64(),
                   "verdict": verdict(&f["verdict"]), "reason": f["reason"].as_str(),
                   "code": f["code"].as_str()})
        })
        .collect();
    let log: Vec<&str> = raw["log"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(REPORT_LOG)
        .collect();
    json!({"files": files, "log": log})
}

#[utoipa::path(post, path = "/api/acquisition/queue/{id}/pause", responses((status = 204)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn queue_pause(
    State(st): State<AppState>,
    a: ApiAuthed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<StatusCode, AppError> {
    act(&st, &a, id?.0, "pause", json!({}), false).await
}

#[utoipa::path(post, path = "/api/acquisition/queue/{id}/resume", responses((status = 204)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn queue_resume(
    State(st): State<AppState>,
    a: ApiAuthed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<StatusCode, AppError> {
    act(&st, &a, id?.0, "resume", json!({}), false).await
}

#[utoipa::path(post, path = "/api/acquisition/queue/{id}/retry-import", responses((status = 204)))]
pub async fn queue_retry_import(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<StatusCode, AppError> {
    act(&st, &a, id?.0, "retry-import", json!({}), false).await
}

#[utoipa::path(delete, path = "/api/acquisition/queue/{id}", responses((status = 204)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn queue_remove(
    State(st): State<AppState>,
    a: ApiAuthed,
    id: Result<PathParams<i32>, AppError>,
    Query(p): Query<Page>,
) -> Result<StatusCode, AppError> {
    act(
        &st,
        &a,
        id?.0,
        "remove",
        json!({"blocklist": p.blocklist.unwrap_or(false)}),
        p.search.unwrap_or(false),
    )
    .await
}

#[utoipa::path(post, path = "/api/acquisition/queue/{id}/import-report", responses((status = 200)))]
pub async fn queue_import_report(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
) -> Result<Json<Value>, AppError> {
    let t = find(&st, &a, id?.0, "import-report").await?;
    let raw = call(&st, &t, json!({"ref": t.r#ref})).await?;
    Ok(Json(report(&raw)))
}

#[derive(Deserialize)]
pub struct ManualImport {
    files: Vec<String>,
}

#[utoipa::path(post, path = "/api/acquisition/queue/{id}/manual-import", responses((status = 204)))]
pub async fn queue_manual_import(
    State(st): State<AppState>,
    a: Authed,
    id: Result<PathParams<i32>, AppError>,
    Json(body): Json<ManualImport>,
) -> Result<StatusCode, AppError> {
    if body.files.is_empty() || body.files.len() > REPORT_FILES {
        return Err(AppError::bad_request(format!(
            "files must list 1-{REPORT_FILES} paths"
        )));
    }
    act(
        &st,
        &a,
        id?.0,
        "manual-import",
        json!({"files": body.files}),
        false,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_action_names_its_states_and_route() {
        assert_eq!(
            action("retry-import"),
            (&["import_failed"][..], "retryImport")
        );
        assert!(action("remove").0.contains(&"importing"));
        assert!(!action("pause").0.contains(&"paused"));
    }
}
