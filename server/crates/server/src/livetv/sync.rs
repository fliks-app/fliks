//! A source sync (`livetv-sources.md` rules 33-44): single-flight, fetched, classified, upserted in one
//! transaction, then the account, adult-guard, vanished-group and logo passes.
use super::{
    access, lineup,
    model::{SOURCE_COLS, Source},
    net::Validators,
};
use crate::{
    jobs::{Command, queued_command},
    notifications,
    state::AppState,
    tasks::{self, NewTask, Origin, Outcome},
};
use axum::{
    Json,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use fliks_domain::js::iso;
use fliks_domain::livetv::sync::{
    AccountState, ChannelRow, Classified, Entry, GroupPattern, PatternField, Plan, StreamRow,
    account_state, classify_entries, plan_upsert,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};

/// A refresh returning less than this share of the known lineup is a truncated response.
const SHRINK_RATIO: f64 = 0.5;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncResult {
    pub ok: bool,
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub channel_count: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl SyncResult {
    fn failed(channel_count: i32, error: String) -> Self {
        Self {
            ok: false,
            added: 0,
            updated: 0,
            removed: 0,
            channel_count,
            error: Some(error),
        }
    }
}

#[derive(Debug)]
pub enum SyncError {
    /// 409 `errors.already_running`.
    Running,
    NotFound(i32),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for SyncError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

/// `Prefer: respond-async` among the request's preferences.
pub fn wants_async(headers: &HeaderMap) -> bool {
    headers
        .get_all("prefer")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|p| {
            p.split(';')
                .next()
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("respond-async"))
        })
}

/// A sync that ended `ok:false` is a failed task, like a thrown one.
pub async fn task_body(st: &AppState, id: i32, manual: bool) -> Result<Option<Value>, String> {
    match run(st, id, manual).await {
        Ok(r) if r.ok => Ok(serde_json::to_value(r).ok()),
        Ok(r) => Err(r.error.unwrap_or_default()),
        Err(e) => Err(format!("{e:?}")),
    }
}

/// Enqueues the task of a sync; a second request for the same source is `Running`.
/// `listed`: the 7.4.0 code wrote a command row for the async twin only.
pub async fn enqueue_task(
    st: &AppState,
    kind: &str,
    payload: Value,
    manual: bool,
    listed: bool,
) -> Result<i64, SyncError> {
    let origin = if manual {
        Origin::manual(None)
    } else {
        Origin::scheduled()
    };
    let origin = if manual && listed {
        origin
    } else {
        origin.unlisted()
    };
    let new = NewTask::new(kind).payload(payload).origin(origin);
    let out = tasks::enqueue_as(st, new, tasks::Entry::Route)
        .await
        .map_err(|e| match e {
            tasks::TaskError::Db(e) => e,
            e => sqlx::Error::Protocol(e.to_string()),
        })?;
    if out.outcome == Outcome::Refused {
        return Err(SyncError::Running);
    }
    Ok(out.id)
}

/// `enqueue_task` and the queued row of its task.
pub async fn enqueue(
    st: &AppState,
    kind: &str,
    payload: Value,
    manual: bool,
) -> Result<Command, SyncError> {
    let id = enqueue_task(st, kind, payload, manual, true).await?;
    Ok(queued_command(&st.db, id).await?)
}

/// The 202 of a `Prefer: respond-async` sync.
pub fn accepted(cmd: Command) -> Response {
    (
        StatusCode::ACCEPTED,
        [("preference-applied", "respond-async")],
        Json(cmd),
    )
        .into_response()
}

pub async fn find_source(db: &PgPool, id: i32) -> sqlx::Result<Option<Source>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SOURCE_COLS}, password FROM livetv_sources WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(db)
    .await
}

pub async fn setting_int(db: &PgPool, key: &str, default: i64) -> sqlx::Result<i64> {
    let raw = crate::settings::text(db, key).await?;
    Ok(raw
        .as_deref()
        .and_then(fliks_domain::js::parse_int)
        .unwrap_or(default))
}

/// `manual`: an admin asked for it, so a lineup that shrank by half is taken as the new lineup.
/// Runs as a task and waits for its end; a sync already queued or running for the source is `Running`.
pub async fn sync(st: &AppState, id: i32, manual: bool) -> Result<SyncResult, SyncError> {
    let source = find_source(&st.db, id)
        .await?
        .ok_or(SyncError::NotFound(id))?;
    let task = enqueue_task(
        st,
        "LiveTvSourceSync",
        json!({"sourceId": id}),
        manual,
        false,
    )
    .await?;
    let ended = tasks::wait_for(st, task)
        .await
        .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
    Ok(ended_result(&ended, source.channel_count))
}

/// The result a finished sync task carries, or the failure it ended with.
fn ended_result(ended: &tasks::Ended, channel_count: i32) -> SyncResult {
    match (ended.state, &ended.result) {
        (tasks::TaskState::Done, Some(r)) => serde_json::from_value(r.clone())
            .unwrap_or_else(|_| SyncResult::failed(channel_count, String::new())),
        _ => SyncResult::failed(
            channel_count,
            ended
                .error
                .as_ref()
                .and_then(|e| e["key"].as_str())
                .unwrap_or_default()
                .to_owned(),
        ),
    }
}

/// The async twin of `sync`: the queued row of a sync that runs on.
pub async fn start(st: &AppState, id: i32, manual: bool) -> Result<Command, SyncError> {
    find_source(&st.db, id)
        .await?
        .ok_or(SyncError::NotFound(id))?;
    enqueue(st, "LiveTvSourceSync", json!({"sourceId": id}), manual).await
}

async fn mark(db: &PgPool, id: i32, ok: bool, error: Option<&str>) -> sqlx::Result<()> {
    sqlx::query(r#"UPDATE livetv_sources SET "lastSyncAt" = now(), "lastSyncStatus" = $2, "lastSyncError" = $3 WHERE id = $1"#)
        .bind(id)
        .bind(if ok { "ok" } else { "error" })
        .bind(error)
        .execute(db)
        .await
        .map(drop)
}

fn pattern(raw: &Option<String>, side: &str, source: &Source) -> Option<GroupPattern> {
    let p = raw.as_deref().filter(|p| !p.is_empty())?;
    match GroupPattern::compile(p) {
        Ok(g) => Some(g),
        Err(_) => {
            let outcome = if side == "include" {
                "every group imports"
            } else {
                "nothing is excluded"
            };
            tracing::warn!(
                "Source #{} {side}GroupsPattern is invalid, ignoring it ({outcome})",
                source.id
            );
            None
        }
    }
}

/// Patterns as the sync reads them: an invalid one, or one that hits the backtrack limit, is ignored for the run.
fn classify(source: &Source, entries: Vec<Entry>) -> Classified {
    let mut include = pattern(&source.include_groups_pattern, "include", source);
    let mut exclude = pattern(&source.exclude_groups_pattern, "exclude", source);
    loop {
        match classify_entries(entries.clone(), include.as_ref(), exclude.as_ref()) {
            Ok(c) => return c,
            Err((field, msg)) => {
                tracing::warn!(
                    "Source #{} group pattern gave up ({msg}), ignoring it",
                    source.id
                );
                match field {
                    PatternField::Include => include = None,
                    PatternField::Exclude => exclude = None,
                }
            }
        }
    }
}

async fn run(st: &AppState, id: i32, manual: bool) -> Result<SyncResult, SyncError> {
    let db = &st.db;
    let source = find_source(db, id).await?.ok_or(SyncError::NotFound(id))?;
    let conn = lineup::Conn {
        kind: source.kind.clone(),
        url: source.url.clone(),
        username: source.username.clone(),
        password: source.password.clone(),
        user_agent: source.user_agent.clone(),
        referer: source.referer.clone(),
    };
    let validators = Validators {
        etag: source.playlist_etag.as_deref(),
        last_modified: source.playlist_last_modified.as_deref(),
    };
    let fetched = match lineup::fetch(&conn, &validators, false).await {
        Ok(f) => f,
        Err(message) => {
            mark(db, id, false, Some(&message)).await?;
            tracing::warn!("Sync \"{}\" failed: {message}", source.name);
            return Ok(SyncResult::failed(source.channel_count, message));
        }
    };
    let lineup::Fetched::Lineup(fetched) = fetched else {
        mark(db, id, true, None).await?;
        tracing::info!("Sync \"{}\": not modified, lineup unchanged", source.name);
        maybe_expire_vanished(st).await;
        return Ok(SyncResult {
            ok: true,
            added: 0,
            updated: 0,
            removed: 0,
            channel_count: source.channel_count,
            error: None,
        });
    };
    let Classified {
        live,
        on_demand_count,
        groups,
    } = classify(&source, fetched.entries.clone());
    if !manual
        && source.channel_count > 0
        && (live.len() as f64) < f64::from(source.channel_count) * SHRINK_RATIO
    {
        let message = format!(
            "refresh returned {} live entries against {} known: treating it as a truncated response and keeping the current lineup",
            live.len(),
            source.channel_count
        );
        mark(db, id, false, Some(&message)).await?;
        tracing::warn!("Sync \"{}\" refused: {message}", source.name);
        return Ok(SyncResult::failed(source.channel_count, message));
    }
    let stale_days = setting_int(db, "livetv_stale_stream_days", 7).await?;
    let now = Utc::now();
    let new_expires = fetched.expires_at.or(source.expires_at);
    let new_status = fetched
        .account_status
        .clone()
        .or(source.account_status.clone());
    let mut tx = db.begin().await?;
    let counts = upsert(&mut tx, &source, &live, now, stale_days).await?;
    notify_account(st, &source, new_expires, new_status.as_deref());
    let max_streams = match fetched.max_connections {
        Some(n) if n != 0 && !source.max_streams_is_manual => n,
        _ => source.max_streams,
    };
    // Xtream guide urls carry the panel password: they are derived on demand, never stored.
    let guide_urls = if source.kind == "xtream" {
        vec![]
    } else {
        fetched.guide_urls.clone()
    };
    sqlx::query(
        r#"UPDATE livetv_sources SET "lastSyncAt" = $2, "lastSyncStatus" = 'ok', "lastSyncError" = NULL,
           "channelCount" = $3, "guideUrls" = $4, "playlistEtag" = $5, "playlistLastModified" = $6,
           "expiresAt" = $7, "accountStatus" = $8, "maxStreams" = $9 WHERE id = $1"#,
    )
    .bind(id)
    .bind(now)
    .bind(live.len() as i32)
    .bind(sqlx::types::Json(guide_urls))
    .bind(&fetched.playlist_etag)
    .bind(&fetched.playlist_last_modified)
    .bind(new_expires)
    .bind(new_status)
    .bind(max_streams)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    super::session::revoke_lost_access(st).await;
    super::recordings::schedule::guide_changed(st).await;
    tracing::info!(
        "Sync \"{}\": added={} updated={} removed={} (live={} onDemandSkipped={on_demand_count})",
        source.name,
        counts.0,
        counts.1,
        counts.2,
        live.len()
    );
    adult_guard(st, &source, groups.iter().map(|g| g.name.clone()).collect()).await;
    maybe_expire_vanished(st).await;
    super::logos::cache_source(st, id).await;
    Ok(SyncResult {
        ok: true,
        added: counts.0,
        updated: counts.1,
        removed: counts.2,
        channel_count: live.len() as i32,
        error: None,
    })
}

type Counts = (usize, usize, usize);

/// Rule 38: the plan of `plan_upsert`, written set-based inside the caller's transaction.
async fn upsert(
    tx: &mut Transaction<'_, Postgres>,
    source: &Source,
    entries: &[Entry],
    now: DateTime<Utc>,
    stale_days: i64,
) -> sqlx::Result<Counts> {
    let (streams, channels) = load_rows(tx, source.id).await?;
    let plan = plan_upsert(entries, &streams, &channels, now, stale_days);
    apply_plan(tx, source, entries, &plan, now).await
}

/// The stream rows of the source and every channel with its stream counts.
async fn load_rows(
    tx: &mut Transaction<'_, Postgres>,
    source_id: i32,
) -> sqlx::Result<(Vec<StreamRow>, Vec<ChannelRow>)> {
    type StreamRaw = (i32, Option<i32>, String, Option<DateTime<Utc>>);
    let existing: Vec<StreamRaw> = sqlx::query_as(
        r#"SELECT id, "channelId", "externalId", "lastSeenAt" FROM livetv_channel_streams WHERE "sourceId" = $1"#,
    )
    .bind(source_id)
    .fetch_all(&mut **tx)
    .await?;
    let streams: Vec<StreamRow> = existing
        .into_iter()
        .filter_map(|(id, channel, external_id, last_seen_at)| {
            Some(StreamRow {
                id,
                channel_id: channel?,
                external_id,
                last_seen_at,
            })
        })
        .collect();
    type ChannelRaw = (i32, String, Option<String>, String, Option<String>);
    let chans: Vec<ChannelRaw> = sqlx::query_as(
        r#"SELECT id, name, "groupName", "groupNameSource", "guideChannelId" FROM livetv_channels ORDER BY id"#,
    )
    .fetch_all(&mut **tx)
    .await?;
    let links: Vec<(Option<i32>, Option<i32>)> =
        sqlx::query_as(r#"SELECT "channelId", "sourceId" FROM livetv_channel_streams"#)
            .fetch_all(&mut **tx)
            .await?;
    let mut total: std::collections::HashMap<i32, usize> = Default::default();
    let mut mine: std::collections::HashSet<i32> = Default::default();
    for (channel, src) in links {
        let Some(channel) = channel else { continue };
        *total.entry(channel).or_default() += 1;
        if src == Some(source_id) {
            mine.insert(channel);
        }
    }
    let channels: Vec<ChannelRow> = chans
        .into_iter()
        .map(
            |(id, name, group_name, group_source, guide_channel_id)| ChannelRow {
                id,
                name,
                group_name,
                group_is_manual: group_source == "manual",
                guide_channel_id,
                stream_count: total.get(&id).copied().unwrap_or(0),
                has_stream_of_source: mine.contains(&id),
            },
        )
        .collect();
    Ok((streams, channels))
}

async fn apply_plan(
    tx: &mut Transaction<'_, Postgres>,
    source: &Source,
    entries: &[Entry],
    plan: &Plan,
    now: DateTime<Utc>,
) -> sqlx::Result<Counts> {
    let e = |i: usize| &entries[i];
    // New channels first: their ids pair with the entries by row order.
    let new_ids: Vec<i32> = if plan.new_channels.is_empty() {
        vec![]
    } else {
        let pick = |f: fn(&Entry) -> Option<String>| {
            plan.new_channels
                .iter()
                .map(|i| f(e(*i)))
                .collect::<Vec<_>>()
        };
        sqlx::query_scalar(
            r#"INSERT INTO livetv_channels (name, number, "logoPath", "groupName", enabled, "guideChannelId", "guideMatchKind", "guideShiftMinutes")
               SELECT t.name, t.number, t.logo, t.grp, false, t.guide, NULL, t.shift
               FROM UNNEST($1::text[], $2::int[], $3::text[], $4::text[], $5::text[], $6::int[]) WITH ORDINALITY
                    AS t(name, number, logo, grp, guide, shift, ord)
               ORDER BY t.ord RETURNING id"#,
        )
        .bind(plan.new_channels.iter().map(|i| e(*i).name.clone()).collect::<Vec<_>>())
        .bind(plan.new_channels.iter().map(|i| e(*i).number).collect::<Vec<_>>())
        .bind(pick(|x| x.logo.clone()))
        .bind(plan.new_channels.iter().map(|i| e(*i).group_name.clone()).collect::<Vec<_>>())
        .bind(pick(|x| x.tvg_id.clone()))
        .bind(plan.new_channels.iter().map(|i| e(*i).shift_minutes).collect::<Vec<_>>())
        .fetch_all(&mut **tx)
        .await?
    };
    // (channel, entry, priority) of every stream added: the folds first, then one per new channel.
    let mut added: Vec<(i32, usize, i32)> = plan.folds.clone();
    added.extend(
        new_ids
            .iter()
            .zip(&plan.new_channels)
            .map(|(c, i)| (*c, *i, 0)),
    );
    if !added.is_empty() {
        sqlx::query(
            r#"INSERT INTO livetv_channel_streams ("channelId", "sourceId", "externalId", url, priority, "qualityLabel", "providerName", "userAgent", referer, "lastSeenAt")
               SELECT t.channel, $1, t.ext, t.url, t.priority, t.quality, t.name, t.ua, t.referer, $2
               FROM UNNEST($3::int[], $4::text[], $5::text[], $6::int[], $7::text[], $8::text[], $9::text[], $10::text[])
                    AS t(channel, ext, url, priority, quality, name, ua, referer)"#,
        )
        .bind(source.id)
        .bind(now)
        .bind(added.iter().map(|a| a.0).collect::<Vec<_>>())
        .bind(added.iter().map(|a| e(a.1).external_id.clone()).collect::<Vec<_>>())
        .bind(added.iter().map(|a| e(a.1).url.clone()).collect::<Vec<_>>())
        .bind(added.iter().map(|a| a.2).collect::<Vec<_>>())
        .bind(added.iter().map(|a| e(a.1).quality_label.clone()).collect::<Vec<_>>())
        .bind(added.iter().map(|a| e(a.1).name.clone()).collect::<Vec<_>>())
        .bind(added.iter().map(|a| e(a.1).user_agent.clone()).collect::<Vec<_>>())
        .bind(added.iter().map(|a| e(a.1).referer.clone()).collect::<Vec<_>>())
        .execute(&mut **tx)
        .await?;
    }
    if !plan.updates.is_empty() {
        sqlx::query(
            r#"UPDATE livetv_channel_streams s SET "externalId" = t.ext, url = t.url, "providerName" = t.name,
                      "qualityLabel" = t.quality, "userAgent" = t.ua, referer = t.referer, "lastSeenAt" = $1
               FROM UNNEST($2::int[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[], $8::text[])
                    AS t(id, url, name, quality, ua, referer, ext)
               WHERE s.id = t.id"#,
        )
        .bind(now)
        .bind(plan.updates.iter().map(|u| u.0).collect::<Vec<_>>())
        .bind(plan.updates.iter().map(|u| e(u.1).url.clone()).collect::<Vec<_>>())
        .bind(plan.updates.iter().map(|u| e(u.1).name.clone()).collect::<Vec<_>>())
        .bind(plan.updates.iter().map(|u| e(u.1).quality_label.clone()).collect::<Vec<_>>())
        .bind(plan.updates.iter().map(|u| e(u.1).user_agent.clone()).collect::<Vec<_>>())
        .bind(plan.updates.iter().map(|u| e(u.1).referer.clone()).collect::<Vec<_>>())
        .bind(plan.updates.iter().map(|u| e(u.1).external_id.clone()).collect::<Vec<_>>())
        .execute(&mut **tx)
        .await?;
    }
    if !plan.patches.is_empty() {
        sqlx::query(
            r#"UPDATE livetv_channels c SET "guideChannelId" = t.guide, "groupName" = t.grp
               FROM UNNEST($1::int[], $2::text[], $3::text[]) AS t(id, guide, grp) WHERE c.id = t.id"#,
        )
        .bind(plan.patches.iter().map(|p| p.0).collect::<Vec<_>>())
        .bind(plan.patches.iter().map(|p| p.1.clone()).collect::<Vec<_>>())
        .bind(plan.patches.iter().map(|p| p.2.clone()).collect::<Vec<_>>())
        .execute(&mut **tx)
        .await?;
    }
    if !plan.removed_streams.is_empty() {
        sqlx::query("DELETE FROM livetv_channel_streams WHERE id = ANY($1)")
            .bind(&plan.removed_streams)
            .execute(&mut **tx)
            .await?;
        delete_orphans(tx, &plan.affected_channels).await?;
    }
    Ok((plan.added(), plan.updates.len(), plan.removed_streams.len()))
}

/// Channels of `ids` left with no stream at all (their prefs cascade).
pub async fn delete_orphans(tx: &mut Transaction<'_, Postgres>, ids: &[i32]) -> sqlx::Result<()> {
    sqlx::query(
        r#"DELETE FROM livetv_channels c WHERE c.id = ANY($1)
           AND NOT EXISTS (SELECT 1 FROM livetv_channel_streams s WHERE s."channelId" = c.id)"#,
    )
    .bind(ids)
    .execute(&mut **tx)
    .await
    .map(drop)
}

/// Only a change to `expired` or `expiring` is told, never a repeat of the same state.
fn notify_account(
    st: &AppState,
    source: &Source,
    expires: Option<DateTime<Utc>>,
    status: Option<&str>,
) {
    let now = Utc::now();
    let before = account_state(source.expires_at, source.account_status.as_deref(), now);
    let after = account_state(expires, status, now);
    if before == after {
        return;
    }
    let event = match after {
        AccountState::Expired => "livetv.account_expired",
        AccountState::Expiring => "livetv.account_expiring",
        AccountState::Ok => return,
    };
    notifications::dispatch(
        &st.db,
        event,
        notifications::payload!({"sourceName": source.name, "expiresAt": expires.map(iso)}),
    );
}

async fn adult_guard(st: &AppState, source: &Source, groups: Vec<String>) {
    let error = match access::restrict_adult_groups(st, &groups).await {
        Ok(_) => None,
        Err(e) => {
            tracing::error!(
                "Adult-group restriction pass failed for \"{}\": {e}",
                source.name
            );
            notifications::dispatch(
                &st.db,
                "livetv.adult_guard_failed",
                notifications::payload!({"sourceName": source.name}),
            );
            Some(e)
        }
    };
    if error.is_none() && source.last_adult_guard_error.is_none() {
        return;
    }
    if let Err(e) =
        sqlx::query(r#"UPDATE livetv_sources SET "lastAdultGuardError" = $2 WHERE id = $1"#)
            .bind(source.id)
            .bind(error)
            .execute(&st.db)
            .await
    {
        tracing::warn!("adult guard error of source #{} not stored: {e}", source.id);
    }
}

/// The sweep runs only when every enabled source last synced fine: a partial view must never look like a vanished group.
pub async fn maybe_expire_vanished(st: &AppState) {
    let go = async {
        let statuses: Vec<String> =
            sqlx::query_scalar(r#"SELECT "lastSyncStatus" FROM livetv_sources WHERE enabled"#)
                .fetch_all(&st.db)
                .await
                .map_err(|e| e.to_string())?;
        if statuses.is_empty() || statuses.iter().any(|s| s != "ok") {
            return Ok::<_, String>(());
        }
        let live: Vec<String> = sqlx::query_scalar(
            r#"SELECT DISTINCT "groupName" FROM livetv_channels c
               WHERE EXISTS (SELECT 1 FROM livetv_channel_streams s WHERE s."channelId" = c.id) AND "groupName" IS NOT NULL"#,
        )
        .fetch_all(&st.db)
        .await
        .map_err(|e| e.to_string())?;
        access::expire_vanished_groups(st, &live).await.map(drop)
    };
    if let Err(e) = go.await {
        tracing::warn!("Vanished-group cleanup pass failed: {e}");
    }
}
