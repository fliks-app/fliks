use super::{
    Identity,
    activity::{List, load_tasks, merge, paged, task_entries},
    sse,
    ticket::TTL as TICKET_TTL,
};
use crate::{
    http::{
        AppError,
        auth::{ApiAuthed, Caller, SessionAuthed, load_enabled, load_session_user},
        validate::ValidJson,
    },
    state::AppState,
    tasks::TaskRow,
};
use axum::{
    Json, Router,
    body::Body,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use fliks_domain::acl::{Action, Subject as Resource};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/system/events", get(events))
        .route("/api/system/events/ticket", post(event_ticket))
        .route("/api/system/events/keepalive", post(keepalive))
        .route("/api/system/activity", get(activity))
}

/// The user and session of a stream request: a redeemed one-time `?ticket=`, else the session credential.
pub async fn credential(
    st: &AppState,
    ticket: Option<String>,
    session: Result<SessionAuthed, AppError>,
) -> Result<(i32, Option<i32>), AppError> {
    match ticket {
        Some(ticket) => {
            let unauthorized = || AppError::bare(StatusCode::UNAUTHORIZED);
            let (id, sid) = st.sse_tickets.redeem(&ticket).ok_or_else(unauthorized)?;
            let user = match sid {
                Some(sid) => load_session_user(&st.db, id, sid).await?,
                None => load_enabled(&st.db, id).await?,
            };
            Ok((user.ok_or_else(unauthorized)?.0.id, sid))
        }
        None => {
            let a = session?.0;
            Ok((a.user.id, a.session))
        }
    }
}

fn param(q: &[(String, String)], key: &str) -> Option<String> {
    q.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

/// One-time URL credential for the events stream: native clients cannot set a header on `EventSource`.
#[utoipa::path(post, path = "/api/system/events/ticket", responses((status = 201)))]
pub async fn event_ticket(State(st): State<AppState>, SessionAuthed(a): SessionAuthed) -> Response {
    (
        StatusCode::CREATED,
        Json(json!({"ticket": st.sse_tickets.mint(a.user.id, a.session), "expiresIn": TICKET_TTL.as_secs()})),
    )
        .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Keepalive {
    connection_id: String,
}

/// A client's proof that it still reads its stream; a silent one stops being listed as a target.
#[utoipa::path(post, path = "/api/system/events/keepalive", responses((status = 204)))]
pub async fn keepalive(
    State(st): State<AppState>,
    SessionAuthed(a): SessionAuthed,
    ValidJson(dto): ValidJson<Keepalive>,
) -> Result<StatusCode, AppError> {
    if st.hub.keepalive(a.user.id, &dto.connection_id) {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::not_found("events.error_unknown_connection"))
    }
}

// Auth runs once at connect: a later token expiry or disable does not close the stream. `?ticket=` is the
// credential of native clients; the session token (cookie or Bearer, never `?token=`) stays accepted for released ones.
#[utoipa::path(get, path = "/api/system/events", responses((status = 200)))]
pub async fn events(
    State(st): State<AppState>,
    session: Result<SessionAuthed, AppError>,
    headers: HeaderMap,
    Query(q): Query<Vec<(String, String)>>,
) -> Result<Response, AppError> {
    let (user_id, sid) = credential(&st, param(&q, "ticket"), session).await?;
    let identity = Identity {
        target_id: param(&q, "device"),
        form_factor: param(&q, "ff"),
        tv_platform: param(&q, "tvPlatform"),
        device_name: param(&q, "name"),
        lang: param(&q, "lang").filter(|l| !l.is_empty() && l.len() <= 16),
        user_agent: headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned),
    };
    let me = identity.target_id.clone().filter(|t| !t.is_empty());
    let conn = st.hub.connect_session(user_id, sid, identity);
    if let Some(me) = me {
        crate::account_session::observe(&st, user_id, &conn.id, &me).await;
    }
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/event-stream"),
            (header::CONNECTION, "keep-alive"),
            (
                header::CACHE_CONTROL,
                "private, no-cache, no-store, must-revalidate, max-age=0, no-transform",
            ),
            (header::PRAGMA, "no-cache"),
            (header::HeaderName::from_static("expire"), "0"),
            (header::HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        Body::from_stream(sse::stream(conn)),
    )
        .into_response())
}

// `Number.parseInt(x, 10)` accepted only when finite and positive, else the default.
fn positive(q: &[(String, String)], key: &str, default: usize) -> usize {
    let Some(raw) = q
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.trim_start())
    else {
        return default;
    };
    let digits = raw.strip_prefix(['+', '-']).unwrap_or(raw);
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    let n = digits[..end]
        .parse::<usize>()
        .unwrap_or(if end > 0 { usize::MAX } else { 0 });
    if raw.starts_with('-') || n == 0 {
        default
    } else {
        n
    }
}

#[utoipa::path(get, path = "/api/system/activity", responses((status = 200)), security(("bearerKey" = []), ("headerKey" = [])))]
pub async fn activity(
    State(st): State<AppState>,
    a: ApiAuthed,
    Query(q): Query<Vec<(String, String)>>,
) -> Result<Json<List>, AppError> {
    a.require(Action::Read, Resource::Settings)?;
    let (page, limit) = (positive(&q, "page", 1), positive(&q, "limit", 25));
    let scope = crate::libraries::key_scope(&st.db, &a).await?;
    // `source=registry` is the parity runner's idle probe: seeded tasks never settle.
    let rows = if param(&q, "source").as_deref() == Some("registry") {
        vec![]
    } else {
        load_tasks(&st).await?
    };
    let mut tasks = task_entries(&rows, &st.tasks.progress().get_many(&ids_of(&rows)));
    let mut ids = st.hub.activity().media_ids();
    ids.extend(tasks.iter().filter_map(|t| t.media));
    let shown: Option<HashSet<i64>> = match &scope {
        None => None,
        Some(scope) => Some(
            sqlx::query_scalar(
                r#"SELECT id::bigint FROM media
                   WHERE id = ANY($1::bigint[]) AND media_visible("libraryId", type, "ageRating", $2, $3, $4)"#,
            )
            .bind(&ids)
            .bind(&scope.libs)
            .bind(scope.max_age)
            .bind(scope.unrated)
            .fetch_all(&st.db)
            .await?
            .into_iter()
            .collect(),
        ),
    };
    // A subject with no media id cannot be checked against the key's libraries; nor can a task with no media.
    let registry = match &shown {
        None => st.hub.activity().rows_where(|_| true),
        Some(shown) => st.hub.activity().rows_where(|e| {
            e.subject
                .as_ref()
                .is_none_or(|s| s.media_id.is_some_and(|m| shown.contains(&m)))
        }),
    };
    if let Some(shown) = &shown {
        tasks.retain(|t| t.media.is_some_and(|m| shown.contains(&m)));
    }
    let entries = tasks.into_iter().map(|t| t.entry).collect();
    let (registry, dropped) = registry;
    Ok(Json(paged(merge(registry, entries), dropped, page, limit)))
}

fn ids_of(rows: &[(TaskRow, i64)]) -> Vec<i64> {
    rows.iter().map(|(r, _)| r.id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(k: &str, v: &str) -> Vec<(String, String)> {
        vec![(k.into(), v.into())]
    }

    #[test]
    fn page_and_limit_parse_like_number_parse_int() {
        let p = |v: &str| positive(&q("page", v), "page", 7);
        assert_eq!(
            [
                p("3"),
                p("0"),
                p("-3"),
                p("abc"),
                p(""),
                p("1e3"),
                p(" 5"),
                p("+4"),
                p("2x")
            ],
            [3, 7, 7, 7, 7, 1, 5, 4, 2]
        );
        assert_eq!(positive(&[], "page", 1), 1);
        assert_eq!(p("99999999999999999999999"), usize::MAX);
    }
}
