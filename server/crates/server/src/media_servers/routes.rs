use super::{
    EVENTS, PLEX, PROVIDERS,
    db::{self, Server, Write, not_found},
    emby, has_provider, import, plex,
};
use crate::{
    events::SseEvent,
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson, from_value, int_param},
    },
    outbound::same_url,
    state::AppState,
    tasks::{self, Entry, NewTask, Origin, Outcome},
};
use axum::{
    Json,
    extract::{FromRequest, Request, State},
    http::StatusCode,
};
use fliks_domain::acl::{Action, Subject};
use serde::Deserialize;
use serde_json::{Value, json};

type Res<T> = Result<T, AppError>;

const TYPES: [&str; 4] = ["local", "jellyfin", "emby", "plex"];

/// Raw JSON per field (`null` kept as `Some(Null)`): class-validator's messages are built in `Dto::parse`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawDto {
    #[serde(default, deserialize_with = "present")]
    name: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    r#type: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    url: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    api_key: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    events: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    enabled: Option<Value>,
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

/// `CreateMediaServerDto`, also the body of PUT; `None` is absent, `Some(None)` an explicit `null`.
struct Dto {
    name: String,
    r#type: String,
    url: String,
    api_key: Option<Option<String>>,
    events: Option<Option<Vec<String>>>,
    enabled: Option<Option<bool>>,
}

fn string(v: Option<Value>, field: &str, msgs: &mut Vec<String>) -> String {
    match v {
        Some(Value::String(s)) => s,
        _ => {
            msgs.push(format!("{field} must be a string"));
            String::new()
        }
    }
}

impl Dto {
    fn parse(body: Value) -> Res<Self> {
        let raw: RawDto = from_value(body)?;
        let mut msgs = vec![];
        let name = string(raw.name, "name", &mut msgs);
        let r#type = match raw.r#type {
            Some(Value::String(s)) if TYPES.contains(&s.as_str()) => s,
            _ => {
                msgs.push(format!(
                    "type must be one of the following values: {}",
                    TYPES.join(", ")
                ));
                String::new()
            }
        };
        let url = string(raw.url, "url", &mut msgs);
        let api_key = match raw.api_key {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(s)) => Some(Some(s)),
            _ => {
                msgs.push("apiKey must be a string".into());
                None
            }
        };
        let events = match raw.events {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::Array(a)) if a.iter().all(Value::is_string) => Some(Some(
                a.into_iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect(),
            )),
            other => {
                if !matches!(other, Some(Value::String(_))) {
                    msgs.push("each value in events must be a string".into());
                }
                if !matches!(other, Some(Value::Array(_))) {
                    msgs.push("events must be an array".into());
                }
                None
            }
        };
        let enabled = match raw.enabled {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::Bool(b)) => Some(Some(b)),
            _ => {
                msgs.push("enabled must be a boolean value".into());
                None
            }
        };
        if !msgs.is_empty() {
            return Err(AppError::bad_request(msgs));
        }
        Ok(Self {
            name,
            r#type,
            url,
            api_key,
            events,
            enabled,
        })
    }

    /// A `null` for a NOT NULL column is a 400, never a database 500.
    fn reject_nulls(&self) -> Res<()> {
        let mut msgs = vec![];
        if matches!(self.events, Some(None)) {
            msgs.push("each value in events must be a string");
            msgs.push("events must be an array");
        }
        if matches!(self.enabled, Some(None)) {
            msgs.push("enabled must be a boolean value");
        }
        if msgs.is_empty() {
            Ok(())
        } else {
            Err(AppError::bad_request(msgs))
        }
    }
}

/// Checks only what the write changes, so a stored row re-sent by a 4.x toggle passes.
fn validate(dto: &Dto, cur: Option<&Server>) -> Res<()> {
    let mut msgs = vec![];
    if cur.is_none_or(|c| c.url != dto.url)
        && !reqwest::Url::parse(&dto.url)
            .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
    {
        msgs.push("url must be a URL address".to_owned());
    }
    let events: &[String] = match (&dto.events, cur) {
        (Some(Some(e)), _) => e,
        (_, Some(c)) => &c.events.0,
        _ => &[],
    };
    if cur.is_none_or(|c| c.r#type != dto.r#type || c.events.0 != events) {
        let supported: &[&str] = if has_provider(&dto.r#type) {
            &EVENTS
        } else {
            &[]
        };
        if events.iter().any(|e| !supported.contains(&e.as_str())) {
            msgs.push(if supported.is_empty() {
                format!("type {} supports no events", dto.r#type)
            } else {
                format!(
                    "each value in events must be one of the following values: {}",
                    supported.join(", ")
                )
            });
        }
    }
    if msgs.is_empty() {
        Ok(())
    } else {
        Err(AppError::bad_request(msgs))
    }
}

/// Body parsing after the policy check, guards run before the body pipe.
async fn body(req: Request) -> Res<Value> {
    let ValidJson(v) = ValidJson::<Value>::from_request(req, &()).await?;
    Ok(v)
}

fn id_of(PathParams(raw): PathParams<String>) -> Res<i32> {
    int_param(&raw)
}

async fn one(st: &AppState, id: i32) -> Res<Server> {
    db::find(&st.db, id).await?.ok_or_else(|| not_found(id))
}

#[utoipa::path(get, path = "/api/media-servers/types", responses((status = 200)))]
pub async fn types(a: Authed) -> Res<Json<Value>> {
    a.require(Action::Read, Subject::Settings)?;
    let types = PROVIDERS
        .map(|(kind, label)| json!({"type": kind, "label": label, "supportedEvents": EVENTS}));
    Ok(Json(json!(types)))
}

#[utoipa::path(post, path = "/api/media-servers", responses((status = 201)))]
pub async fn create(
    State(st): State<AppState>,
    a: Authed,
    req: Request,
) -> Res<(StatusCode, Json<Server>)> {
    a.require(Action::Manage, Subject::Settings)?;
    let dto = Dto::parse(body(req).await?)?;
    validate(&dto, None)?;
    let events = dto.events.flatten().unwrap_or_default();
    let id = db::insert(
        &st.db,
        &Write {
            name: &dto.name,
            r#type: &dto.r#type,
            url: &dto.url,
            api_key: Some(dto.api_key.flatten().as_deref().unwrap_or_default()),
            events: &events,
            enabled: dto.enabled.flatten().unwrap_or(true),
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(one(&st, id).await?)))
}

#[utoipa::path(get, path = "/api/media-servers", responses((status = 200)))]
pub async fn list(State(st): State<AppState>, a: Authed) -> Res<Json<Vec<Server>>> {
    a.require(Action::Read, Subject::Settings)?;
    Ok(Json(db::list(&st.db).await?))
}

#[utoipa::path(get, path = "/api/media-servers/{id}", responses((status = 200)))]
pub async fn get_one(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
) -> Res<Json<Server>> {
    a.require(Action::Read, Subject::Settings)?;
    Ok(Json(one(&st, id_of(id)?).await?))
}

#[utoipa::path(put, path = "/api/media-servers/{id}", responses((status = 200)))]
pub async fn update(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
    req: Request,
) -> Res<Json<Server>> {
    a.require(Action::Manage, Subject::Settings)?;
    let id = id_of(id)?;
    let dto = Dto::parse(body(req).await?)?;
    dto.reject_nulls()?;
    let cur = one(&st, id).await?;
    validate(&dto, Some(&cur))?;
    // Absent or "" keeps the stored key on the same URL; null, or a new URL without a new key, clears it.
    let api_key = match dto.api_key.as_ref() {
        Some(None) => None,
        Some(Some(k)) if !k.is_empty() => Some(k.as_str()),
        _ if same_url(&dto.url, &cur.url) => cur.api_key.as_deref(),
        _ => None,
    };
    let events = dto.events.flatten().unwrap_or(cur.events.0);
    db::update(
        &st.db,
        id,
        &Write {
            name: &dto.name,
            r#type: &dto.r#type,
            url: &dto.url,
            api_key,
            events: &events,
            enabled: dto.enabled.flatten().unwrap_or(cur.enabled),
        },
    )
    .await?;
    Ok(Json(one(&st, id).await?))
}

#[utoipa::path(delete, path = "/api/media-servers/{id}", responses((status = 200)))]
pub async fn remove(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
) -> Res<StatusCode> {
    a.require(Action::Manage, Subject::Settings)?;
    let id = id_of(id)?;
    one(&st, id).await?;
    db::delete(&st.db, id).await?;
    Ok(StatusCode::OK)
}

#[utoipa::path(post, path = "/api/media-servers/{id}/test", responses((status = 201)))]
pub async fn test(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
) -> Res<(StatusCode, Json<Value>)> {
    a.require(Action::Manage, Subject::Settings)?;
    let s = one(&st, id_of(id)?).await?;
    let key = s.api_key.as_deref();
    let (ok, message) = if s.r#type == PLEX {
        plex::Conn::new(&s.url, key).test().await
    } else if has_provider(&s.r#type) {
        emby::Conn::new(&s.r#type, &s.url, key).test().await
    } else {
        (false, format!("Type \"{}\" is not supported", s.r#type))
    };
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": ok, "message": message})),
    ))
}

#[utoipa::path(post, path = "/api/media-servers/{id}/import-watch-history", responses((status = 201)))]
pub async fn import_watch_history(
    State(st): State<AppState>,
    a: Authed,
    id: PathParams<String>,
) -> Res<(StatusCode, Json<Value>)> {
    a.require(Action::Manage, Subject::Settings)?;
    let server = one(&st, id_of(id)?).await?;
    if !has_provider(&server.r#type) {
        return Err(AppError::not_found("Watch-history import: not supported"));
    }
    let payload = json!({"serverId": server.id});
    let busy = || AppError::conflict("Import already running");
    if tasks::is_active(&st, "ImportWatchHistory", &payload)
        .await
        .unwrap_or(false)
    {
        return Err(busy());
    }
    st.hub.emit_admin(SseEvent::WatchHistoryImportStarted {
        server_id: i64::from(server.id),
        server_name: server.name.clone(),
    });
    let new = NewTask::new("ImportWatchHistory")
        .payload(payload)
        .origin(Origin::manual(Some(a.user.id)));
    let out = tasks::enqueue_as(&st, new, Entry::Route)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    if out.outcome == Outcome::Refused {
        return Err(busy());
    }
    Ok((StatusCode::CREATED, Json(json!({"ok": true}))))
}

/// The body of an `ImportWatchHistory` task: the import, then the outcome event.
pub async fn run_watch_history(st: &AppState, payload: &Value) -> Result<Option<Value>, String> {
    let id = payload["serverId"]
        .as_i64()
        .and_then(|i| i32::try_from(i).ok())
        .ok_or("payload has no serverId")?;
    let server = one(st, id).await.map_err(|e| format!("{e:?}"))?;
    let (server_id, server_name) = (i64::from(server.id), server.name.clone());
    let imported = if server.r#type == PLEX {
        let plex_tv = st.cfg.plex_tv_url.as_deref();
        plex::import_server(&st.db, &server, plex_tv).await
    } else {
        import::import_server(&st.db, &server).await
    };
    match imported {
        Ok(s) => {
            crate::settings::checklist::mark_data_imported(&st.db).await;
            st.hub.emit_admin(SseEvent::WatchHistoryImportCompleted {
                server_id,
                server_name,
                users: s.users,
                users_created: s.users_created,
                imported: s.imported,
                favorites: s.favorites,
                skipped: s.skipped,
                errors: s.errors.first,
                error_count: s.errors.total,
                unmapped: s.unmapped.first,
                unmapped_count: s.unmapped.total,
            });
            Ok(None)
        }
        Err(error) => {
            tracing::error!("Watch-history import failed: {error}");
            st.hub.emit_admin(SseEvent::WatchHistoryImportFailed {
                server_id,
                server_name,
                error: error.clone(),
            });
            Err(error)
        }
    }
}
