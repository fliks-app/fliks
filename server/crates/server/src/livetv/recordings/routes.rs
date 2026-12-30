//! The recording and rule routes (`livetv-recordings.md`). A user sees and changes what they asked for;
//! Manage Settings sees all.
use super::{
    MAX_PAD, Plan, Recording, With, changed, drive, find, is_restricted, library_for, padding,
    restricted_groups,
    schedule::{self, Channel, Rule},
};
use crate::{
    http::{
        AppError,
        auth::{Authed, SessionAuthed},
        validate::{PathParams, ValidJson, int_param},
    },
    libraries::accessible_library_ids,
    livetv::{
        channels::not_found as channel_not_found,
        dto::{Body, Opt},
        model::Program,
        session::find_playable,
    },
    state::AppState,
};
use axum::{Json, extract::State, http::StatusCode};
use chrono::{DateTime, Duration, Utc};
use fliks_domain::{
    acl::{Action, Subject},
    livetv::{
        recording::{is_series, series_key},
        recording_plan::Slot,
    },
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::FromRow;
use std::collections::{HashMap, HashSet};

const KINDS: [&str; 2] = ["movie", "series"];

struct Who {
    id: i32,
    admin: bool,
}

fn who(a: &Authed) -> Result<Who, AppError> {
    a.require(Action::Read, Subject::LiveTvChannel)?;
    Ok(Who {
        id: a.user.id,
        admin: a.perms.can(Action::Manage, &Subject::Settings),
    })
}

fn missing(id: i32) -> AppError {
    AppError::not_found(format!("Recording #{id} not found"))
}

fn conflict(message: &str) -> AppError {
    AppError::conflict(message.to_owned())
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Request {
    recording_id: i32,
    user_id: i32,
    rule_id: Option<i32>,
}

/// What the caller is to a row.
#[derive(Default, Clone, Copy)]
struct Stake {
    mine: bool,
    /// Alone to have asked, or an administrator: may act for everyone.
    sole: bool,
    rule: Option<i32>,
}

async fn stakes(st: &AppState, w: &Who, ids: &[i32]) -> sqlx::Result<HashMap<i32, Stake>> {
    let requests: Vec<Request> = sqlx::query_as(
        r#"SELECT "recordingId", "userId", "ruleId" FROM livetv_recording_requests
           WHERE "recordingId" = ANY($1) AND "userId" IS NOT NULL AND NOT "left""#,
    )
    .bind(ids)
    .fetch_all(&st.db)
    .await?;
    let mut asking: HashMap<i32, Vec<Request>> = HashMap::new();
    for r in requests {
        asking.entry(r.recording_id).or_default().push(r);
    }
    Ok(ids
        .iter()
        .map(|&id| {
            let asking = asking.get(&id).map_or(&[][..], Vec::as_slice);
            let mine = asking.iter().any(|r| r.user_id == w.id);
            let alone = mine && asking.iter().all(|r| r.user_id == w.id);
            let rule = asking
                .iter()
                .filter(|r| r.user_id == w.id)
                .find_map(|r| r.rule_id);
            let stake = Stake {
                mine,
                sole: w.admin || alone,
                rule,
            };
            (id, stake)
        })
        .collect())
}

#[derive(Serialize)]
struct Can {
    edit: bool,
    stop: bool,
    delete: bool,
    retry: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View<'a> {
    #[serde(flatten)]
    row: &'a Recording,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan: Option<Plan>,
    mine: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    rule_id: Option<i32>,
    can: Can,
}

/// The rows the caller may see, as the routes send them.
async fn views(st: &AppState, w: &Who, rows: &[Recording]) -> Result<Vec<Value>, AppError> {
    let active = super::active(&st.db).await?;
    let slots = drive::planned(st, &active).await?;
    let ids: Vec<i32> = rows.iter().chain(&active).map(|r| r.id).collect();
    let stakes = stakes(st, w, &ids).await?;
    let failed: Vec<(i32, Option<String>)> = rows
        .iter()
        .filter(|r| r.state == "failed")
        .map(|r| (r.id, r.staging_dir.clone()))
        .collect();
    let kept: HashSet<i32> = tokio::task::spawn_blocking(move || {
        let kept = failed
            .into_iter()
            .filter(|(_, dir)| drive::has_parts(dir.as_deref()));
        kept.map(|(id, _)| id).collect()
    })
    .await
    .unwrap_or_default();
    Ok(render(w, rows.iter(), &active, &slots, &stakes, &kept))
}

/// `views` from what is already read: `active` is every planned row, `stakes` covers it and `rows`,
/// `kept` is the failed rows that still have parts.
fn render<'a>(
    w: &Who,
    rows: impl Iterator<Item = &'a Recording>,
    active: &[Recording],
    slots: &HashMap<i32, Slot>,
    stakes: &HashMap<i32, Stake>,
    kept: &HashSet<i32>,
) -> Vec<Value> {
    let stake = |id: i32| stakes.get(&id).copied().unwrap_or_default();
    rows.filter(|r| w.admin || stake(r.id).mine)
        .map(|row| {
            let s = stake(row.id);
            let plan = slots.get(&row.id).map(|slot| Plan {
                status: slot.status,
                starts_at: slot.starts,
                ends_at: slot.ends,
                with: slot
                    .with
                    .iter()
                    .filter_map(|id| active.iter().find(|o| o.id == *id))
                    .map(|o| With {
                        id: o.id,
                        // Someone else's recording shows its time, not its title.
                        title: (w.admin || stake(o.id).mine).then(|| o.title.clone()),
                        starts_at: o.starts_at,
                        ends_at: o.ends_at,
                    })
                    .collect(),
            });
            let failed = row.state == "failed";
            let can = Can {
                edit: row.active() && s.sole,
                stop: row.state == "recording" && s.sole,
                delete: row.state != "importing" && (s.mine || w.admin) && (!failed || s.sole),
                retry: failed && s.sole && kept.contains(&row.id),
            };
            let view = View {
                row,
                plan,
                mine: s.mine,
                rule_id: s.rule,
                can,
            };
            serde_json::to_value(view).expect("recording")
        })
        .collect()
}

async fn view(st: &AppState, w: &Who, id: i32) -> Result<Value, AppError> {
    let row = find(&st.db, id).await?.ok_or_else(|| missing(id))?;
    views(st, w, &[row]).await?.pop().ok_or_else(|| missing(id))
}

/// A row the caller has a part in, with that part.
async fn owned(st: &AppState, w: &Who, id: &str) -> Result<(Recording, Stake), AppError> {
    let id = int_param(id)?;
    let row = find(&st.db, id).await?.ok_or_else(|| missing(id))?;
    let stake = stakes(st, w, &[id]).await?.remove(&id).unwrap_or_default();
    if !stake.mine && !w.admin {
        return Err(missing(id));
    }
    Ok((row, stake))
}

fn everyone(stake: Stake) -> Result<(), AppError> {
    stake
        .sole
        .then_some(())
        .ok_or_else(|| AppError::forbidden("Others asked for this recording too"))
}

#[utoipa::path(get, path = "/api/livetv/recordings", responses((status = 200)))]
pub async fn list(State(st): State<AppState>, a: Authed) -> Result<Json<Value>, AppError> {
    let w = who(&a)?;
    // A cancelled row or a cleared line is only there for the rules and retention.
    let rows: Vec<Recording> = sqlx::query_as(
        r#"SELECT * FROM livetv_recordings r WHERE state <> 'cancelled' AND EXISTS
             (SELECT 1 FROM livetv_recording_requests q WHERE q."recordingId" = r.id AND NOT q."left")
           ORDER BY "startsAt", id"#,
    )
    .fetch_all(&st.db)
    .await?;
    Ok(Json(json!({"items": views(&st, &w, &rows).await?})))
}

/// The guide programme at `startsAt` on a channel the caller may watch.
async fn airing(
    st: &AppState,
    a: &Authed,
    channel: i32,
    starts: DateTime<Utc>,
) -> Result<(Channel, Program), AppError> {
    let found = find_playable(st, a, channel).await?;
    if found.is_none() {
        return Err(channel_not_found(channel));
    }
    let ch = schedule::channels(&st.db, &[channel])
        .await?
        .pop()
        .ok_or_else(|| channel_not_found(channel))?;
    let guide = schedule::guide_of(
        &st.db,
        std::slice::from_ref(&ch),
        starts,
        starts + Duration::seconds(1),
    )
    .await?;
    let programme = guide
        .get(&channel)
        .into_iter()
        .flatten()
        .find(|p| p.starts_at == starts && p.ends_at > Utc::now())
        .cloned()
        .ok_or_else(|| AppError::not_found("Programme not found"))?;
    Ok((ch, programme))
}

/// The library the caller's recording lands in, or why it cannot be asked for.
async fn target(
    st: &AppState,
    a: &Authed,
    ch: &Channel,
    kind: &str,
) -> Result<(bool, i32), AppError> {
    let restricted = is_restricted(&restricted_groups(&st.db).await?, ch.group_name.as_deref());
    let refused = |code| AppError::coded(StatusCode::CONFLICT, code, json!({}));
    let Some(library) = library_for(&st.db, restricted, kind).await? else {
        return Err(refused(if restricted {
            "livetv_recording_restricted"
        } else {
            "livetv_recording_no_library"
        }));
    };
    if !accessible_library_ids(&st.db, a).await?.contains(&library) {
        return Err(refused("livetv_recording_no_access"));
    }
    Ok((restricted, library))
}

fn guess(p: &Program) -> &'static str {
    let series = is_series(
        p.episode_number.is_some(),
        p.series_id.is_some(),
        p.subtitle.is_some(),
        &p.categories.0,
        p.year,
        (p.ends_at - p.starts_at).num_minutes(),
    );
    if series { "series" } else { "movie" }
}

fn minutes(b: &mut Body, key: &str) -> Option<i32> {
    let v = b.opt_int(key, Some(0)).val()?;
    if v > MAX_PAD {
        b.reject(format!("{key} must not be greater than {MAX_PAD}"));
    }
    i32::try_from(v).ok()
}

/// `channelId` and `startsAt` name the airing.
fn airing_fields(b: &mut Body) -> (Option<i32>, Option<DateTime<Utc>>) {
    let channel = b
        .int("channelId", Some(1))
        .and_then(|c| i32::try_from(c).ok());
    let starts = b
        .string("startsAt")
        .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
        .map(|d| d.to_utc());
    if starts.is_none() {
        b.reject("startsAt must be a valid ISO 8601 date string");
    }
    (channel, starts)
}

#[utoipa::path(post, path = "/api/livetv/recordings", responses((status = 201), (status = 200)))]
pub async fn create(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    ValidJson(body): ValidJson<Value>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let w = who(&a)?;
    let mut b = Body::new(
        &body,
        &[
            "channelId",
            "startsAt",
            "mediaType",
            "padBefore",
            "padAfter",
        ],
    );
    let (channel, starts) = airing_fields(&mut b);
    let kind = b.opt_one_of("mediaType", &KINDS).val();
    let (before, after) = (minutes(&mut b, "padBefore"), minutes(&mut b, "padAfter"));
    b.finish()?;
    let (Some(channel), Some(starts)) = (channel, starts) else {
        return Err(AppError::bad_request("channelId and startsAt are required"));
    };
    let (ch, programme) = airing(&st, &a, channel, starts).await?;
    let kind = kind.unwrap_or_else(|| guess(&programme).to_owned());
    let (restricted, library) = target(&st, &a, &ch, &kind).await?;
    let defaults = padding(&st.db).await?;
    let pads = (before.unwrap_or(defaults.0), after.unwrap_or(defaults.1));
    let edit = st.livetv.recordings.edit.lock().await;
    let mut tx = st.db.begin().await?;
    let (id, new, joined) =
        schedule::upsert(&mut tx, &ch, &programme, &kind, pads, restricted, library).await?;
    // Joining: what the row lands in must be open to the caller too.
    if !new {
        let open = accessible_library_ids(&st.db, &a).await?;
        if !joined.is_some_and(|l| open.contains(&l)) {
            return Err(AppError::coded(
                StatusCode::CONFLICT,
                "livetv_recording_no_access",
                json!({}),
            ));
        }
    }
    schedule::request_by_hand(&mut tx, id, w.id).await?;
    tx.commit().await?;
    drop(edit);
    changed(&st);
    let status = if new {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(view(&st, &w, id).await?)))
}

#[utoipa::path(patch, path = "/api/livetv/recordings/{id}", responses((status = 200)))]
pub async fn update(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    id: PathParams<String>,
    ValidJson(body): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    let w = who(&a)?;
    let mut b = Body::new(&body, &["padBefore", "padAfter"]);
    let (before, after) = (minutes(&mut b, "padBefore"), minutes(&mut b, "padAfter"));
    b.finish()?;
    let (row, stake) = owned(&st, &w, &id.0).await?;
    everyone(stake)?;
    if !row.active() {
        return Err(conflict("Already over"));
    }
    if row.state == "recording" && before.is_some() {
        return Err(conflict("Already recording"));
    }
    sqlx::query(
        r#"UPDATE livetv_recordings SET "padBefore" = COALESCE($2, "padBefore"), "padAfter" = COALESCE($3, "padAfter")
           WHERE id = $1"#,
    )
    .bind(row.id)
    .bind(before)
    .bind(after)
    .execute(&st.db)
    .await?;
    changed(&st);
    Ok(Json(view(&st, &w, row.id).await?))
}

#[utoipa::path(post, path = "/api/livetv/recordings/{id}/stop", responses((status = 200)))]
pub async fn stop(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    id: PathParams<String>,
) -> Result<Json<Value>, AppError> {
    let w = who(&a)?;
    let (row, stake) = owned(&st, &w, &id.0).await?;
    everyone(stake)?;
    if row.state != "recording" || !drive::finish(&st, &row, None).await? {
        return Err(conflict("Not recording"));
    }
    Ok(Json(view(&st, &w, row.id).await?))
}

#[utoipa::path(post, path = "/api/livetv/recordings/{id}/retry", responses((status = 200)))]
pub async fn retry(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    id: PathParams<String>,
) -> Result<Json<Value>, AppError> {
    let w = who(&a)?;
    let (row, stake) = owned(&st, &w, &id.0).await?;
    everyone(stake)?;
    if row.state != "failed" || !drive::has_parts(row.staging_dir.as_deref()) {
        return Err(conflict("Nothing to retry"));
    }
    sqlx::query(
        "UPDATE livetv_recordings SET state = 'importing', reason = NULL WHERE id = $1 AND state = 'failed'",
    )
    .bind(row.id)
    .execute(&st.db)
    .await?;
    changed(&st);
    Ok(Json(view(&st, &w, row.id).await?))
}

async fn leave(st: &AppState, recording: i32, user: Option<i32>) -> sqlx::Result<()> {
    let _edit = st.livetv.recordings.edit.lock().await;
    let mut tx = st.db.begin().await?;
    sqlx::query(
        r#"UPDATE livetv_recording_requests SET "left" = true
           WHERE "recordingId" = $1 AND ($2::int IS NULL OR "userId" = $2)"#,
    )
    .bind(recording)
    .bind(user)
    .execute(&mut *tx)
    .await?;
    schedule::drop_unwanted(&mut tx, &[recording]).await?;
    tx.commit().await
}

#[utoipa::path(delete, path = "/api/livetv/recordings/{id}", responses((status = 200)))]
pub async fn remove(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    id: PathParams<String>,
) -> Result<Json<Value>, AppError> {
    let w = who(&a)?;
    let (row, stake) = owned(&st, &w, &id.0).await?;
    match row.state.as_str() {
        "importing" => return Err(conflict("Being imported")),
        // Leaving; an administrator who did not ask for it cancels it for everyone.
        "scheduled" | "recording" => leave(&st, row.id, stake.mine.then_some(w.id)).await?,
        "failed" => {
            everyone(stake)?;
            // The row first: a Retry since it was read keeps its parts.
            let gone =
                sqlx::query("DELETE FROM livetv_recordings WHERE id = $1 AND state = 'failed'")
                    .bind(row.id)
                    .execute(&st.db)
                    .await?;
            if gone.rows_affected() == 0 {
                return Err(conflict("Being imported"));
            }
            if let Some(dir) = row.staging_dir.as_deref() {
                // The engine may still be closing it.
                if let Err(e) = st.engine.delete_live_recording(&row.id.to_string()).await {
                    tracing::debug!("recording #{} not stopped: {e}", row.id);
                }
                drive::remove_dir(dir).await;
            }
        }
        // Only hidden: the rules still know the episode and retention its file.
        _ => {
            let user = (!stake.sole).then_some(w.id);
            // Asked by hand stays (rule D19): clearing the line never gives the file up.
            sqlx::query(
                r#"UPDATE livetv_recording_requests SET kind = 'keep'
                   WHERE "recordingId" = $1 AND ($2::int IS NULL OR "userId" = $2) AND kind = 'hand'"#,
            )
            .bind(row.id)
            .bind(user)
            .execute(&st.db)
            .await?;
            leave(&st, row.id, user).await?;
        }
    }
    changed(&st);
    Ok(Json(json!({"ok": true})))
}

// ---- rules -----------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RuleView<'a> {
    #[serde(flatten)]
    rule: &'a Rule,
    channel_name: Option<String>,
    mine: bool,
    upcoming: Vec<Value>,
}

async fn rule_views(st: &AppState, w: &Who, rules: Vec<Rule>) -> Result<Vec<Value>, AppError> {
    let active = super::active(&st.db).await?;
    let slots = drive::planned(st, &active).await?;
    let ids: Vec<i32> = active.iter().map(|r| r.id).collect();
    let stakes = stakes(st, w, &ids).await?;
    let asked: HashSet<(i32, i32)> = sqlx::query_as(
        r#"SELECT "ruleId", "recordingId" FROM livetv_recording_requests
           WHERE "ruleId" = ANY($1) AND NOT "left""#,
    )
    .bind(rules.iter().map(|r| r.id).collect::<Vec<_>>())
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .collect();
    let channel_ids: Vec<i32> = rules.iter().filter_map(|r| r.channel_id).collect();
    let channels = schedule::channels(&st.db, &channel_ids).await?;
    let mut out = vec![];
    for r in rules {
        let rows = active.iter().filter(|x| asked.contains(&(r.id, x.id)));
        let upcoming = render(w, rows, &active, &slots, &stakes, &HashSet::new());
        let channel_name = r
            .channel_id
            .and_then(|id| channels.iter().find(|c| c.id == id))
            .map(|c| c.name.clone());
        let view = RuleView {
            rule: &r,
            channel_name,
            mine: r.user_id == w.id,
            upcoming,
        };
        out.push(serde_json::to_value(view).expect("rule"));
    }
    Ok(out)
}

fn no_rule(id: i32) -> AppError {
    AppError::not_found(format!("Recording rule #{id} not found"))
}

async fn rule_of(st: &AppState, w: &Who, id: i32) -> Result<Rule, AppError> {
    sqlx::query_as::<_, Rule>("SELECT * FROM livetv_recording_rules WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.db)
        .await?
        .filter(|r| w.admin || r.user_id == w.id)
        .ok_or_else(|| no_rule(id))
}

async fn rule_view(st: &AppState, w: &Who, id: i32) -> Result<Value, AppError> {
    let rule = rule_of(st, w, id).await?;
    rule_views(st, w, vec![rule])
        .await?
        .pop()
        .ok_or_else(|| no_rule(id))
}

#[utoipa::path(get, path = "/api/livetv/recording-rules", responses((status = 200)))]
pub async fn list_rules(State(st): State<AppState>, a: Authed) -> Result<Json<Value>, AppError> {
    let w = who(&a)?;
    let rules: Vec<Rule> = sqlx::query_as(
        "SELECT * FROM livetv_recording_rules WHERE $1 OR \"userId\" = $2 ORDER BY title, id",
    )
    .bind(w.admin)
    .bind(w.id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(json!({"items": rule_views(&st, &w, rules).await?})))
}

#[utoipa::path(post, path = "/api/livetv/recording-rules", responses((status = 201), (status = 200)))]
pub async fn create_rule(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    ValidJson(body): ValidJson<Value>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let w = who(&a)?;
    let mut b = Body::new(
        &body,
        &[
            "channelId",
            "startsAt",
            "anyChannel",
            "mediaType",
            "newOnly",
            "padBefore",
            "padAfter",
            "keepLast",
            "deleteWatched",
        ],
    );
    let (channel, starts) = airing_fields(&mut b);
    let any_channel = b.opt_bool("anyChannel").val().unwrap_or(false);
    let kind = b.opt_one_of("mediaType", &KINDS).val();
    let new_only = b.opt_bool("newOnly").val().unwrap_or(false);
    let (before, after) = (minutes(&mut b, "padBefore"), minutes(&mut b, "padAfter"));
    let keep_last = b.opt_int("keepLast", Some(1)).val();
    let delete_watched = b.opt_bool("deleteWatched").val().unwrap_or(false);
    b.finish()?;
    let (Some(channel), Some(starts)) = (channel, starts) else {
        return Err(AppError::bad_request("channelId and startsAt are required"));
    };
    let (ch, programme) = airing(&st, &a, channel, starts).await?;
    let kind = kind.unwrap_or_else(|| guess(&programme).to_owned());
    target(&st, &a, &ch, &kind).await?;
    let series = series_key(programme.series_id.as_deref(), &programme.title);
    let defaults = padding(&st.db).await?;
    let edit = st.livetv.recordings.edit.lock().await;
    let known: Option<i32> = sqlx::query_scalar(
        r#"SELECT id FROM livetv_recording_rules WHERE "userId" = $1 AND "seriesKey" = $2 AND "anyChannel" = $3
             AND ($3 OR "channelId" = $4)"#,
    )
    .bind(w.id)
    .bind(&series)
    .bind(any_channel)
    .bind(channel)
    .fetch_optional(&st.db)
    .await?;
    let (id, status) = match known {
        Some(id) => (id, StatusCode::OK),
        None => {
            let id = sqlx::query_scalar(
                r#"INSERT INTO livetv_recording_rules ("userId", "anyChannel", "channelId", title, "seriesKey",
                     "mediaType", "newOnly", "padBefore", "padAfter", "keepLast", "deleteWatched")
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id"#,
            )
            .bind(w.id)
            .bind(any_channel)
            .bind(channel)
            .bind(&programme.title)
            .bind(&series)
            .bind(&kind)
            .bind(new_only)
            .bind(before.unwrap_or(defaults.0))
            .bind(after.unwrap_or(defaults.1))
            .bind(keep_last.and_then(|k| i32::try_from(k).ok()))
            .bind(delete_watched)
            .fetch_one(&st.db)
            .await?;
            (id, StatusCode::CREATED)
        }
    };
    schedule::expand(&st, Some(id)).await?;
    drop(edit);
    changed(&st);
    Ok((status, Json(rule_view(&st, &w, id).await?)))
}

#[utoipa::path(patch, path = "/api/livetv/recording-rules/{id}", responses((status = 200)))]
pub async fn update_rule(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    id: PathParams<String>,
    ValidJson(body): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    let w = who(&a)?;
    let id = int_param(&id.0)?;
    let mut b = Body::new(
        &body,
        &[
            "anyChannel",
            "mediaType",
            "newOnly",
            "padBefore",
            "padAfter",
            "keepLast",
            "deleteWatched",
            "enabled",
        ],
    );
    let any_channel = b.opt_bool("anyChannel").val();
    let kind = b.opt_one_of("mediaType", &KINDS).val();
    let new_only = b.opt_bool("newOnly").val();
    let (before, after) = (minutes(&mut b, "padBefore"), minutes(&mut b, "padAfter"));
    let keep_last = b.opt_int("keepLast", Some(1));
    let delete_watched = b.opt_bool("deleteWatched").val();
    let enabled = b.opt_bool("enabled").val();
    b.finish()?;
    let was = rule_of(&st, &w, id).await?;
    // What the rule matches moved: its scheduled rows are chosen again.
    let rematch = any_channel.is_some_and(|v| v != was.any_channel)
        || new_only.is_some_and(|v| v != was.new_only)
        || kind.as_ref().is_some_and(|v| *v != was.media_type)
        || before.is_some_and(|v| v != was.pad_before)
        || after.is_some_and(|v| v != was.pad_after)
        || enabled.is_some_and(|v| v != was.enabled);
    let (set_keep, keep_last) = (keep_last.present(), keep_last);
    let keep_last = match keep_last {
        Opt::Val(k) => i32::try_from(k).ok(),
        _ => None,
    };
    let edit = st.livetv.recordings.edit.lock().await;
    let mut tx = st.db.begin().await?;
    sqlx::query(
        r#"UPDATE livetv_recording_rules SET "anyChannel" = COALESCE($2, "anyChannel"),
             "mediaType" = COALESCE($3, "mediaType"), "newOnly" = COALESCE($4, "newOnly"),
             "padBefore" = COALESCE($5, "padBefore"), "padAfter" = COALESCE($6, "padAfter"),
             "keepLast" = CASE WHEN $7 THEN $8 ELSE "keepLast" END,
             "deleteWatched" = COALESCE($9, "deleteWatched"), enabled = COALESCE($10, enabled)
           WHERE id = $1"#,
    )
    .bind(id)
    .bind(any_channel)
    .bind(kind)
    .bind(new_only)
    .bind(before)
    .bind(after)
    .bind(set_keep)
    .bind(keep_last)
    .bind(delete_watched)
    .bind(enabled)
    .execute(&mut *tx)
    .await?;
    if rematch {
        let left = schedule::withdraw_rule(&mut tx, id, true).await?;
        schedule::drop_unwanted(&mut tx, &left).await?;
    }
    tx.commit().await?;
    schedule::expand(&st, Some(id)).await?;
    drop(edit);
    changed(&st);
    Ok(Json(rule_view(&st, &w, id).await?))
}

#[utoipa::path(delete, path = "/api/livetv/recording-rules/{id}", responses((status = 200)))]
pub async fn remove_rule(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    id: PathParams<String>,
) -> Result<Json<Value>, AppError> {
    let w = who(&a)?;
    let id = int_param(&id.0)?;
    rule_of(&st, &w, id).await?;
    let edit = st.livetv.recordings.edit.lock().await;
    let mut tx = st.db.begin().await?;
    schedule::forget_rule(&mut tx, id).await?;
    sqlx::query("DELETE FROM livetv_recording_rules WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    drop(edit);
    changed(&st);
    Ok(Json(json!({"ok": true})))
}
