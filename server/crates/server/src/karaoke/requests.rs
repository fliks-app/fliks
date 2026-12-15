//! Sing requests (`docs/spec/karaoke.md` rules 44-49): one gesture per song, from a search hit to a prepared
//! track in the party's programme. A request is a `KaraokeRequest` task (`tasks.md` rule 10i).
use super::{disabled, jobs, refusal, run::Opts, store};
use crate::{
    acquisition::sweep::{Ask, Outcome},
    events::SseEvent,
    http::{
        AppError,
        auth::{Authed, SessionAuthed},
        validate::{PathParams, ValidJson},
    },
    media::service::album_import,
    metadata::music::{
        lookup::{Resolve, resolve_hit},
        want::{self, Recording, Scope},
    },
    party::{self, PartyError},
    settings,
    state::AppState,
    tasks::{
        self, Entry, NewTask, Origin, TaskCtx, TaskError, TaskRow, TaskState, progress::Counter,
        store as task_store,
    },
};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use chrono::Utc;
use fliks_domain::{
    acl::{Action, Subject},
    media::{family::Family, kind::MediaKind},
    metadata::limiter::Priority,
    party::{Item, Where},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};
use tokio::{task::JoinHandle, time::Instant};

pub const KIND: &str = "KaraokeRequest";
/// Active requests one user holds (rule 47).
const MAX_ACTIVE: i64 = 5;
const POLL: Duration = Duration::from_secs(2);
const APPROVAL_POLL: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(10);
const RETRIES: u32 = 3;
/// How often a track no transfer covers is acquired again.
const REACQUIRE: Duration = Duration::from_secs(30);
/// How many times one request grabs its track, restarts included.
const MAX_GRABS: u64 = 4;
/// How long a track may have neither a file nor an open transfer.
const NO_TRANSFER: Duration = Duration::from_secs(15 * 60);
/// How long a request waits for its approval, and for its file in all.
const APPROVAL_MAX: Duration = Duration::from_secs(24 * 3600);
const DOWNLOAD_MAX: Duration = Duration::from_secs(6 * 3600);
/// Longest catalog title or artist taken.
const MAX_TEXT: usize = 200;
/// How long an ended request is still listed.
const LISTED_AFTER_END: &str = "10 minutes";
const STEPS: [&str; 4] = ["searching", "approval", "downloading", "preparing"];
/// Activity renders a task's step and failure from these translation keys.
const STEP_KEY: &str = "tasks.step.KaraokeRequest.";
const ERROR_KEY: &str = "tasks.error.karaoke.";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/karaoke/requests", get(list).post(create))
        .route("/api/karaoke/requests/{id}", axum::routing::delete(cancel))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SingIn {
    item_id: Option<i32>,
    provider: Option<String>,
    external_id: Option<String>,
    album_external_id: Option<String>,
    release_id: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    party_id: Option<i32>,
    library_id: Option<i32>,
    folder_id: Option<i32>,
}

/// What `payload.source` holds: a library track, or a catalog recording.
fn source_of(b: &SingIn) -> Result<Value, AppError> {
    let bad = |m: &str| AppError::bad_request(vec![m.to_owned()]);
    fn text(v: &Option<String>) -> Option<&str> {
        v.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }
    let catalog = [
        &b.provider,
        &b.external_id,
        &b.album_external_id,
        &b.release_id,
        &b.title,
        &b.artist,
    ];
    if let Some(item) = b.item_id {
        if catalog.iter().any(|v| v.is_some()) {
            return Err(bad("itemId excludes the catalog fields"));
        }
        return Ok(json!({"itemId": item}));
    }
    let (Some(provider), Some(external), Some(title)) =
        (text(&b.provider), text(&b.external_id), text(&b.title))
    else {
        return Err(bad("itemId or provider, externalId and title are required"));
    };
    if [Some(title), text(&b.artist)]
        .into_iter()
        .flatten()
        .any(|t| t.chars().count() > MAX_TEXT)
    {
        return Err(bad("title and artist are too long"));
    }
    let mut s = json!({"provider": provider, "externalId": external, "title": title});
    for (key, v) in [
        ("albumExternalId", &b.album_external_id),
        ("releaseId", &b.release_id),
        ("artist", &b.artist),
    ] {
        if let Some(v) = text(v) {
            s[key] = json!(v);
        }
    }
    Ok(s)
}

/// `karaoke-request:<user>:<party|0>:<item|provider:externalId>`.
pub fn dedupe_key(p: &Value) -> Option<String> {
    let user = p["userId"].as_i64()?;
    let party = p["partyId"].as_i64().unwrap_or(0);
    let s = &p["source"];
    let song = match s["itemId"].as_i64() {
        Some(i) => i.to_string(),
        None => format!("{}:{}", s["provider"].as_str()?, s["externalId"].as_str()?),
    };
    Some(format!("karaoke-request:{user}:{party}:{song}"))
}

/// Codes a row may end with; anything else reads as `failed`.
fn code_of(key: &str) -> &str {
    let key = key.strip_prefix(ERROR_KEY).unwrap_or(key);
    const CODES: [&str; 6] = [
        "not_found",
        "no_source",
        "download_failed",
        "declined",
        "quota",
        "failed",
    ];
    if CODES.contains(&key) || key.starts_with("party.error_") {
        key
    } else {
        "failed"
    }
}

/// The wire state of a task: its live step while active, else its end.
fn state_of(state: TaskState, step: Option<&str>) -> &'static str {
    match state {
        TaskState::Done => "ready",
        TaskState::Failed | TaskState::Skipped => "failed",
        TaskState::Cancelled => "cancelled",
        _ => STEPS
            .into_iter()
            .find(|s| step.and_then(|k| k.strip_prefix(STEP_KEY)) == Some(*s))
            .unwrap_or("searching"),
    }
}

/// `KaraokeRequest` of the wire (`karaoke.md` rule 44) for each row.
async fn views(
    st: &AppState,
    rows: &[TaskRow],
    steps: &HashMap<i64, Counter>,
) -> sqlx::Result<Vec<Value>> {
    let ids: Vec<i32> = rows.iter().filter_map(|r| r.origin_user_id).collect();
    let names = task_store::user_names(&st.db, &ids).await?;
    Ok(rows
        .iter()
        .map(|r| {
            let counter = steps.get(&r.id).cloned().unwrap_or_default();
            let state = state_of(r.state, counter.step.as_deref());
            let p = &r.payload;
            let user = r.origin_user_id;
            let progress = (state == "downloading" || state == "preparing")
                .then(|| counter.total.map(|_| counter.current.min(100)))
                .flatten();
            let error = r
                .error
                .as_ref()
                .and_then(|e| e["key"].as_str())
                .filter(|_| state == "failed")
                .map(code_of);
            json!({
                "id": r.id,
                "partyId": p["partyId"],
                "itemId": p["itemId"].as_i64().or(p["source"]["itemId"].as_i64()),
                "mediaId": r.media_id,
                "title": p["title"],
                "artist": p["artist"],
                "by": {"userId": user, "username": user.and_then(|u| names.get(&u)).cloned().unwrap_or_default()},
                "state": state,
                "progress": progress,
                "error": error,
                "warning": p["warning"],
                "approvalId": p["approvalId"],
                "source": p["source"],
                "createdAt": r.created_at,
            })
        })
        .collect())
}

/// Tells the requester, and a party's owner and guests, how the request stands.
async fn announce(st: &AppState, row: &TaskRow) {
    let Ok(mut views) = views(
        st,
        std::slice::from_ref(row),
        &st.tasks.progress().snapshot(),
    )
    .await
    else {
        return;
    };
    let Some(Value::Object(request)) = views.pop() else {
        return;
    };
    let mut users: Vec<i32> = row.origin_user_id.into_iter().collect();
    if let Some(party) = row.payload["partyId"]
        .as_i64()
        .and_then(|p| i32::try_from(p).ok())
    {
        users.extend(party::audience(st, party).await.unwrap_or_default());
    }
    users.sort_unstable();
    users.dedup();
    st.hub
        .emit_to_users(&users, SseEvent::KaraokeRequestChanged { request });
}

/// A request ended: the end is announced (done, failed or stopped).
pub async fn ended(st: &AppState, ended: &tasks::Ended) {
    if ended.deleted {
        return;
    }
    if let Ok(Some(row)) = task_store::get(&st.db, ended.row.id).await {
        announce(st, &row).await;
    }
}

async fn title_of(st: &AppState, item: i32) -> sqlx::Result<(String, Option<String>)> {
    sqlx::query_as(
        r#"SELECT COALESCE(i.title, ''),
             COALESCE((SELECT p.name FROM item_credits c JOIN persons p ON p.id = c."personId"
                         WHERE c."itemId" = i.id AND c.role = 'artist' ORDER BY c.position LIMIT 1),
                      (SELECT p.name FROM media_credits c JOIN persons p ON p.id = c."personId"
                         WHERE c."mediaId" = i."mediaId" AND c.role = 'artist' AND c."editionId" IS NULL
                         ORDER BY c.position LIMIT 1))
           FROM items i WHERE i.id = $1"#,
    )
    .bind(item)
    .fetch_one(&st.db)
    .await
}

fn is_adder(a: &Authed) -> bool {
    a.perms.can(Action::Create, &Subject::Media)
}

/// Getting a song into the library takes Create Media or Create Request.
fn require_wanting(a: &Authed) -> Result<(), AppError> {
    if is_adder(a) || a.perms.can(Action::Create, &Subject::FliksRequest) {
        Ok(())
    } else {
        Err(AppError::forbidden("Forbidden resource"))
    }
}

/// A catalog hit's library is known before the 202: a user's own pick, or the only one that takes albums.
async fn resolve_library(
    st: &AppState,
    a: &Authed,
    library: Option<i32>,
    folder: Option<i32>,
) -> Result<i32, AppError> {
    if is_adder(a) {
        crate::media::service::resolve_target(st, a, MediaKind::Album, library, folder)
            .await
            .map(|t| t.id)
    } else if let Some(l) = library {
        crate::libraries::accessible_library_ids(&st.db, a)
            .await?
            .contains(&l)
            .then_some(l)
            .ok_or_else(|| AppError::not_found(format!("Library #{l} not found")))
    } else {
        crate::requests::flow::resolve_sole_library(st, a, MediaKind::Album).await
    }
}

/// Whether request `id` is the track request a waiting sing request of the same user made: its body acquires
/// the track itself, so the approval starts no search of its own.
pub async fn is_sing_track(
    st: &AppState,
    id: i32,
    user: i32,
    recordings: Option<&[String]>,
) -> bool {
    let Some([recording]) = recordings else {
        return false;
    };
    sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM tasks WHERE kind = $1 AND state IN ('queued', 'running', 'paused')
             AND "originUserId" = $2 AND (payload->>'approvalId')::int = $3 AND payload->>'recording' = $4)"#,
    )
    .bind(KIND)
    .bind(user)
    .bind(id)
    .bind(recording)
    .fetch_one(&st.db)
    .await
    .unwrap_or(false)
}

async fn media_of(st: &AppState, item: i32) -> sqlx::Result<i32> {
    sqlx::query_scalar(r#"SELECT "mediaId" FROM items WHERE id = $1"#)
        .bind(item)
        .fetch_one(&st.db)
        .await
}

/// The library a track sits in: where a request for its missing file is filed.
async fn track_library(st: &AppState, item: i32) -> Result<i32, AppError> {
    sqlx::query_scalar::<_, Option<i32>>(
        r#"SELECT m."libraryId" FROM items i JOIN media m ON m.id = i."mediaId" WHERE i.id = $1"#,
    )
    .bind(item)
    .fetch_one(&st.db)
    .await?
    .ok_or_else(|| AppError::bad_request(vec!["track has no library".to_owned()]))
}

async fn active_of(st: &AppState, user: i32, party: Option<i32>) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        r#"SELECT count(*) FROM tasks WHERE kind = $1 AND state IN ('queued', 'running', 'paused')
             AND "originUserId" = $2 AND ($3::int IS NULL OR (payload->>'partyId')::int = $3)"#,
    )
    .bind(KIND)
    .bind(user)
    .bind(party)
    .fetch_one(&st.db)
    .await
}

#[utoipa::path(post, path = "/api/karaoke/requests", responses((status = 200), (status = 202), (status = 400), (status = 403), (status = 404), (status = 409), (status = 429)))]
pub async fn create(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    ValidJson(b): ValidJson<SingIn>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    a.require(Action::Read, Subject::Media)?;
    if !settings::flag(&st.db, "karaoke.enabled", false).await {
        return Err(disabled());
    }
    let me = a.user.id;
    let source = source_of(&b)?;
    let mut library = None;
    let (title, artist) = match b.item_id {
        Some(item) => {
            crate::music::assert_track(&st, &a, item).await?;
            // A track without a file is grabbed, which takes what a catalog hit takes.
            if store::track_file(&st.db, item).await?.is_none() {
                require_wanting(&a)?;
                if !is_adder(&a) {
                    library = Some(track_library(&st, item).await?);
                }
            }
            title_of(&st, item).await?
        }
        None => {
            require_wanting(&a)?;
            library = Some(resolve_library(&st, &a, b.library_id, b.folder_id).await?);
            (
                source["title"].as_str().unwrap_or_default().to_owned(),
                source["artist"].as_str().map(str::to_owned),
            )
        }
    };
    let gate = match b.party_id {
        Some(p) => Some(
            party::check_add(&st, me, p)
                .await
                .map_err(PartyError::into_app)?,
        ),
        None => None,
    };
    // A track still to download has no file to open: its members are vetted when it enters the programme.
    if let (Some(item), Some(p)) = (b.item_id, b.party_id)
        && store::track_file(&st.db, item).await?.is_some()
    {
        let row = Item {
            media_id: media_of(&st, item).await?,
            media_file_id: None,
            episode_id: None,
            item_id: Some(item),
        };
        party::vet_for(&st, &a, p, &[row])
            .await
            .map_err(PartyError::into_app)?;
    }
    let payload = json!({
        "userId": me, "partyId": b.party_id, "source": source, "title": title, "artist": artist,
        "libraryId": library, "folderId": b.folder_id,
    });
    // Count and queue under one lock, so concurrent requests cannot pass the cap together.
    let _held = st.karaoke.sing.lock(me).await;
    let duplicate = tasks::is_active(&st, KIND, &payload)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    if !duplicate {
        if active_of(&st, me, None).await? >= MAX_ACTIVE {
            return Err(refusal(
                StatusCode::TOO_MANY_REQUESTS,
                "karaoke_request_busy",
            ));
        }
        if let (Some(gate), Some(party)) = (gate.as_ref().filter(|g| g.rotation), b.party_id) {
            let held = party::upcoming_by(&st, party, me).await? as i64
                + active_of(&st, me, Some(party)).await?;
            if held >= gate.cap as i64 {
                return Err(AppError::with_message(
                    StatusCode::CONFLICT,
                    "party.error_queue_full",
                ));
            }
        }
    }
    let new = NewTask::new(KIND)
        .payload(payload)
        .origin(Origin::manual(Some(me)));
    let queued = tasks::enqueue_as(&st, new, Entry::Route)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    let row = task_store::get(&st.db, queued.id)
        .await?
        .ok_or_else(|| AppError::internal("request not found"))?;
    if !queued.joined {
        announce(&st, &row).await;
    }
    let view = views(
        &st,
        std::slice::from_ref(&row),
        &st.tasks.progress().snapshot(),
    )
    .await?
    .remove(0);
    let status = if queued.joined {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    Ok((status, Json(view)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    party_id: Option<i32>,
}

#[utoipa::path(get, path = "/api/karaoke/requests", responses((status = 200), (status = 403), (status = 404)))]
pub async fn list(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let me = a.user.id;
    if let Some(p) = q.party_id {
        party::assert_member(&st, me, p)
            .await
            .map_err(PartyError::into_app)?;
    }
    // Steps are read before the rows: a step is set after the payload it implies.
    let steps = st.tasks.progress().snapshot();
    let rows: Vec<TaskRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT * FROM tasks WHERE kind = $1
             AND (state IN ('queued', 'running', 'paused') OR "endedAt" > now() - interval '{LISTED_AFTER_END}')
             AND (CASE WHEN $2::int IS NULL THEN "originUserId" = $3 ELSE (payload->>'partyId')::int = $2 END)
           ORDER BY id"#
    )))
    .bind(KIND)
    .bind(q.party_id)
    .bind(me)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(json!({"data": views(&st, &rows, &steps).await?})))
}

#[utoipa::path(delete, path = "/api/karaoke/requests/{id}", responses((status = 204), (status = 403), (status = 404), (status = 409)))]
pub async fn cancel(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    PathParams(id): PathParams<i64>,
) -> Result<StatusCode, AppError> {
    a.require(Action::Read, Subject::Media)?;
    let me = a.user.id;
    let missing = || AppError::not_found("Request not found");
    let row = task_store::get(&st.db, id)
        .await?
        .filter(|r| r.kind == KIND)
        .ok_or_else(missing)?;
    let own = row.origin_user_id == Some(me);
    let manager = a.user.is_admin || a.perms.can(Action::Manage, &Subject::Settings);
    let host = match row.payload["partyId"]
        .as_i64()
        .and_then(|p| i32::try_from(p).ok())
    {
        Some(p) => party::is_host(&st, me, p).await.ok(),
        None => None,
    };
    if !(own || manager || host.is_some()) {
        return Err(missing());
    }
    if !(own || manager || host == Some(true)) {
        return Err(AppError::forbidden("Forbidden resource"));
    }
    match tasks::control::stop(&st, id, Some(me)).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(tasks::control::ControlError::Conflict(_)) => {
            Err(AppError::conflict("Request already ended"))
        }
        Err(tasks::control::ControlError::NotFound) => Err(missing()),
        Err(e) => Err(AppError::internal(format!("{e:?}"))),
    }
}

/// A body's failure by code.
fn fail(code: &str) -> TaskError {
    TaskError::Failed(format!("{ERROR_KEY}{code}"))
}

/// The lookup that went wrong, by how a request would answer it.
fn want_failure(e: &AppError) -> TaskError {
    tracing::warn!("sing request: {}", e.text());
    match e.status() {
        StatusCode::NOT_FOUND | StatusCode::SERVICE_UNAVAILABLE => fail("not_found"),
        _ => fail("failed"),
    }
}

/// The recording and album a hit names in the namespace that serves albums.
struct Named {
    provider: String,
    recording: String,
    /// The release the hit names, else its release group.
    album: String,
}

struct Run<'a> {
    ctx: &'a TaskCtx,
    party: Option<i32>,
    who: Authed,
    /// What the last announce said, so a poll that changed nothing stays quiet.
    said: (&'static str, Option<u64>),
    warning: Option<&'static str>,
    lyrics: Option<JoinHandle<Result<(), String>>>,
}

/// The task body (rule 45). Each step reads what the previous ones wrote to the payload, so a resumed body
/// carries on where the last one stopped.
pub async fn body(ctx: TaskCtx) -> Result<Option<Value>, TaskError> {
    let st = &ctx.st;
    let user = ctx.row.payload["userId"]
        .as_i64()
        .and_then(|u| i32::try_from(u).ok())
        .ok_or_else(|| fail("failed"))?;
    let who = Authed::load(&st.db, user)
        .await?
        .ok_or_else(|| fail("failed"))?;
    let mut run = Run {
        party: ctx.row.payload["partyId"]
            .as_i64()
            .and_then(|p| i32::try_from(p).ok()),
        who,
        ctx: &ctx,
        said: ("", None),
        warning: None,
        lyrics: None,
    };
    run.begin().await?;
    run.state("searching").await;
    run.alive()?;
    let item = run.find_item().await?;
    run.alive()?;
    run.start_lyrics(item);
    run.reload().await?;
    let item = run.fetch_file(item).await?;
    run.alive()?;
    run.prepare(item).await?;
    run.alive()?;
    run.insert(item).await?;
    Ok(Some(json!({"state": "ready"})))
}

impl<'a> Run<'a> {
    /// A retry copies the payload of its source: what belongs to one run starts again.
    async fn begin(&self) -> Result<(), TaskError> {
        let id = self.ctx.row.id;
        if self.payload().await?["runOf"] != json!(id) {
            let fresh = json!({"runOf": id, "grabs": 0, "approvalId": null, "warning": null});
            task_store::patch_payload(&self.st().db, id, &fresh, None).await?;
        }
        Ok(())
    }

    /// The requester as they are now: a wait may have disabled or downgraded them.
    async fn reload(&mut self) -> Result<(), TaskError> {
        self.who = Authed::load(&self.st().db, self.who.user.id)
            .await?
            .ok_or_else(|| fail("failed"))?;
        Ok(())
    }

    fn st(&self) -> &'a AppState {
        &self.ctx.st
    }

    /// Read again: the body wrote to the payload since the row was loaded.
    async fn payload(&self) -> Result<Value, TaskError> {
        Ok(self.row().await?.payload)
    }

    async fn row(&self) -> Result<TaskRow, TaskError> {
        task_store::get(&self.st().db, self.ctx.row.id)
            .await?
            .ok_or_else(|| fail("failed"))
    }

    async fn announce(&self) {
        if let Ok(row) = self.row().await {
            announce(self.st(), &row).await;
        }
    }

    async fn state(&mut self, state: &'static str) {
        self.ctx.report(0, None);
        self.ctx.step(format!("{STEP_KEY}{state}"));
        self.said = (state, None);
        self.announce().await;
    }

    async fn progress(&mut self, pct: u64) {
        let pct = pct.min(100);
        if self.said.1 == Some(pct) {
            return;
        }
        self.ctx.report(pct, Some(100));
        self.said.1 = Some(pct);
        self.announce().await;
    }

    /// A step boundary: a stopped request does nothing more.
    fn alive(&self) -> Result<(), TaskError> {
        if self.ctx.cancel.is_cancelled() {
            return Err(TaskError::Cancelled);
        }
        Ok(())
    }

    async fn nap(&self, d: Duration) -> Result<(), TaskError> {
        tokio::select! {
            () = self.ctx.cancel.cancelled() => Err(TaskError::Cancelled),
            () = tokio::time::sleep(d) => Ok(()),
        }
    }

    async fn patch(&self, patch: Value, media: Option<i32>) -> Result<(), TaskError> {
        self.ctx.reset_recoveries().await?;
        task_store::patch_payload(&self.st().db, self.ctx.row.id, &patch, media).await?;
        Ok(())
    }

    async fn warn(&mut self, warning: &'static str) -> Result<(), TaskError> {
        self.warning = Some(warning);
        self.patch(json!({"warning": warning}), None).await
    }

    /// Step 1: the track the request is about, wanted in the library when it is a catalog hit.
    async fn find_item(&mut self) -> Result<i32, TaskError> {
        let p = self.payload().await?;
        let item = match p["itemId"].as_i64().or(p["source"]["itemId"].as_i64()) {
            Some(i) => i32::try_from(i).map_err(|_| fail("not_found"))?,
            None => self.want().await?,
        };
        let item = self.request_bare(item, &p).await?;
        crate::music::assert_track(self.st(), &self.who, item)
            .await
            .map_err(|_| fail("not_found"))?;
        let media = media_of(self.st(), item).await?;
        self.patch(json!({"itemId": item}), Some(media)).await?;
        Ok(item)
    }

    /// A library track without a file, asked by someone who cannot add media, is requested like a catalog hit.
    async fn request_bare(&mut self, item: i32, p: &Value) -> Result<i32, TaskError> {
        let st = self.st();
        if is_adder(&self.who)
            || p["source"]["itemId"].is_null()
            || store::track_file(&st.db, item).await?.is_some()
        {
            return Ok(item);
        }
        let named: Option<(String, Option<String>)> = sqlx::query_as(
            r#"SELECT td."recordingMbid"::text,
                      COALESCE((SELECT e.value FROM media_external_ids e
                                 WHERE e."mediaId" = td."mediaId" AND e.kind = 'album' AND e.provider = 'musicbrainz'),
                               (SELECT a."releaseGroupMbid"::text FROM album_details a WHERE a."mediaId" = td."mediaId"))
                 FROM track_details td
                WHERE td."itemId" = $1 AND td."recordingMbid" IS NOT NULL LIMIT 1"#,
        )
        .bind(item)
        .fetch_optional(&st.db)
        .await?;
        let (recording, album) = named
            .and_then(|(r, a)| Some((r, a?)))
            .ok_or_else(|| fail("no_source"))?;
        self.patch(json!({"recording": recording}), None).await?;
        let named = Named {
            provider: "musicbrainz".to_owned(),
            recording,
            album,
        };
        self.request_track(&named, p).await
    }

    async fn named(&self) -> Result<Named, TaskError> {
        let p = self.payload().await?;
        let s = &p["source"];
        let (provider, external) = (
            s["provider"].as_str().unwrap_or_default(),
            s["externalId"].as_str().unwrap_or_default(),
        );
        let st = self.st();
        let ns = st
            .namespaces()
            .parse(provider)
            .ok_or_else(|| fail("not_found"))?;
        let own_ids = |s: &Value| {
            s["releaseId"]
                .as_str()
                .or(s["albumExternalId"].as_str())
                .map(str::to_owned)
        };
        if st.metadata.of(ns).has_work(MediaKind::Album) {
            return Ok(Named {
                provider: provider.to_owned(),
                recording: external.to_owned(),
                album: own_ids(s).ok_or_else(|| fail("not_found"))?,
            });
        }
        let hit = resolve_hit(
            st,
            &self.who,
            &Resolve::recording(
                provider,
                external,
                s["title"].as_str().unwrap_or_default(),
                s["artist"].as_str(),
            ),
        )
        .await
        .map_err(|e| want_failure(&e))?;
        let album = hit["release"]["externalId"]
            .as_str()
            .or(hit["album"]["externalId"].as_str())
            .ok_or_else(|| fail("not_found"))?;
        Ok(Named {
            provider: hit["provider"].as_str().unwrap_or(provider).to_owned(),
            recording: hit["externalId"].as_str().unwrap_or(external).to_owned(),
            album: album.to_owned(),
        })
    }

    /// Wants the track of a catalog hit: directly for someone who adds media, else as a request (rule 46).
    async fn want(&mut self) -> Result<i32, TaskError> {
        let p = self.payload().await?;
        let named = self.named().await?;
        self.alive()?;
        self.patch(json!({"recording": named.recording}), None)
            .await?;
        let st = self.st();
        if is_adder(&self.who) {
            let mut body = json!({
                "provider": named.provider, "externalId": named.recording, "albumExternalId": named.album,
            });
            for key in ["libraryId", "folderId"] {
                if !p[key].is_null() {
                    body[key] = p[key].clone();
                }
            }
            let (media, item) = album_import::want_recording_item(st, &self.who, body)
                .await
                .map_err(|e| want_failure(&e))?;
            self.patch(json!({"recording": named.recording}), Some(media))
                .await?;
            return Ok(item);
        }
        self.request_track(&named, &p).await
    }

    async fn track_of(&self, recording: &str) -> Result<Option<i32>, TaskError> {
        let vis = crate::libraries::visibility(&self.st().db, &self.who).await?;
        let scope = Scope {
            media: None,
            visibility: Some(&vis),
        };
        Ok(
            want::item_of(&self.st().db, scope, Recording::Mbid(recording), false)
                .await?
                .map(|(_, item)| item),
        )
    }

    /// The track request of a user without Create Media: approved at once, or waiting for an approver.
    async fn request_track(&mut self, named: &Named, p: &Value) -> Result<i32, TaskError> {
        let st = self.st();
        let approval = match p["approvalId"].as_i64() {
            Some(id) => Some(id as i32),
            None => {
                let library = p["libraryId"]
                    .as_i64()
                    .and_then(|l| i32::try_from(l).ok())
                    .ok_or_else(|| fail("failed"))?;
                let profile = crate::profiles::resolve_audio_quality_profile_id(
                    &st.db,
                    crate::libraries::default_quality_profile(&st.db, library).await?,
                )
                .await
                .map_err(|e| want_failure(&e))?
                .ok_or_else(|| fail("failed"))?;
                let mut body = json!({
                    "mediaType": "album", "externalId": named.album, "title": p["title"],
                    "recordings": [named.recording],
                    "wants": [{"family": "audio", "qualityProfileId": profile}],
                });
                for key in ["libraryId", "folderId"] {
                    if !p[key].is_null() {
                        body[key] = p[key].clone();
                    }
                }
                let dto = crate::requests::dto::create_request(&st.namespaces(), body, false)
                    .map_err(|e| want_failure(&e))?;
                let key = dto.key();
                match crate::requests::flow::create(st, &self.who, dto).await {
                    Ok(row) if row["status"] == "pending" => row["id"].as_i64().map(|i| i as i32),
                    Ok(_) => None,
                    Err(e) if e.status() == StatusCode::FORBIDDEN => return Err(fail("quota")),
                    // Already requested: wait on the pending request that covers it, else the track is
                    // looked up below.
                    Err(e) if e.status() == StatusCode::CONFLICT => {
                        let cover =
                            crate::requests::flow::pending_cover(st, &key, &named.recording)
                                .await?;
                        // Nothing pending and nobody wanting the track: it was never approved.
                        let claimed = cover.is_some()
                            || crate::requests::flow::track_claimed(st, &key, &named.recording)
                                .await
                                .map_err(|e| want_failure(&e))?;
                        if !claimed {
                            return Err(fail("failed"));
                        }
                        cover
                    }
                    Err(e) => return Err(want_failure(&e)),
                }
            }
        };
        if let Some(id) = approval {
            self.patch(json!({"approvalId": id}), None).await?;
            self.state("approval").await;
            let waiting = Instant::now();
            loop {
                match crate::requests::flow::status_of(&st.db, id)
                    .await?
                    .as_deref()
                {
                    Some("pending") if waiting.elapsed() > APPROVAL_MAX => {
                        return Err(fail("declined"));
                    }
                    Some("pending") => self.nap(APPROVAL_POLL).await?,
                    Some("failed") => return Err(fail("failed")),
                    Some("declined" | "removed") | None => return Err(fail("declined")),
                    Some(_) => break,
                }
            }
            self.state("searching").await;
            self.reload().await?;
        }
        // The approved request creates the album: its track shows up within moments.
        for _ in 0..60 {
            if let Some(item) = self.track_of(&named.recording).await? {
                return Ok(item);
            }
            self.nap(POLL).await?;
        }
        Err(fail("not_found"))
    }

    /// Step 2: the lyrics are fetched while the audio is on its way (rule 45).
    fn start_lyrics(&mut self, item: i32) {
        let st = self.st().clone();
        self.lyrics = Some(tokio::spawn(async move {
            crate::lyrics::providers::fetch(&st, item, false, Priority::Interactive).await
        }));
    }

    /// Step 3: grabs the track on a direct source and waits for its file.
    async fn fetch_file(&mut self, mut item: i32) -> Result<i32, TaskError> {
        let st = self.st();
        if store::track_file(&st.db, item).await?.is_some() {
            return Ok(item);
        }
        let row = self.row().await?;
        let media = row.media_id.ok_or_else(|| fail("failed"))?;
        self.alive()?;
        let since = Utc::now();
        self.grab(media, item).await?;
        self.state("downloading").await;
        let recording = self.payload().await?["recording"]
            .as_str()
            .map(str::to_owned);
        let mut idle = Instant::now();
        let mut asked = Instant::now();
        let started = Instant::now();
        loop {
            if started.elapsed() > DOWNLOAD_MAX {
                return Err(fail("download_failed"));
            }
            let st = self.st();
            if store::track_file(&st.db, item).await?.is_some() {
                return Ok(item);
            }
            // The file may land on another track of the same recording.
            if let Some(rec) = &recording {
                let scope = Scope {
                    media: Some(media),
                    visibility: None,
                };
                let found = want::item_of(&st.db, scope, Recording::Mbid(rec), true).await?;
                if let Some((_, other)) = found.filter(|(_, i)| *i != item) {
                    item = other;
                    self.patch(json!({"itemId": item}), None).await?;
                    continue;
                }
            }
            match transfer(st, media, item, since).await? {
                Some((state, _)) if state == "failed" || state == "import_failed" => {
                    return Err(fail("download_failed"));
                }
                Some((_, progress)) => {
                    idle = Instant::now();
                    // 0 is a provider that reports no progress: no percent shows.
                    if progress > 0.0 {
                        self.progress((progress * 100.0).round() as u64).await;
                    }
                }
                None if idle.elapsed() > NO_TRANSFER => return Err(fail("download_failed")),
                // A transfer of another track holds the source: ask again once it lets go.
                None if asked.elapsed() > REACQUIRE => {
                    self.grab(media, item).await?;
                    asked = Instant::now();
                }
                None => {}
            }
            self.nap(POLL).await?;
        }
    }

    /// An acquisition counted in the payload: a transfer that keeps closing without the file ends the request.
    async fn grab(&self, media: i32, item: i32) -> Result<(), TaskError> {
        let grabs = self.payload().await?["grabs"].as_u64().unwrap_or(0);
        if grabs >= MAX_GRABS {
            return Err(fail("download_failed"));
        }
        if self.acquire(media, item).await? {
            self.patch(json!({"grabs": grabs + 1}), None).await?;
        }
        Ok(())
    }

    /// One fast acquisition of the track (rule 45): a busy or erroring provider is retried, a source-less one ends.
    /// True when a transfer was started or kept; a track another request's transfer holds is not a grab.
    async fn acquire(&self, media: i32, item: i32) -> Result<bool, TaskError> {
        let st = self.st();
        let target = crate::acquisition::context(
            st,
            media as u32,
            Some(Family::Audio),
            None,
            None,
            Some(item as u32),
        )
        .await
        .ok()
        .flatten()
        .ok_or_else(|| fail("no_source"))?;
        let ask = Ask {
            manual: true,
            fast: true,
            ..Ask::default()
        };
        for attempt in 0..=RETRIES {
            match st.plugins.acquire_with(&target, &ask).await {
                Outcome::Grabbed(_) | Outcome::Kept(_) => return Ok(true),
                Outcome::TimedOut(_) | Outcome::Skipped("in flight") => return Ok(false),
                // The dispatcher may start before the providers have booted.
                Outcome::Busy
                | Outcome::Cooling(_)
                | Outcome::Error(_)
                | Outcome::Skipped("no provider")
                    if attempt == RETRIES =>
                {
                    return Err(fail("no_source"));
                }
                Outcome::Busy
                | Outcome::Cooling(_)
                | Outcome::Error(_)
                | Outcome::Skipped("no provider") => self.nap(RETRY).await?,
                Outcome::NoRelease | Outcome::Skipped(_) => return Err(fail("no_source")),
            }
        }
        Err(fail("no_source"))
    }

    /// Step 4: the track goes to the front of the preparation queue and is waited for until its stems exist.
    async fn prepare(&mut self, item: i32) -> Result<(), TaskError> {
        let st = self.st();
        let file = store::track_file(&st.db, item)
            .await?
            .ok_or_else(|| fail("download_failed"))?;
        if ready(st, item).await? {
            return Ok(());
        }
        self.state("preparing").await;
        let start = jobs::enqueue(st, item, Opts::ALL, jobs::USER, None, None, false).await;
        store::touch(&st.db, file).await?;
        if matches!(start, jobs::Start::Refused(_)) {
            return self.warn("no_stems").await;
        }
        let mut quiet = 0;
        loop {
            let st = self.st();
            if ready(st, item).await? {
                return Ok(());
            }
            match jobs::active(&st.db, file).await? {
                Some(a) => {
                    quiet = 0;
                    if let Some(p) = a.progress {
                        self.progress(p.round() as u64).await;
                    }
                }
                None => quiet += 1,
            }
            if quiet >= 3 || jobs::failures(&st.db, file).await?.separate.is_some() {
                return self.warn("no_stems").await;
            }
            self.nap(POLL).await?;
        }
    }

    /// Step 5: into the party's programme as the requester; without a party the creating device queues it.
    async fn insert(&mut self, item: i32) -> Result<(), TaskError> {
        self.reload().await?;
        if let Some(mut h) = self.lyrics.take() {
            tokio::select! {
                () = self.ctx.cancel.cancelled() => {
                    h.abort();
                    return Err(TaskError::Cancelled);
                }
                _ = tokio::time::timeout(Duration::from_secs(20), &mut h) => {}
            }
            self.alive()?;
            if self.warning.is_none()
                && crate::lyrics::store::list(&self.st().db, item)
                    .await?
                    .is_empty()
            {
                self.warn("no_lyrics").await?;
            }
        }
        let Some(party) = self.party else {
            return Ok(());
        };
        let media = media_of(self.st(), item).await?;
        let row = Item {
            media_id: media,
            media_file_id: None,
            episode_id: None,
            item_id: Some(item),
        };
        match party::add_for(self.st(), &self.who, party, vec![row], Where::Last).await {
            Ok(_) if self.ctx.cancel.is_cancelled() => {
                // A stop that landed after the last check: the song does not stay.
                let _ = party::remove_for(self.st(), &self.who, party, item).await;
                Err(TaskError::Cancelled)
            }
            Ok(_) => Ok(()),
            Err(e) if e.code() == "party.error_in_programme" => self.warn("already_queued").await,
            Err(e) => Err(TaskError::Failed(e.code())),
        }
    }
}

async fn ready(st: &AppState, item: i32) -> sqlx::Result<bool> {
    Ok(store::ready_tracks(&st.db, &[item]).await?.contains(&item))
}

/// The newest open transfer of the track, or a failed one touched since `since`: its state and progress (0 to 1).
pub(super) async fn transfer(
    st: &AppState,
    media: i32,
    item: i32,
    since: chrono::DateTime<Utc>,
) -> sqlx::Result<Option<(String, f64)>> {
    sqlx::query_as(
        r#"SELECT state, progress FROM acquisition_queue
           WHERE "mediaId" = $1 AND ("itemIds" IS NULL OR $2 = ANY("itemIds")) AND "deletedAt" IS NULL
             AND (CASE WHEN state IN ('failed', 'import_failed') THEN "updatedAt" >= $3 AND ("finishedAt" IS NULL OR "finishedAt" >= $3)
                       ELSE "finishedAt" IS NULL END)
           ORDER BY id DESC LIMIT 1"#,
    )
    .bind(media)
    .bind(item)
    .bind(since)
    .fetch_optional(&st.db)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_state_follows_the_task_until_it_ends() {
        assert_eq!(
            state_of(
                TaskState::Running,
                Some("tasks.step.KaraokeRequest.downloading")
            ),
            "downloading"
        );
        assert_eq!(state_of(TaskState::Queued, None), "searching");
        assert_eq!(state_of(TaskState::Running, Some("odd")), "searching");
        assert_eq!(state_of(TaskState::Done, Some("preparing")), "ready");
        assert_eq!(state_of(TaskState::Failed, None), "failed");
        assert_eq!(state_of(TaskState::Cancelled, None), "cancelled");
    }

    #[test]
    fn only_known_codes_reach_the_wire() {
        assert_eq!(code_of("no_source"), "no_source");
        assert_eq!(code_of("tasks.error.karaoke.no_source"), "no_source");
        assert_eq!(code_of("party.error_ended"), "party.error_ended");
        assert_eq!(code_of("connection reset"), "failed");
    }

    #[test]
    fn a_body_names_a_track_or_a_hit_never_both() {
        let item = SingIn {
            item_id: Some(4),
            provider: None,
            external_id: None,
            album_external_id: None,
            release_id: None,
            title: None,
            artist: None,
            party_id: None,
            library_id: None,
            folder_id: None,
        };
        assert_eq!(source_of(&item).unwrap(), json!({"itemId": 4}));
        let both = SingIn {
            title: Some("Sample Song".into()),
            ..item
        };
        assert!(source_of(&both).is_err());
        let hit = SingIn {
            item_id: None,
            provider: Some("p".into()),
            external_id: Some("r1".into()),
            title: Some(" Sample Song ".into()),
            ..both
        };
        assert_eq!(
            source_of(&hit).unwrap(),
            json!({"provider": "p", "externalId": "r1", "title": "Sample Song"})
        );
        let long = SingIn {
            title: Some("x".repeat(MAX_TEXT + 1)),
            ..hit
        };
        assert!(source_of(&long).is_err());
    }
}
