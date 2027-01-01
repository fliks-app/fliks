//! `PUT /api/playback/media/{mediaId}/state` (`docs/spec/heartbeat.md`): the client's heartbeat.
use super::watched::{self, Watch};
use crate::sync::MutexExt;
use crate::{
    account_session::{
        BeatIn as AccountBeat, Owner, QueueState, ReadingIn, State as AccountState, Verdict,
    },
    engine::EngineError,
    events::{
        Identity, SseEvent,
        event::{Num, PlayState, QualityRung},
    },
    http::{
        AppError,
        auth::FileBoundAuthed,
        validate::{PathParams, ValidJson},
    },
    presence::{Beat, LiveSession, now_ms},
    remote::{device_id_of, dto::REFUSAL_MAX},
    state::AppState,
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use fliks_domain::media::{family::Family, kind::MediaKind};
use fliks_engine_core::api::HeartbeatRequest;
use serde_json::{Map, Value, json};
use std::{collections::HashMap, sync::Mutex};

const DEBOUNCE_MS: i64 = 30_000;
const SEEK_SECONDS: f64 = 30.0;
/// A sid whose position stays within this of its last write is standing still.
const STILL_SECONDS: f64 = 1.0;
const PRUNE_MS: i64 = DEBOUNCE_MS * 10;
/// Serialised size above which a reader's locator is not stored.
const LOCATOR_MAX: usize = 8 * 1024;

/// The wire `episodeId` of an item: its id when it is grouped.
async fn episode_of(db: &sqlx::PgPool, item: i32) -> Result<Option<i32>, AppError> {
    Ok(sqlx::query_scalar!(
        r#"SELECT id FROM items WHERE id = $1 AND "groupId" IS NOT NULL"#,
        item
    )
    .fetch_optional(db)
    .await?)
}

/// What a text beat reports of the reading position (`item-delivery.md` rule 19).
#[derive(Clone, PartialEq)]
struct Reading {
    progression: Option<f64>,
    locator: Option<Value>,
}

/// When, at which position and with which reading the last write happened.
type LastWrite = (i64, f64, Option<Reading>);

/// Last history write per `user:media:episode`, and per sid on top of it for a beat that has one;
/// per process and never persisted (rules 1, 13, 14).
#[derive(Default)]
pub struct Debounce(Mutex<HashMap<String, LastWrite>>);

impl Debounce {
    /// Decides and, on a flush, records the write before it happens, so a failed write still debounces.
    #[cfg(test)]
    fn flush(&self, key: &str, now: i64, pos: f64, dur: f64, state_changed: bool) -> bool {
        self.flush_reading((key, None), now, pos, dur, state_changed, None)
    }

    /// Whether `pos` differs from the last write of `key` (of `sid` when there is one).
    fn moved(&self, (key, sid): (&str, Option<&str>), pos: f64) -> bool {
        let key = sid.map_or_else(|| key.to_owned(), |s| format!("{key}#{s}"));
        self.0
            .lock_clean()
            .get(&key)
            .is_none_or(|(_, p, _)| (pos - p).abs() > STILL_SECONDS)
    }

    /// `flush`, also writing when `reading` differs from the one of the last write. A beat with a
    /// sid is compared with that sid's own last write only, and skipped while it stands still.
    fn flush_reading(
        &self,
        (key, sid): (&str, Option<&str>),
        now: i64,
        pos: f64,
        dur: f64,
        state_changed: bool,
        reading: Option<Reading>,
    ) -> bool {
        let key = sid.map_or_else(|| key.to_owned(), |s| format!("{key}#{s}"));
        let mut map = self.0.lock_clean();
        let last = map.get(&key);
        let seeked = last.is_none_or(|(_, p, _)| (pos - p).abs() > SEEK_SECONDS);
        let due = now - last.map_or(0, |(at, _, _)| *at) >= DEBOUNCE_MS;
        let moved = reading
            .as_ref()
            .is_some_and(|r| last.is_none_or(|(_, _, l)| l.as_ref() != Some(r)));
        let still = sid.is_some()
            && !state_changed
            && !moved
            && last.is_some_and(|(_, p, _)| (pos - p).abs() <= STILL_SECONDS);
        if still {
            // Refreshed so a long pause is not pruned and then written as a first beat.
            if let Some(w) = map.get_mut(&key) {
                w.0 = now;
            }
            return false;
        }
        let go = state_changed || watched::completes(pos, dur) || seeked || due || moved;
        if go {
            map.insert(key, (now, pos, reading));
            map.retain(|_, (at, _, _)| *at >= now - PRUNE_MS);
        }
        go
    }
}

/// JS `x ?? undefined` for a number field; other types count as absent.
fn num(b: &Value, k: &str) -> Option<f64> {
    b.get(k).and_then(Value::as_f64)
}

/// The player's speed range (`SPEEDS` of the client): a stray value never reaches an observer's clock.
const RATE_RANGE: (f64, f64) = (0.5, 3.0);

fn playback_rate(b: &Value) -> Option<f64> {
    num(b, "playbackRate")
        .filter(|r| *r > 0.0)
        .map(|r| r.clamp(RATE_RANGE.0, RATE_RANGE.1))
}

fn int(b: &Value, k: &str) -> Option<i64> {
    b.get(k).and_then(Value::as_i64)
}

/// `undefined` is `None`, `null` is `Some(None)`; a value of another type is ignored.
fn nullable<T>(b: &Value, k: &str, get: impl Fn(&Value) -> Option<T>) -> Option<Option<T>> {
    match b.get(k)? {
        Value::Null => Some(None),
        v => get(v).map(Some),
    }
}

fn text(b: &Value, k: &str) -> Option<Option<String>> {
    nullable(b, k, |v| v.as_str().map(str::to_owned))
}

fn index(b: &Value, k: &str) -> Option<Option<i32>> {
    nullable(b, k, |v| v.as_i64().and_then(|n| i32::try_from(n).ok()))
}

/// `if (payload.state)`: any JS-truthy value, kept verbatim.
fn play_state(b: &Value) -> Option<PlayState> {
    let v = b.get("state")?;
    let truthy = match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    };
    truthy.then(|| serde_json::from_value(v.clone()).ok())?
}

fn presence_beat(
    b: &Value,
    sse: Option<String>,
    owner: Option<Identity>,
    (media_id, item_id): (Option<i32>, Option<i32>),
) -> Beat {
    Beat {
        media_id,
        episode_id: nullable(b, "episodeId", |v| {
            v.as_i64().and_then(|n| i32::try_from(n).ok())
        }),
        duration: nullable(b, "durationSeconds", Value::as_f64),
        position: num(b, "positionSeconds"),
        state: play_state(b),
        quality: text(b, "quality"),
        qualities: nullable(b, "qualities", |v| {
            serde_json::from_value::<Vec<QualityRung>>(v.clone()).ok()
        }),
        autoplay_blocked: b.get("autoplayBlocked").and_then(Value::as_bool),
        has_next: b.get("hasNext").and_then(Value::as_bool),
        episode_label: text(b, "episodeLabel"),
        item_id,
        supports_volume: nullable(b, "supportsVolume", Value::as_bool),
        subtitle_id: text(b, "subtitleId"),
        audio_track_index: index(b, "audioTrackIndex"),
        subtitle_track_index: index(b, "subtitleTrackIndex"),
        sse_connection_id: sse,
        owner,
        volume: nullable(b, "volume", Value::as_f64),
        muted: nullable(b, "muted", Value::as_bool),
        playback_rate: playback_rate(b),
        stem_mode: nullable(b, "stemMode", |v| serde_json::from_value(v.clone()).ok()),
        vocal_level: nullable(b, "vocalLevel", |v| {
            v.as_f64().filter(|n| (0.0..=1.0).contains(n))
        }),
        pitch: nullable(b, "pitch", |v| {
            v.as_i64()
                .filter(|p| (-12..=12).contains(p))
                .and_then(|p| i32::try_from(p).ok())
        }),
        stems_available: nullable(b, "stemsAvailable", Value::as_bool),
        karaoke_stage: nullable(b, "karaokeStage", Value::as_bool),
        karaoke_hold: nullable(b, "karaokeHold", Value::as_bool),
        can_shift_key: nullable(b, "canShiftKey", Value::as_bool),
        queue: b.get("queue").and_then(QueueState::from_beat),
    }
}

/// Body field, else header, else `polled:<targetId>` (rule 2); `''` from the body wins and is ignored later.
fn sse_connection_id(b: &Value, headers: &HeaderMap) -> Option<String> {
    b.get("sseConnectionId")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            let h = headers.get("x-fliks-sse-connection")?;
            h.to_str().ok().map(str::to_owned)
        })
        .or_else(|| {
            let t = b.get("targetId")?.as_str().filter(|t| !t.is_empty())?;
            Some(format!("polled:{t}"))
        })
}

fn not_yours() -> AppError {
    AppError::forbidden("Not your session")
}

/// Rule 5: `Some(sessionLost)`, or `None` when the engine is off or could not be asked.
async fn engine_beat(
    st: &AppState,
    owner_key: &str,
    user: Option<i32>,
    sid: &str,
    b: &Value,
) -> Result<Option<bool>, AppError> {
    let known = st.presence.peek(sid);
    // An unknown owner is refused; the account a remote control credits beats too.
    if known.as_ref().is_some_and(|k| {
        k.owner_key != owner_key && (user.is_none() || k.attributed_user_id != user)
    }) {
        return Err(not_yours());
    }
    if !st.engine.runtime() {
        return Ok(None);
    }
    let owner = known
        .as_ref()
        .map_or_else(|| owner_key.to_owned(), |k| k.owner_key.clone());
    let req = HeartbeatRequest {
        owner_id: Some(owner),
        position_s: num(b, "positionSeconds"),
        state: b.get("state").and_then(Value::as_str).map(str::to_owned),
    };
    let asked = async {
        let lost = st.engine.heartbeat(sid, &req).await?.session_lost;
        if !lost && known.is_none() {
            st.presence.restore_sid(&st.engine, sid).await?;
        }
        Ok::<_, EngineError>(lost)
    };
    match asked.await {
        Ok(lost) => Ok(Some(lost)),
        Err(e) if e.status() == Some(403) => Err(not_yours()),
        Err(e) => {
            tracing::warn!("engine heartbeat failed: {e}");
            Ok(None)
        }
    }
}

/// A share guest's beat, position and state only; whether the session is lost.
pub(crate) async fn guest_beat(
    st: &AppState,
    owner_key: &str,
    sid: &str,
    b: &Value,
) -> Result<bool, AppError> {
    let lost = engine_beat(st, owner_key, None, sid, b).await?;
    let updated = match lost {
        Some(true) => None,
        _ => st.presence.heartbeat(
            sid,
            &Beat {
                position: num(b, "positionSeconds"),
                state: play_state(b),
                ..Beat::default()
            },
        ),
    };
    Ok(lost.unwrap_or(updated.is_none()))
}

/// `servedRungBitrate`: the video bitrate of the rung a transcode session is encoding.
fn served_rung_bitrate(s: &LiveSession) -> Option<f64> {
    let hint = crate::stream::served_rung(
        s.kind,
        s.quality.as_deref()?,
        s.hdr_ladder,
        s.bitrate_by_quality.as_ref(),
    )?;
    (hint.video_bitrate_bps != 0).then_some(f64::from(hint.video_bitrate_bps))
}

/// Rule 10.
fn record_qoe(st: &AppState, user: i32, s: &LiveSession, qoe: &Value) {
    if qoe.is_null() || (s.user_id != Some(user) && s.attributed_user_id != Some(user)) {
        return;
    }
    let Some(mut sample) = fliks_domain::qoe::parse_sample(qoe) else {
        return;
    };
    let rung = served_rung_bitrate(s);
    sample.variant_bitrate = sample.variant_bitrate.or(rung);
    let sref = crate::qoe::SessionRef::from(s);
    st.qoe.record_sample(&sref, &sample);
    if let (Some(rung), Some(q)) = (rung, s.quality.as_deref())
        && q != "auto"
        && q.encode_utf16().count() <= 32
    {
        st.qoe
            .update_pipeline_output(&s.session_id, Some(q), Some(rung));
    }
}

/// Rule 11: the stored presence plus the body fields echoed as received.
pub fn remote_state(target_id: String, s: &LiveSession, media: i32, b: &Value) -> SseEvent {
    SseEvent::RemoteState {
        target_id,
        session_id: s.session_id.clone(),
        media_id: Some(i64::from(media)),
        media_file_id: nullable(b, "mediaFileId", Value::as_i64),
        episode_id: int(b, "episodeId"),
        item_id: int(b, "itemId"),
        media_title: s.media_title.clone(),
        media_type: s.media_type.clone(),
        episode_label: s.episode_label.clone(),
        poster_url: s.poster_url.clone(),
        fanart_url: s.fanart_url.clone(),
        position_seconds: Num(s.position),
        duration_seconds: nullable(b, "durationSeconds", Value::as_f64).map(|d| d.map(Num)),
        state: s.state.clone(),
        volume: s.volume.map(Num),
        muted: s.muted,
        playback_rate: Some(Num(s.playback_rate)),
        stem_mode: s.stem_mode,
        vocal_level: s.vocal_level.map(Num),
        pitch: s.pitch.map(i64::from),
        stems_available: s.stems_available,
        karaoke_stage: s.karaoke_stage,
        karaoke_hold: s.karaoke_hold,
        can_shift_key: s.can_shift_key,
        queue: b.get("queue").and_then(QueueState::from_beat).map(Box::new),
        supports_volume: s.supports_volume,
        subtitle_id: s.subtitle_id.clone(),
        quality: s.quality.clone(),
        qualities: s.qualities.clone(),
        autoplay_blocked: s.autoplay_blocked,
        has_next: s.has_next,
        audio_track_index: s.audio_track_index.map(i64::from),
        subtitle_track_index: s.subtitle_track_index.map(i64::from),
        last_cmd_id: b
            .get("lastCmdId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        last_cmd_refused: b
            .get("lastCmdRefused")
            .and_then(Value::as_str)
            .filter(|r| r.encode_utf16().count() <= REFUSAL_MAX)
            .map(str::to_owned),
    }
}

async fn emit_state(st: &AppState, user: i32, s: &LiveSession, media: i32, b: &Value) {
    let Some(target_id) = s.target_id() else {
        tracing::debug!(session = %s.session_id, "remote.state without a target");
        return;
    };
    let mut ev = remote_state(target_id.to_owned(), s, media, b);
    if let SseEvent::RemoteState {
        poster_url,
        fanart_url,
        ..
    } = &mut ev
    {
        let ring = st.image_keys.ring().await;
        *poster_url = ring.wrap_opt(poster_url.as_deref());
        *fanart_url = ring.wrap_opt(fanart_url.as_deref());
    }
    st.hub.emit_to_user(user, ev);
}

/// A device with a registered native face beats through it, whichever layer sent the beat.
fn native_face(st: &AppState, user: i32, conn: Option<&str>, body: &Value) -> Option<String> {
    let target = body
        .get("targetId")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .or_else(|| st.hub.identity_for(user, conn)?.target_id)?;
    Some(
        st.hub
            .native_face(user, device_id_of(&target))?
            .connection_id,
    )
}

/// Who beats: the live connection or polled target the beat names, else the device it names, else
/// the one remembered from an earlier beat (rule 22: a reconnecting stream must not drop the owner).
fn beat_identity(
    st: &AppState,
    user: i32,
    conn: Option<&str>,
    body: &Value,
    before: Option<&LiveSession>,
) -> Option<Identity> {
    let device = body
        .get("targetId")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty());
    st.hub
        .identity_for(user, conn)
        .or_else(|| {
            let device = device?;
            st.hub
                .list_for_user(user)
                .into_iter()
                .find(|t| {
                    let live = t.identity.target_id.as_deref();
                    live == Some(device)
                        || (!device.contains('#') && live.map(device_id_of) == Some(device))
                })
                .map(|t| t.identity)
        })
        .or_else(|| {
            let known = before?.owner.clone()?;
            Some(Identity {
                target_id: known
                    .target_id
                    .clone()
                    .or_else(|| device.map(str::to_owned)),
                ..known
            })
        })
        .or_else(|| {
            let device = device.filter(|t| !device_taken(st, user, t))?;
            Some(Identity {
                target_id: Some(device.to_owned()),
                ..Identity::default()
            })
        })
}

/// A device another login has live: a beat cannot name it as its own (rule 7 would park that row).
fn device_taken(st: &AppState, user: i32, target: &str) -> bool {
    st.hub.list_all().iter().any(|t| {
        t.user_id != user
            && t.identity.target_id.as_deref().map(device_id_of) == Some(device_id_of(target))
    })
}

/// Rule 17: the bodies; `sessionLost` and `superseded` are only ever `true` in one.
fn reply(lost: bool, superseded: bool, state: Option<Option<Value>>) -> Response {
    let mut body = Map::new();
    if lost {
        body.insert("sessionLost".into(), json!(true));
    }
    if superseded {
        body.insert("superseded".into(), json!(true));
    }
    if let Some(s) = state {
        body.insert("state".into(), s.unwrap_or(Value::Null));
    }
    if body.is_empty() {
        StatusCode::OK.into_response()
    } else {
        Json(Value::Object(body)).into_response()
    }
}

/// Rule 22: the facts of a beat that may claim; `None` when it cannot (a party member, no identity, kind or item).
fn account_beat(
    st: &AppState,
    user: i32,
    account: i32,
    s: &LiveSession,
    item: Option<i32>,
    b: &Value,
) -> Option<AccountBeat> {
    let state = match s.state {
        PlayState::Paused => AccountState::Paused,
        PlayState::Buffering => AccountState::Buffering,
        _ => AccountState::Playing,
    };
    let hub_user = s.user_id.unwrap_or(user);
    let conn = s.sse_connection_id.as_deref();
    let id = s.owner.clone()?;
    if st
        .parties
        .has_member(hub_user, conn, id.target_id.as_deref())
    {
        return None;
    }
    Some(AccountBeat {
        account,
        hub_user,
        sid: s.session_id.clone(),
        connection: s.sse_connection_id.clone(),
        owner: cast_owner(
            Owner {
                target_id: id.target_id.filter(|t| !t.is_empty()),
                device_name: id.device_name,
                form_factor: id.form_factor,
            },
            b,
        ),
        kind: MediaKind::parse(s.media_type.as_deref()?)?,
        item: item?,
        file: int(b, "mediaFileId")
            .and_then(|f| i32::try_from(f).ok())
            .filter(|f| *f != 0),
        state,
        position: s.position,
        duration: num(b, "durationSeconds"),
        queue: b.get("queue").and_then(QueueState::from_beat),
    })
}

/// Rule 22b: a beat sent for a Cast receiver shows the receiver as the owner, the target staying the sender.
fn cast_owner(owner: Owner, b: &Value) -> Owner {
    let Some(name) = b
        .get("castDevice")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
    else {
        return owner;
    };
    Owner {
        device_name: Some(name.chars().take(80).collect()),
        form_factor: Some("cast".into()),
        ..owner
    }
}

/// `session.md` rule 19: a reader's save leaves a parked row of the item; none without an owner.
async fn account_reading(
    st: &AppState,
    conn: Option<&str>,
    user: i32,
    account: i32,
    item: i32,
    file: i32,
    progression: f64,
) {
    let Some(id) = st.hub.identity_for(user, conn) else {
        return;
    };
    let Some(target_id) = id.target_id.filter(|t| !t.is_empty()) else {
        return;
    };
    let Some(kind) = crate::account_session::kind_of(&st.db, item)
        .await
        .ok()
        .flatten()
    else {
        return;
    };
    st.account_sessions
        .reading(
            st,
            ReadingIn {
                account,
                owner: Owner {
                    target_id: Some(target_id),
                    device_name: id.device_name,
                    form_factor: id.form_factor,
                },
                kind,
                item,
                file,
                progression,
            },
        )
        .await;
}

/// A file-bound token beats only for its own file, which must be a part of the item beaten.
async fn check_bound_file(
    st: &AppState,
    bound: u32,
    item: Option<i32>,
    body_file: Option<i64>,
) -> Result<(), AppError> {
    let forbidden = || AppError::forbidden("Forbidden resource");
    if body_file != Some(i64::from(bound)) {
        return Err(forbidden());
    }
    let owned = match item {
        Some(item) => {
            sqlx::query_scalar!(
                r#"SELECT EXISTS(SELECT 1 FROM item_parts
                                 WHERE "itemId" = $1 AND "mediaFileId" = $2) AS "owned!""#,
                item,
                bound as i32
            )
            .fetch_one(&st.db)
            .await?
        }
        None => false,
    };
    owned.then_some(()).ok_or_else(forbidden)
}

#[utoipa::path(put, path = "/api/playback/media/{mediaId}/state", responses((status = 200), (status = 400), (status = 403)))]
pub async fn heartbeat(
    State(st): State<AppState>,
    FileBoundAuthed {
        auth: a,
        bound_file,
    }: FileBoundAuthed,
    PathParams(media): PathParams<i32>,
    headers: HeaderMap,
    ValidJson(body): ValidJson<Value>,
) -> Result<Response, AppError> {
    let user = a.user.id;
    // An id outside i32 names no item, never the movie item.
    let episode = int(&body, "episodeId")
        .map(|e| i32::try_from(e).unwrap_or(-1))
        .filter(|e| *e != 0);
    let named = int(&body, "itemId")
        .map(|i| i32::try_from(i).unwrap_or(-1))
        .filter(|i| *i != 0);
    let mut resolved = match bound_file {
        Some(bound) => {
            let vis = crate::libraries::visibility(&st.db, &a).await?;
            let item = super::db::beat_item(&st.db, media, episode, named, &vis).await?;
            check_bound_file(&st, bound, item, int(&body, "mediaFileId")).await?;
            Some(item)
        }
        None => None,
    };
    let mut lost = false;
    let mut superseded = false;
    let mut keep_history = false;
    let mut attributed = None;
    let mut state_changed = false;
    let client_played_at = int(&body, "playedAt")
        .and_then(DateTime::from_timestamp_millis)
        .map(|t| t.min(Utc::now()));
    let sid = body
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    if let Some(sid) = sid {
        let engine_lost = engine_beat(&st, &user.to_string(), Some(user), sid, &body).await?;
        let item = match resolved {
            Some(item) => item,
            None => {
                let vis = crate::libraries::visibility(&st.db, &a).await?;
                super::db::beat_item(&st.db, media, episode, named, &vis).await?
            }
        };
        resolved = Some(item);
        let before = st.presence.peek(sid);
        // A `polled:` key the hub does not hold names no connection: it must not rebind the session.
        let conn = sse_connection_id(&body, &headers)
            .filter(|c| !c.starts_with("polled:") || st.hub.identity_for(user, Some(c)).is_some());
        let conn = native_face(&st, user, conn.as_deref(), &body).or(conn);
        let asked = conn
            .as_deref()
            .or_else(|| before.as_ref()?.sse_connection_id.as_deref());
        let owner = beat_identity(&st, user, asked, &body, before.as_ref());
        let updated = match engine_lost {
            Some(true) => None,
            _ => st
                .presence
                .heartbeat(sid, &presence_beat(&body, conn, owner, (Some(media), item))),
        };
        attributed = updated.as_ref().and_then(|u| u.attributed_user_id);
        if updated
            .as_ref()
            .is_some_and(|u| u.karaoke_stage == Some(true))
            || before
                .as_ref()
                .is_some_and(|b| b.karaoke_stage == Some(true))
        {
            crate::karaoke::session_upcoming(&st, sid);
        }
        state_changed = updated.is_some()
            && play_state(&body).is_some_and(|s| before.as_ref().is_none_or(|b| b.state != s));
        lost = engine_lost.unwrap_or(updated.is_none());
        let account = attributed
            .or(before.as_ref().and_then(|b| b.attributed_user_id))
            .unwrap_or(user);
        if client_played_at.is_none() {
            superseded = match updated
                .as_ref()
                .map(|u| account_beat(&st, user, account, u, item, &body))
            {
                Some(Some(input)) => {
                    st.account_sessions.beat(&st, input).await == Verdict::Superseded
                }
                _ => st.account_sessions.is_superseded(sid).await,
            };
        }
        if superseded {
            // Another item than the row's is the old device's own progress (rule 8).
            keep_history = item.is_some() && st.account_sessions.item_of(sid).await != item;
        } else if let Some(u) = &updated {
            record_qoe(&st, user, u, body.get("qoe").unwrap_or(&Value::Null));
            emit_state(&st, user, u, media, &body).await;
        }
    }
    if superseded && !keep_history {
        return Ok(reply(lost, true, None));
    }
    let history_user = attributed.unwrap_or(user);
    let key = match named {
        Some(item) => format!("{history_user}:{media}:i{item}"),
        None => format!("{history_user}:{media}:{}", episode.unwrap_or(0)),
    };
    let (pos, dur) = (
        num(&body, "positionSeconds").unwrap_or(0.0),
        num(&body, "durationSeconds").unwrap_or(0.0),
    );
    let progression = num(&body, "progression")
        .filter(|p| p.is_finite())
        .map(|p| p.clamp(0.0, 1.0));
    let locator = body
        .get("locator")
        .filter(|l| l.is_object() && l.to_string().len() <= LOCATOR_MAX)
        .cloned();
    // Paused, a position only moves by a jump or is the last one of an item being left.
    let moved_while_paused =
        play_state(&body) == Some(PlayState::Paused) && st.debounce.moved((&key, sid), pos);
    let text_done = progression.is_some_and(|p| p >= fliks_domain::media::finish::TEXT_SHARE);
    if client_played_at.is_none()
        && !st.debounce.flush_reading(
            (&key, sid),
            now_ms() as i64,
            pos,
            dur,
            state_changed || text_done || moved_while_paused,
            (progression.is_some() || locator.is_some()).then(|| Reading {
                progression,
                locator: locator.clone(),
            }),
        )
    {
        return Ok(reply(lost, superseded, None));
    }
    let file = int(&body, "mediaFileId")
        .and_then(|f| i32::try_from(f).ok())
        .filter(|f| *f != 0);
    let (true, Some(file)) = (media != 0, file) else {
        return Err(AppError::bad_request(
            "mediaId and mediaFileId are required",
        ));
    };
    let item = match resolved {
        Some(item) => item,
        None => {
            let vis = crate::libraries::visibility(&st.db, &a).await?;
            super::db::beat_item(&st.db, media, episode, named, &vis).await?
        }
    };
    let Some(item) = item else {
        return Ok(reply(lost, superseded, Some(None)));
    };
    let episode = match named {
        Some(_) => episode_of(&st.db, item).await?,
        None => episode,
    };
    let (family, last_chapter_start) = watched::finish_context(&st.db, item, file).await?;
    let watch = Watch {
        position: pos,
        duration: dur,
        file,
        item,
        episode,
        client_played_at,
        family,
        last_chapter_start,
        progression,
        locator,
        clear_locator: false,
        external: false,
    };
    let reading = (sid.is_none() && client_played_at.is_none())
        .then_some(progression)
        .flatten()
        .filter(|_| matches!(family, Family::Text | Family::Image));
    let saved = watched::record_watch(&st.db, &st.hub, history_user, media, &watch).await?;
    let completed = saved
        .as_ref()
        .is_some_and(|s| s.row["completed"] == json!(true));
    if let Some(sid) = sid
        && client_played_at.is_none()
        && saved.as_ref().is_some_and(|s| s.played)
    {
        st.presence.completed(sid, item);
    }
    if let (true, Some(sid)) = (completed, sid) {
        st.account_sessions.complete(&st, history_user, sid).await;
    }
    if completed && sid.is_none() {
        st.account_sessions
            .complete_reading(&st, history_user, item)
            .await;
    } else if let Some(progression) = reading {
        account_reading(
            &st,
            sse_connection_id(&body, &headers).as_deref(),
            user,
            history_user,
            item,
            file,
            progression,
        )
        .await;
    }
    Ok(reply(lost, superseded, Some(saved.map(|s| s.row))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::event::StemMode;
    use fliks_engine_core::api::SessionKind;

    fn live() -> LiveSession {
        LiveSession {
            session_id: "s".into(),
            owner_key: "1".into(),
            user_id: Some(1),
            username: None,
            media_file_id: 1,
            media_title: None,
            media_type: None,
            poster_url: None,
            fanart_url: None,
            profile_hash: None,
            quality: None,
            qualities: None,
            attributed_user_id: None,
            autoplay_blocked: false,
            has_next: false,
            kind: SessionKind::Transcode,
            device_label: None,
            system_name: None,
            app_version: None,
            sse_connection_id: None,
            owner: None,
            started_at: 0.0,
            last_beat: 0.0,
            position: 0.0,
            state: PlayState::Playing,
            episode_label: None,
            item_id: None,
            media_id: None,
            episode_id: None,
            duration: None,
            play: None,
            supports_volume: Some(true),
            subtitle_id: None,
            audio_track_index: None,
            subtitle_track_index: None,
            volume: None,
            muted: None,
            playback_rate: 1.0,
            stem_mode: None,
            vocal_level: None,
            pitch: None,
            stems_available: None,
            karaoke_stage: None,
            karaoke_hold: None,
            can_shift_key: None,
            queue: None,
            audio_plan: None,
            source_fps: None,
            bitrate_by_quality: None,
            hdr_ladder: false,
            transcode_reasons: vec![],
            client_tonemap: false,
        }
    }

    #[test]
    fn a_cast_beat_shows_the_receiver_and_keeps_the_sender_target() {
        let phone = Owner {
            target_id: Some("phone#t".into()),
            device_name: Some("Phone".into()),
            form_factor: Some("phone".into()),
        };
        let cast = cast_owner(phone.clone(), &json!({"castDevice": "  Living room  "}));
        assert_eq!(cast.target_id.as_deref(), Some("phone#t"));
        assert_eq!(cast.device_name.as_deref(), Some("Living room"));
        assert_eq!(cast.form_factor.as_deref(), Some("cast"));
        let long = cast_owner(phone.clone(), &json!({"castDevice": "x".repeat(100)}));
        assert_eq!(long.device_name.map(|n| n.len()), Some(80));
        for absent in [
            json!({}),
            json!({"castDevice": " "}),
            json!({"castDevice": 3}),
        ] {
            assert_eq!(cast_owner(phone.clone(), &absent), phone);
        }
    }

    #[test]
    fn the_playback_rate_is_clamped_to_the_speed_range() {
        let rate = |v: Value| playback_rate(&json!({ "playbackRate": v }));
        assert_eq!(rate(json!(1.5)), Some(1.5));
        assert_eq!(rate(json!(100)), Some(3.0));
        assert_eq!(rate(json!(0.01)), Some(0.5));
        assert_eq!(rate(json!(0)), None);
        assert_eq!(rate(json!(-1)), None);
    }

    #[test]
    fn the_karaoke_report_keeps_valid_values_and_a_null_clears() {
        let b = |v: Value| presence_beat(&v, None, None, (None, None));
        let ok = b(
            json!({"stemMode":"guide","vocalLevel":0.5,"pitch":-3,"stemsAvailable":true,"karaokeStage":true,"karaokeHold":true}),
        );
        assert_eq!(ok.karaoke_stage, Some(Some(true)));
        assert_eq!(ok.karaoke_hold, Some(Some(true)));
        assert_eq!(b(json!({"karaokeHold":1})).karaoke_hold, None);
        assert_eq!(b(json!({"karaokeStage":"y"})).karaoke_stage, None);
        assert_eq!(
            (ok.stem_mode, ok.vocal_level, ok.pitch, ok.stems_available),
            (
                Some(Some(StemMode::Guide)),
                Some(Some(0.5)),
                Some(Some(-3)),
                Some(Some(true))
            )
        );
        let bad = b(json!({"stemMode":"vocals","vocalLevel":2,"pitch":13,"stemsAvailable":"y"}));
        assert_eq!(
            (
                bad.stem_mode,
                bad.vocal_level,
                bad.pitch,
                bad.stems_available
            ),
            (None, None, None, None)
        );
        assert_eq!(b(json!({"pitch":1.5})).pitch, None);
        assert_eq!(b(json!({"pitch":null})).pitch, Some(None));
        let s = LiveSession {
            stem_mode: Some(StemMode::Instrumental),
            vocal_level: Some(0.2),
            pitch: Some(2),
            stems_available: Some(true),
            karaoke_stage: Some(true),
            karaoke_hold: Some(true),
            can_shift_key: Some(true),
            ..live()
        };
        let e = serde_json::to_value(remote_state("t".into(), &s, 7, &json!({}))).unwrap();
        assert_eq!(
            (
                e["stemMode"].clone(),
                e["vocalLevel"].clone(),
                e["pitch"].clone(),
                e["stemsAvailable"].clone()
            ),
            (json!("instrumental"), json!(0.2), json!(2), json!(true))
        );
        assert_eq!(e["karaokeStage"], json!(true));
        assert_eq!(e["karaokeHold"], json!(true));
        let e = serde_json::to_value(remote_state("t".into(), &live(), 7, &json!({}))).unwrap();
        assert!(e.get("stemMode").is_none() && e.get("pitch").is_none());
    }

    #[test]
    fn the_state_relays_the_queue_of_the_beat_only_and_the_presence_keeps_it() {
        let q = json!({"itemIds": [11, 12], "index": 1, "shuffle": true, "repeat": "all", "fadeOut": 0.0});
        let beat = presence_beat(&json!({ "queue": q }), None, None, (None, None));
        assert_eq!(beat.queue, QueueState::from_beat(&q));
        let bad = json!({"queue": {"itemIds": [1], "index": 4}});
        assert!(
            presence_beat(&bad, None, None, (None, None))
                .queue
                .is_none()
        );
        let stored = LiveSession {
            queue: beat.queue,
            ..live()
        };
        let wire =
            |b: Value| serde_json::to_value(remote_state("t".into(), &stored, 7, &b)).unwrap();
        assert_eq!(wire(json!({ "queue": q }))["queue"], q);
        assert!(
            wire(json!({})).get("queue").is_none(),
            "the stored list is not repeated on every beat"
        );
        assert!(wire(bad).get("queue").is_none());
    }

    #[test]
    fn the_state_names_the_kind_of_the_played_media_once_known() {
        let album = LiveSession {
            media_type: Some("album".into()),
            ..live()
        };
        let e = serde_json::to_value(remote_state("t".into(), &album, 7, &json!({}))).unwrap();
        assert_eq!(e["mediaType"], json!("album"));
        let e = serde_json::to_value(remote_state("t".into(), &live(), 7, &json!({}))).unwrap();
        assert!(e.get("mediaType").is_none());
    }

    #[test]
    fn plain_ticks_debounce_and_seeks_state_changes_and_the_tail_flush() {
        let d = Debounce::default();
        assert!(d.flush("k", 1_000, 100.0, 3600.0, false), "first beat");
        assert!(!d.flush("k", 11_000, 110.0, 3600.0, false), "10 s tick");
        assert!(
            d.flush("k", 12_000, 141.0, 3600.0, false),
            "seek vs the last write"
        );
        assert!(d.flush("k", 13_000, 141.5, 3600.0, true), "state change");
        assert!(!d.flush("k", 14_000, 142.0, 3600.0, false));
        assert!(d.flush("k", 43_000, 150.0, 3600.0, false), "30 s elapsed");
        assert!(
            d.flush("k", 44_000, 3571.0, 3600.0, false),
            "completion zone"
        );
        assert!(
            d.flush("k", 45_000, 3572.0, 3600.0, false),
            "every beat in it"
        );
        assert!(
            d.flush("other", 45_000, 3.0, 0.0, false),
            "keys are independent"
        );
    }

    #[test]
    fn a_moved_reading_position_flushes_and_an_unchanged_one_does_not() {
        let d = Debounce::default();
        let at = |p: f64, href: &str| Reading {
            progression: Some(p),
            locator: Some(json!({"href": href})),
        };
        let beat = |now, r| d.flush_reading(("t", None), now, 0.0, 0.0, false, Some(r));
        assert!(beat(1_000, at(0.1, "a")), "first beat");
        assert!(!beat(11_000, at(0.1, "a")), "same position, 10 s on");
        assert!(beat(12_000, at(0.2, "a")), "progression moved");
        assert!(beat(13_000, at(0.2, "b")), "locator moved");
        assert!(!beat(14_000, at(0.2, "b")));
    }

    #[test]
    fn a_sid_is_compared_with_its_own_last_write_and_skipped_while_still() {
        let d = Debounce::default();
        let beat = |sid, now, pos, changed| {
            d.flush_reading(("k", Some(sid)), now, pos, 3600.0, changed, None)
        };
        assert!(beat("a", 1_000, 1200.0, false), "first beat of a");
        assert!(beat("a", 2_000, 1200.0, true), "a pauses: state change");
        assert!(beat("b", 3_000, 3000.0, false), "first beat of b");
        assert!(beat("b", 33_000, 3010.0, false), "b plays on");
        assert!(!beat("a", 43_000, 1200.0, false), "a paused, b wrote since");
        assert!(!beat("a", 53_000, 1200.5, false), "30 s on, still");
        assert!(beat("a", 54_000, 1260.0, false), "a seeks vs its own write");
        assert!(
            beat("a", 55_000, 1260.0, true),
            "a state change still writes"
        );
        assert!(!beat("b", 56_000, 3010.4, false), "b still");
        assert!(
            d.flush("k", 57_000, 100.0, 3600.0, false),
            "a beat without sid has its own key"
        );
    }

    #[test]
    fn a_long_pause_is_not_pruned_and_a_moved_reading_still_writes() {
        let d = Debounce::default();
        let beat = |now, r| d.flush_reading(("k", Some("a")), now, 5.0, 0.0, false, r);
        assert!(beat(0, None));
        for i in 1..=60 {
            assert!(!beat(i * 10_000, None), "paused beat {i}");
        }
        let at = |p| {
            Some(Reading {
                progression: Some(p),
                locator: None,
            })
        };
        assert!(beat(610_000, at(0.1)));
        assert!(!beat(620_000, at(0.1)));
        assert!(beat(630_000, at(0.2)), "reading moved at the same position");
    }

    #[test]
    fn a_flush_is_recorded_before_the_write_and_old_keys_are_pruned() {
        let d = Debounce::default();
        d.flush("old", 0, 0.0, 0.0, false);
        assert!(d.flush("new", 300_001, 0.0, 0.0, false));
        let keys: Vec<_> = d.0.lock_clean().keys().cloned().collect();
        assert_eq!(keys, ["new"]);
    }

    #[test]
    fn response_has_its_shapes() {
        let body = |r: Response| async {
            let (p, b) = r.into_parts();
            (
                p.status.as_u16(),
                axum::body::to_bytes(b, usize::MAX).await.unwrap(),
            )
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let st = Some(Some(json!({"id": 1})));
        rt.block_on(async {
            assert_eq!(body(reply(false, false, None)).await.1.len(), 0);
            assert_eq!(
                &body(reply(true, false, None)).await.1[..],
                br#"{"sessionLost":true}"#
            );
            assert_eq!(
                &body(reply(true, true, None)).await.1[..],
                br#"{"sessionLost":true,"superseded":true}"#
            );
            assert_eq!(
                &body(reply(false, true, None)).await.1[..],
                br#"{"superseded":true}"#
            );
            assert_eq!(
                &body(reply(false, false, st.clone())).await.1[..],
                br#"{"state":{"id":1}}"#
            );
            assert_eq!(
                &body(reply(true, false, st)).await.1[..],
                br#"{"sessionLost":true,"state":{"id":1}}"#
            );
            assert_eq!(
                &body(reply(false, false, Some(None))).await.1[..],
                br#"{"state":null}"#
            );
        });
    }

    #[test]
    fn connection_id_prefers_body_then_header_then_polled_target() {
        let mut h = HeaderMap::new();
        h.insert("x-fliks-sse-connection", "hdr".parse().unwrap());
        let b = |v: Value| sse_connection_id(&v, &h);
        assert_eq!(
            b(json!({"sseConnectionId": "body", "targetId": "t"})).as_deref(),
            Some("body")
        );
        assert_eq!(b(json!({"sseConnectionId": ""})).as_deref(), Some(""));
        assert_eq!(b(json!({"targetId": "t"})).as_deref(), Some("hdr"));
        let none = HeaderMap::new();
        assert_eq!(
            sse_connection_id(&json!({"targetId": "t"}), &none).as_deref(),
            Some("polled:t")
        );
        assert_eq!(sse_connection_id(&json!({}), &none), None);
    }

    #[test]
    fn served_rung_needs_a_transcode_a_ladder_and_prefers_the_hdr_key() {
        use fliks_engine_core::api::BitrateHint;
        let hint = |v| BitrateHint {
            video_bitrate_bps: v,
            audio_bitrate_bps: 0,
            total_bitrate_bps: 0,
        };
        let mut s = live();
        s.kind = SessionKind::Transcode;
        s.quality = Some("720p".into());
        assert_eq!(served_rung_bitrate(&s), None, "no ladder");
        s.bitrate_by_quality = Some(
            [
                ("720p".into(), hint(4_000)),
                ("720p-hdr".into(), hint(6_000)),
            ]
            .into(),
        );
        s.hdr_ladder = false;
        assert_eq!(served_rung_bitrate(&s), Some(4_000.0));
        s.hdr_ladder = true;
        assert_eq!(served_rung_bitrate(&s), Some(6_000.0));
        s.quality = Some("720p-hdr".into());
        assert_eq!(
            served_rung_bitrate(&s),
            Some(6_000.0),
            "already hdr: plain lookup"
        );
        s.kind = SessionKind::Remux;
        assert_eq!(served_rung_bitrate(&s), None);
        s.kind = SessionKind::Transcode;
        s.quality = None;
        assert_eq!(served_rung_bitrate(&s), None);
        s.quality = Some("360p".into());
        s.bitrate_by_quality = Some([("360p".into(), hint(0))].into());
        assert_eq!(served_rung_bitrate(&s), None, "zero is absent");
    }

    #[test]
    fn remote_state_echoes_null_and_absent_body_fields_and_the_stored_ones() {
        let wire = |b: Value, s: &LiveSession| {
            serde_json::to_value(remote_state("t".into(), s, 7, &b)).unwrap()
        };
        let e = wire(
            json!({"mediaFileId": null, "durationSeconds": null}),
            &live(),
        );
        assert_eq!(e["mediaFileId"], Value::Null);
        assert_eq!(e["durationSeconds"], Value::Null);
        let e = wire(json!({"mediaFileId": 3, "durationSeconds": 90.5}), &live());
        assert_eq!(
            (e["mediaFileId"].clone(), e["durationSeconds"].clone()),
            (json!(3), json!(90.5))
        );
        let e = wire(json!({}), &live());
        assert!(e.get("mediaFileId").is_none() && e.get("durationSeconds").is_none());
        let s = LiveSession {
            supports_volume: None,
            state: play_state(&json!({"state": 5})).unwrap(),
            ..live()
        };
        let e = wire(json!({}), &s);
        assert_eq!(
            (e["supportsVolume"].clone(), e["state"].clone()),
            (Value::Null, json!(5))
        );
    }

    #[test]
    fn heartbeat_state_follows_js_truthiness() {
        for (v, kept) in [
            (json!(""), false),
            (json!(0), false),
            (json!(false), false),
            (Value::Null, false),
            (json!("x"), true),
            (json!(1), true),
            (json!(true), true),
            (json!({}), true),
            (json!("paused"), true),
        ] {
            assert_eq!(play_state(&json!({ "state": v })).is_some(), kept, "{v}");
        }
        assert_eq!(
            play_state(&json!({"state": "paused"})),
            Some(PlayState::Paused)
        );
        let b = presence_beat(&json!({"supportsVolume": null}), None, None, (None, None));
        assert_eq!(b.supports_volume, Some(None));
        assert_eq!(
            presence_beat(&json!({}), None, None, (None, None)).supports_volume,
            None
        );
    }
}
