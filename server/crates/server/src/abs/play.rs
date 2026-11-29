//! Playback (`abs.md` rules 14-18): the session, its tracks, files, covers and progress sync.
use super::{Abs, items, json, progress};
use crate::{
    device_tokens::{self, Kind},
    http::{AppError, auth::Authed},
    images::{
        self,
        paths::{Size, Target, Variant},
    },
    libraries::visibility,
    state::AppState,
};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{
        HeaderValue, StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE},
    },
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use chrono::{DateTime, TimeZone, Utc};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json as j};
use sha2::Sha256;

/// What a playback session id names: no state is kept, so a restart ends no session.
struct Sid {
    user: i32,
    item: i32,
    version: i32,
    device: i32,
    stamp: String,
}

fn mac(st: &AppState, payload: &str) -> String {
    let mut m = Hmac::<Sha256>::new_from_slice(&st.abs_key).expect("hmac takes any key length");
    m.update(payload.as_bytes());
    device_tokens::hex(&m.finalize().into_bytes()[..16])
}

fn sign(st: &AppState, s: &Sid) -> String {
    let payload = format!(
        "{}.{}.{}.{}.{}",
        s.user, s.item, s.version, s.device, s.stamp
    );
    let body = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&payload);
    format!("{body}.{}", mac(st, &payload))
}

fn parse(st: &AppState, sid: &str) -> Option<Sid> {
    use subtle::ConstantTimeEq;
    let (body, tag) = sid.split_once('.')?;
    let payload = String::from_utf8(
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(body)
            .ok()?,
    )
    .ok()?;
    if !bool::from(mac(st, &payload).as_bytes().ct_eq(tag.as_bytes())) {
        return None;
    }
    let mut p = payload.split('.');
    let s = Sid {
        user: p.next()?.parse().ok()?,
        item: p.next()?.parse().ok()?,
        version: p.next()?.parse().ok()?,
        device: p.next()?.parse().ok()?,
        stamp: p.next()?.to_owned(),
    };
    p.next().is_none().then_some(s)
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "Not found").into_response()
}

pub async fn start(
    State(st): State<AppState>,
    c: Abs,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, AppError> {
    let Some(it) = items::find(&st.db, &c.vis, c.user(), &id).await? else {
        return Ok(not_found());
    };
    let Some(stamp) = device_tokens::stream_stamp(&st.db, c.token_id).await? else {
        return Ok((StatusCode::UNAUTHORIZED, "Unauthorized").into_response());
    };
    let sid = sign(
        &st,
        &Sid {
            user: c.user(),
            item: it.item,
            version: it.version,
            device: c.token_id,
            stamp,
        },
    );
    let item = items::expanded(&st, &c, &it, &sid).await?;
    let media = &item["media"];
    let now = Utc::now().timestamp_millis();
    let start = if it.completed == Some(true) {
        0.0
    } else {
        it.position.unwrap_or(0.0)
    };
    let request: Value = serde_json::from_slice(&body).unwrap_or_default();
    let device = request["deviceInfo"].as_object().map_or_else(
        || j!({"deviceId": "", "manufacturer": "", "model": "", "sdkVersion": 0, "clientVersion": ""}),
        |d| Value::Object(d.clone()),
    );
    Ok(json(j!({
        "id": sid, "userId": c.user().to_string(), "libraryId": it.library.to_string(),
        "libraryItemId": item["id"], "episodeId": null, "mediaType": "book", "mediaMetadata": media["metadata"],
        "chapters": media["chapters"], "displayTitle": it.title, "displayAuthor": media["metadata"]["authorName"],
        "coverPath": media["coverPath"], "duration": it.duration, "playMethod": 0,
        "mediaPlayer": request["mediaPlayer"], "deviceInfo": device, "serverVersion": super::VERSION,
        "date": Utc::now().format("%Y-%m-%d").to_string(), "dayOfWeek": Utc::now().format("%A").to_string(),
        "timeListening": 0, "startTime": start, "currentTime": start, "startedAt": now, "updatedAt": now,
        "audioTracks": media["tracks"], "libraryItem": item,
    })))
}

/// The session of a request, when it is the caller's and its token still lives.
async fn session(st: &AppState, c: &Abs, sid: &str) -> Result<Option<Sid>, AppError> {
    let Some(s) = parse(st, sid).filter(|s| s.user == c.user()) else {
        return Ok(None);
    };
    Ok(Some(s))
}

async fn item_of(st: &AppState, c: &Abs, s: &Sid) -> Result<Option<items::Item>, AppError> {
    let edition: Option<i32> = sqlx::query_scalar(r#"SELECT "editionId" FROM items WHERE id = $1"#)
        .bind(s.item)
        .fetch_optional(&st.db)
        .await?;
    match edition {
        Some(e) => Ok(items::find(&st.db, &c.vis, c.user(), &e.to_string()).await?),
        None => Ok(None),
    }
}

async fn sync_body(st: &AppState, c: &Abs, sid: &str, body: &Bytes) -> Result<Response, AppError> {
    let Some(s) = session(st, c, sid).await? else {
        return Ok(not_found());
    };
    let b: Value = serde_json::from_slice(body).unwrap_or_default();
    if let Some(position) = b["currentTime"].as_f64() {
        let Some(it) = item_of(st, c, &s).await? else {
            return Ok(not_found());
        };
        let duration = b["duration"]
            .as_f64()
            .filter(|d| *d > 0.0)
            .unwrap_or(it.duration);
        progress::record(st, c.user(), &it, position.max(0.0), duration, None, false).await?;
    }
    Ok(json(j!({})))
}

pub async fn sync(
    State(st): State<AppState>,
    c: Abs,
    Path(sid): Path<String>,
    body: Bytes,
) -> Result<Response, AppError> {
    sync_body(&st, &c, &sid, &body).await
}

pub async fn close(
    State(st): State<AppState>,
    c: Abs,
    Path(sid): Path<String>,
    body: Bytes,
) -> Result<Response, AppError> {
    sync_body(&st, &c, &sid, &body).await
}

/// One offline session: where the app left the item, and when.
async fn offline(st: &AppState, c: &Abs, s: &Value) -> Result<bool, AppError> {
    let (Some(id), Some(position)) = (s["libraryItemId"].as_str(), s["currentTime"].as_f64())
    else {
        return Ok(false);
    };
    let Some(it) = items::find(&st.db, &c.vis, c.user(), id).await? else {
        return Ok(false);
    };
    let at: Option<DateTime<Utc>> = s["updatedAt"]
        .as_i64()
        .and_then(|ms| Utc.timestamp_millis_opt(ms).single());
    let duration = s["duration"]
        .as_f64()
        .filter(|d| *d > 0.0)
        .unwrap_or(it.duration);
    progress::record(st, c.user(), &it, position.max(0.0), duration, at, false).await?;
    Ok(true)
}

pub async fn local(State(st): State<AppState>, c: Abs, body: Bytes) -> Result<Response, AppError> {
    let s: Value = serde_json::from_slice(&body).unwrap_or_default();
    Ok(json(j!({"success": offline(&st, &c, &s).await?})))
}

pub async fn local_all(
    State(st): State<AppState>,
    c: Abs,
    body: Bytes,
) -> Result<Response, AppError> {
    let b: Value = serde_json::from_slice(&body).unwrap_or_default();
    let mut results = vec![];
    for s in b["sessions"].as_array().into_iter().flatten() {
        let ok = offline(&st, &c, s).await?;
        results.push(j!({"id": s["id"], "success": ok, "progressSynced": ok}));
    }
    Ok(json(j!({"results": results})))
}

/// The track `n` of a session, 302 to the data plane; the session id carries the proof, as the apps send no header.
pub async fn track(
    State(st): State<AppState>,
    Path((sid, n)): Path<(String, usize)>,
) -> Result<Response, AppError> {
    let Some(s) = parse(&st, &sid) else {
        return Ok(not_found());
    };
    if device_tokens::stream_alive(&st.db, s.device, s.user, &s.stamp).await? != Some(Kind::Abs) {
        return Ok(not_found());
    }
    let Some(a) = Authed::load(&st.db, s.user).await? else {
        return Ok(not_found());
    };
    let vis = visibility(&st.db, &a).await?;
    let file: Option<i32> = sqlx::query_scalar(
        r#"SELECT ip."mediaFileId" FROM item_parts ip JOIN items i ON i.id = ip."itemId"
           JOIN media m ON m.id = i."mediaId" AND m.type = 'book'
             AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)
           WHERE ip."itemId" = $1 AND ip.version = $5 ORDER BY ip.position, ip."mediaFileId"
           OFFSET $6 LIMIT 1"#,
    )
    .bind(s.item)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .bind(s.version)
    .bind(n.saturating_sub(1) as i64)
    .fetch_optional(&st.db)
    .await?;
    match file.filter(|_| n > 0) {
        Some(f) => device_tokens::stream_redirect(&st, &a, s.device, &s.stamp, f, false),
        None => Ok(not_found()),
    }
}

/// An item's file for a download, 302 to the data plane.
pub async fn download(
    State(st): State<AppState>,
    c: Abs,
    Path((id, ino)): Path<(String, i32)>,
) -> Result<Response, AppError> {
    let Some(it) = items::find(&st.db, &c.vis, c.user(), &id).await? else {
        return Ok(not_found());
    };
    if !items::tracks(&st.db, it.item, it.version)
        .await?
        .iter()
        .any(|t| t.file == ino)
    {
        return Ok(not_found());
    }
    let Some(stamp) = device_tokens::stream_stamp(&st.db, c.token_id).await? else {
        return Ok((StatusCode::UNAUTHORIZED, "Unauthorized").into_response());
    };
    device_tokens::stream_redirect(&st, &c.a, c.token_id, &stamp, ino, true)
}

/// The poster of a book: the apps send no credential for it, as the image routes (`images.md` rule 1).
pub async fn cover(State(st): State<AppState>, Path(id): Path<i32>) -> Result<Response, AppError> {
    let media: Option<i32> = sqlx::query_scalar(
        r#"SELECT e."mediaId" FROM editions e JOIN media m ON m.id = e."mediaId" AND m.type = 'book'
           WHERE e.id = $1 AND e.family = 'audio'"#,
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?;
    let bytes = match media {
        Some(m) => images::read(&Target::media(m, Variant::Poster), Size::Full).await,
        None => None,
    };
    Ok(match bytes {
        Some(b) => (
            [
                (CONTENT_TYPE, HeaderValue::from_static("image/jpeg")),
                (
                    CACHE_CONTROL,
                    HeaderValue::from_static("public, max-age=86400"),
                ),
            ],
            b,
        )
            .into_response(),
        None => not_found(),
    })
}
