//! `POST /engine/resolve` (`engine-glue.md` section F): the engine asks whether a credential may read
//! a media file, and where it is; `live` asks the live TV sessions.
use crate::{
    access::{
        Policy,
        share::{self, ShareViewer},
    },
    device_tokens,
    http::{
        AppError,
        auth::{RoleRow, UserRow, load_enabled, load_session_user},
        cookies::{ACCESS_COOKIE, cookie_value},
        validate::ValidJson,
    },
    libraries::Visibility,
    state::AppState,
};
use axum::{
    Json,
    extract::{FromRequestParts, State},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
};
use fliks_domain::{
    acl::{Action, Permissions, Subject},
    media::family::Family,
};
use fliks_engine_core::{
    api::{
        ResolveCredentialSource, ResolveMediaId, ResolvePurpose, ResolveRequest, ResolveResponse,
        ResolvedPart,
    },
    jsnum,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use subtle::ConstantTimeEq;

const TTL_S: f64 = 60.0;
/// A device token answers for less, so a revocation is felt sooner (`device-tokens.md` rule 8).
const DEVICE_TTL_S: f64 = 30.0;
const PURPOSES: &str = "stream, download, sprite, subtitle, live, probe";
const SOURCES: &str = "cookie, bearer, query, path, basic";
const KEYS: [&str; 6] = [
    "mediaId",
    "credential",
    "credentialSource",
    "purpose",
    "subtitleId",
    "streamIndex",
];

/// `Authorization` is exactly `Bearer <token>`, compared in constant time.
pub(crate) fn bearer_is(headers: &HeaderMap, token: &str) -> bool {
    let digest = |s: &str| Sha256::digest(s.as_bytes());
    let got = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    digest(got)
        .ct_eq(&digest(&format!("Bearer {token}")))
        .into()
}

/// The token of an `Authorization: Bearer <token>` header.
pub(crate) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// `EngineHostGuard`: only the engine, presenting the per-process host token, gets through.
pub struct HostAuth;

impl FromRequestParts<AppState> for HostAuth {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, AppError> {
        if bearer_is(&parts.headers, st.engine.host_token()) {
            Ok(Self)
        } else {
            Err(AppError::bare(StatusCode::UNAUTHORIZED))
        }
    }
}

/// Why a request is not answered with an allow: a refusal the routes would give as a 4xx, or a host fault.
enum Fail {
    Denied,
    Fault(AppError),
}

impl From<sqlx::Error> for Fail {
    fn from(e: sqlx::Error) -> Self {
        Self::Fault(e.into())
    }
}

fn deny() -> ResolveResponse {
    ResolveResponse {
        allow: false,
        path: None,
        owner_id: None,
        format: None,
        rate_bps: None,
        max_concurrent: None,
        ttl_s: Some(TTL_S),
        parts: vec![],
    }
}

/// A live denial names the known user so the engine ends only that owner's viewer.
fn denied_for(req: &ResolveRequest, user_id: i32) -> ResolveResponse {
    ResolveResponse {
        owner_id: (req.purpose == ResolvePurpose::Live).then(|| user_id.to_string()),
        ..deny()
    }
}

#[utoipa::path(post, path = "/engine/resolve", responses((status = 200)))]
pub async fn resolve(
    State(st): State<AppState>,
    _guard: HostAuth,
    ValidJson(body): ValidJson<Value>,
) -> Result<Json<ResolveResponse>, AppError> {
    let request = parse(&body).map_err(AppError::bad_request)?;
    if let Some(answer) = crate::queue::grant_answer(&st, &request).await? {
        return Ok(Json(answer));
    }
    if let Some(token) = share_credential(&request) {
        return Ok(Json(share_resolve(&st, &request, &token).await?));
    }
    let Some(caller) = user_for(&st, &request).await? else {
        return Ok(Json(deny()));
    };
    let Caller {
        user,
        perms,
        raw,
        live: bound,
        file,
        device,
        download_only,
        policy,
    } = caller;
    if download_only
        && !matches!(
            request.purpose,
            ResolvePurpose::Stream | ResolvePurpose::Download | ResolvePurpose::Subtitle
        )
    {
        return Ok(Json(deny()));
    }
    // A device token opens the purposes of its kind only: a live viewer names no file and no owner.
    if device.is_some_and(|k| !k.opens(request.purpose)) {
        return Ok(Json(deny()));
    }
    // A device token opens the families of its catalogue only (a Kobo, text editions): it travels in URLs.
    if let Some(families) = device.and_then(device_tokens::Kind::families)
        && !in_families(&st, &request.media_id, &families).await?
    {
        return Ok(Json(deny()));
    }
    // A live token opens its own viewer's data plane only; a bare denial ends nobody's viewer.
    if bound.is_some_and(|b| request.media_id != ResolveMediaId::Live(b)) {
        return Ok(Json(deny()));
    }
    // A file-bound stream token opens its own file only (sprites and subtitles are of that file too).
    if file.is_some_and(|mf| request.media_id != ResolveMediaId::File(mf)) {
        return Ok(Json(deny()));
    }
    let gate = Gate::User {
        user: &user,
        perms: &perms,
        raw: &raw,
    };
    match locate(&st, &gate, &policy, file, &request).await {
        Ok(found) => Ok(Json(ResolveResponse {
            allow: true,
            owner_id: Some(user.id.to_string()),
            ttl_s: Some(found.ttl_s.unwrap_or(if device.is_some() {
                DEVICE_TTL_S
            } else {
                TTL_S
            })),
            ..downloads_metered(found, &policy, request.purpose)
        })),
        Err(Fail::Denied) => Ok(Json(denied_for(&request, user.id))),
        Err(Fail::Fault(e)) => Err(e),
    }
}

/// A share token, which then decides alone: it never falls back to another credential.
fn share_credential(req: &ResolveRequest) -> Option<String> {
    use ResolveCredentialSource::{Basic, Cookie};
    (!matches!(req.credential_source, Some(Basic | Cookie)))
        .then(|| token_of(&req.credential))
        .flatten()
        .filter(|t| share::is_share(t))
}

/// `shares.md` rule 36: a file-bound token streams, reads the sprites and the subtitles of its file.
async fn share_resolve(
    st: &AppState,
    req: &ResolveRequest,
    token: &str,
) -> Result<ResolveResponse, AppError> {
    // Short, so a right given back reopens soon.
    let denied = ResolveResponse {
        ttl_s: Some(DEVICE_TTL_S),
        ..deny()
    };
    let Some(claims) = st.jwt.verify_share(token) else {
        return Ok(denied);
    };
    let (exp, Some(file)) = (claims.exp, claims.mf) else {
        return Ok(denied);
    };
    let purpose_open = matches!(
        req.purpose,
        ResolvePurpose::Stream | ResolvePurpose::Sprite | ResolvePurpose::Subtitle
    );
    if !purpose_open || req.media_id != ResolveMediaId::File(file) {
        return Ok(denied);
    }
    let Some(v) = share::viewer(&st.db, claims).await? else {
        return Ok(denied);
    };
    let owner = v.owner_key();
    if st.rooms.is_stopped(&owner) {
        return Ok(denied);
    }
    let left = (exp - chrono::Utc::now().timestamp()).max(0) as f64;
    match locate(st, &Gate::Share(&v), &v.share.policy, Some(file), req).await {
        Ok(found) => Ok(ResolveResponse {
            owner_id: Some(owner),
            ttl_s: Some(left.min(DEVICE_TTL_S)),
            ..found
        }),
        Err(Fail::Denied) => Ok(denied),
        Err(Fail::Fault(e)) => Err(e),
    }
}

/// Whose rights a file or subtitle is read under.
enum Gate<'a> {
    User {
        user: &'a UserRow,
        perms: &'a Permissions,
        raw: &'a [String],
    },
    Share(&'a ShareViewer),
}

/// The DTO checks of `ResolveRequestDto` under `forbidNonWhitelisted`, with class-validator style messages.
/// `mediaId` is normalized: a file id for the file purposes, the viewer's session id for `live`; a
/// `mediaId` that is neither is `u32::MAX`, which no file has (the routes answered 400, a denial).
fn parse(body: &Value) -> Result<ResolveRequest, Vec<String>> {
    let empty = serde_json::Map::new();
    let obj = body.as_object().unwrap_or(&empty);
    let mut errors: Vec<String> = obj
        .keys()
        .filter(|k| !KEYS.contains(&k.as_str()))
        .map(|k| format!("property {k} should not exist"))
        .collect();
    let media_id = obj.get("mediaId").filter(|v| !v.is_null());
    if media_id.is_none() {
        errors.push("mediaId should not be null or undefined".into());
    }
    let credential = obj.get("credential").and_then(Value::as_str);
    if credential.is_none() {
        errors.push("credential must be a string".into());
    }
    let purpose = obj
        .get("purpose")
        .and_then(Value::as_str)
        .and_then(|p| serde_json::from_value::<ResolvePurpose>(p.into()).ok());
    if purpose.is_none() {
        errors.push(format!(
            "purpose must be one of the following values: {PURPOSES}"
        ));
    }
    let credential_source = obj
        .get("credentialSource")
        .filter(|v| !v.is_null())
        .and_then(|v| {
            let source = serde_json::from_value::<ResolveCredentialSource>(v.clone()).ok();
            if source.is_none() {
                errors.push(format!(
                    "credentialSource must be one of the following values: {SOURCES}"
                ));
            }
            source
        });
    let mut optional_int = |key: &str| -> Option<u32> {
        let v = obj.get(key).filter(|v| !v.is_null())?;
        let n = v.as_f64().filter(|_| v.is_number());
        if n.is_none_or(|n| n < 0.0) {
            errors.push(format!("{key} must not be less than 0"));
        }
        if n.is_none_or(|n| n.fract() != 0.0) {
            errors.push(format!("{key} must be an integer number"));
        }
        // Beyond u32 no row exists: the same denial the database lookup gave.
        n.map(|n| {
            if n <= f64::from(u32::MAX) {
                n as u32
            } else {
                u32::MAX
            }
        })
    };
    let subtitle_id = optional_int("subtitleId");
    let stream_index = optional_int("streamIndex");
    let (Some(media_id), Some(credential), Some(purpose), true) =
        (media_id, credential, purpose, errors.is_empty())
    else {
        return Err(errors);
    };
    Ok(ResolveRequest {
        media_id: normalize(media_id, purpose),
        credential: credential.to_owned(),
        purpose,
        subtitle_id,
        stream_index,
        credential_source,
    })
}

fn normalize(media_id: &Value, purpose: ResolvePurpose) -> ResolveMediaId {
    if purpose == ResolvePurpose::Live {
        return ResolveMediaId::Live(match media_id {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.as_f64().map_or_else(String::new, jsnum::js_string),
            _ => String::new(),
        });
    }
    let id = match media_id {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => jsnum::number(s),
        _ => None,
    };
    ResolveMediaId::File(
        id.filter(|n| n.fract() == 0.0 && *n > 0.0 && *n < f64::from(u32::MAX))
            .map_or(u32::MAX, |n| n as u32),
    )
}

/// `tokenOf`: `Bearer <jwt>`, else the `fliks_access` of a cookie header, else the bare token.
fn token_of(credential: &str) -> Option<String> {
    let c = credential.trim();
    let words: Vec<&str> = c.split_whitespace().collect();
    let token = if let [scheme, token] = words[..]
        && scheme.eq_ignore_ascii_case("bearer")
    {
        token.to_owned()
    } else if c.contains('=') {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_bytes(c.as_bytes()).ok()?);
        cookie_value(&headers, ACCESS_COOKIE)?
    } else {
        c.to_owned()
    };
    (!token.is_empty()).then_some(token)
}

/// Who a resolve acts for: the user, what the credential is bound to, and whether it is a device token.
struct Caller {
    user: UserRow,
    perms: Permissions,
    raw: Vec<String>,
    live: Option<String>,
    file: Option<u32>,
    device: Option<device_tokens::Kind>,
    /// A download token: its file's stream, download and subtitle purposes only.
    download_only: bool,
    policy: Policy,
}

impl Caller {
    fn of(user: UserRow, role: Option<RoleRow>, live: Option<String>, file: Option<u32>) -> Self {
        let unlimited = user.unlimited(role.as_ref());
        let policy = Policy::resolve(&user.limits, role.as_ref().map(|r| &r.limits), unlimited);
        let granted = role.map(|r| r.permissions).unwrap_or_default();
        let perms = Permissions::from(&granted, user.is_admin);
        // `User.permissions`: an admin holds `manage:all` whatever the role says.
        let raw = if user.is_admin {
            vec!["manage:all".to_owned()]
        } else {
            granted
        };
        Self {
            user,
            perms,
            raw,
            live,
            file,
            device: None,
            download_only: false,
            policy,
        }
    }
}

/// Same rules as `Authed` (signature, expiry, enabled user, live session) except that a `scope` claim
/// is accepted: players carry stream tokens in their URLs. A credential no JWT resolves may be a device token.
async fn user_for(st: &AppState, req: &ResolveRequest) -> Result<Option<Caller>, AppError> {
    let claims = (req.credential_source != Some(ResolveCredentialSource::Basic))
        .then(|| token_of(&req.credential).and_then(|t| st.jwt.verify(&t)))
        .flatten();
    let Some(claims) = claims else {
        return device_user(st, req).await;
    };
    let Some(sid) = claims.sid else {
        return device_stream_credential(st, &claims).await;
    };
    let (live, file) = (claims.live, claims.mf);
    let download_only = claims.scope == Some(crate::auth_token::TokenScope::Download);
    if download_only && file.is_none() {
        return Ok(None);
    }
    Ok(load_session_user(&st.db, claims.sub, sid, claims.rid)
        .await?
        .map(|(user, role)| Caller {
            download_only,
            ..Caller::of(user, role, live, file)
        }))
}

/// A session-less stream token minted for a `subsonic` or `abs` row (`device-tokens.md` rule 16): valid while
/// the row lives unrenewed and its owner is enabled, and only for the file it names.
async fn device_stream_credential(
    st: &AppState,
    claims: &crate::auth_token::Claims,
) -> Result<Option<Caller>, AppError> {
    let (Some(dt), Some(ds), Some(mf), true) = (
        claims.dt,
        claims.ds.as_deref(),
        claims.mf,
        claims.live.is_none(),
    ) else {
        return Ok(None);
    };
    if claims.scope != Some(crate::auth_token::TokenScope::Stream) {
        return Ok(None);
    }
    let Some(kind) = device_tokens::stream_alive(&st.db, dt, claims.sub, ds).await? else {
        return Ok(None);
    };
    Ok(load_enabled(&st.db, claims.sub)
        .await?
        .map(|(user, role)| Caller {
            device: Some(kind),
            ..Caller::of(user, role, None, Some(mf))
        }))
}

/// Whether the file is the part of an item of an edition of one of `families`.
async fn in_families(
    st: &AppState,
    id: &ResolveMediaId,
    families: &[Family],
) -> Result<bool, AppError> {
    let ResolveMediaId::File(id) = id else {
        return Ok(false);
    };
    let families: Vec<&str> = families.iter().map(|f| f.as_str()).collect();
    Ok(sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM item_parts ip JOIN items i ON i.id = ip."itemId"
             JOIN editions e ON e.id = i."editionId" WHERE ip."mediaFileId" = $1 AND e.family = ANY($2))"#,
    )
    .bind(*id as i32)
    .bind(&families)
    .fetch_one(&st.db)
    .await?)
}

/// The owner of a device token (`device-tokens.md` rules 7-12).
async fn device_user(st: &AppState, req: &ResolveRequest) -> Result<Option<Caller>, AppError> {
    let Some(source) = req.credential_source.filter(|s| device_tokens::accepts(*s)) else {
        return Ok(None);
    };
    let secret = match source {
        ResolveCredentialSource::Basic => basic(&req.credential).map(|(_, password)| password),
        _ => token_of(&req.credential),
    };
    let Some(secret) = secret.filter(|s| device_tokens::well_formed(s)) else {
        return Ok(None);
    };
    let Some((owner, kind)) = device_tokens::lookup(&st.db, &secret, source).await? else {
        return Ok(None);
    };
    Ok(load_enabled(&st.db, owner)
        .await?
        .map(|(user, role)| Caller {
            device: Some(kind),
            ..Caller::of(user, role, None, None)
        }))
}

/// The token of a `Bearer`/cookie/bare credential, as `locate` reads it.
pub(crate) fn credential_token(c: &str) -> Option<String> {
    token_of(c)
}

/// `Basic <base64(identifier:password)>` as `(identifier, password)`; the identifier is free, at most 255 bytes.
pub(crate) fn basic(credential: &str) -> Option<(String, String)> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut words = credential.split_whitespace();
    let (scheme, encoded) = (words.next()?, words.next()?);
    if !scheme.eq_ignore_ascii_case("basic") || words.next().is_some() {
        return None;
    }
    let text = String::from_utf8(STANDARD.decode(encoded).ok()?).ok()?;
    let (id, password) = text.split_once(':')?;
    (id.len() <= 255).then(|| (id.to_owned(), password.to_owned()))
}

async fn locate(
    st: &AppState,
    gate: &Gate<'_>,
    policy: &Policy,
    bound_file: Option<u32>,
    req: &ResolveRequest,
) -> Result<ResolveResponse, Fail> {
    let found = |path: Option<String>, format: Option<&str>| ResolveResponse {
        allow: true,
        path,
        owner_id: None,
        format: format.map(str::to_owned),
        rate_bps: None,
        max_concurrent: None,
        ttl_s: None,
        parts: vec![],
    };
    if req.purpose == ResolvePurpose::Probe {
        return Ok(found(None, None));
    }
    let id = match &req.media_id {
        ResolveMediaId::Live(viewer) => {
            let Gate::User { user, raw, .. } = gate else {
                return Err(Fail::Denied);
            };
            return live(st, viewer, user.id, raw).await;
        }
        ResolveMediaId::File(id) if *id != u32::MAX => *id,
        ResolveMediaId::File(_) => return Err(Fail::Denied),
    };
    if req.purpose == ResolvePurpose::Subtitle
        && let Some(subtitle_id) = req.subtitle_id
    {
        let file = subtitle_on_disk(st, gate, subtitle_id, bound_file).await?;
        let format = file
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        return Ok(found(
            Some(file.to_string_lossy().into_owned()),
            Some(&format),
        ));
    }
    let file = resolve_file(st, gate, id).await?;
    let file = file.to_string_lossy().into_owned();
    match req.purpose {
        ResolvePurpose::Stream | ResolvePurpose::Download => {
            if req.purpose == ResolvePurpose::Download {
                let Gate::User { user, .. } = gate else {
                    return Err(Fail::Denied);
                };
                if crate::access::downloads::grant(&st.db, user.id, id as i32, policy)
                    .await?
                    .is_err()
                {
                    return Err(Fail::Denied);
                }
                st.queue.note_download(id as i32);
            }
            let parts = crate::stream::audio_parts_of_file(&st.db, id as i32).await?;
            let format = crate::stream::book_format(&crate::stream::extname(&file));
            if parts.is_empty() {
                return Ok(found(Some(file), format));
            }
            let mut out = Vec::with_capacity(parts.len());
            for p in parts {
                let path = resolve_file(st, gate, p.id as u32).await?;
                let path = path.to_string_lossy().into_owned();
                out.push(ResolvedPart {
                    format: crate::stream::book_format(&crate::stream::extname(&path))
                        .map(str::to_owned),
                    path,
                    duration_s: p.duration,
                    start_s: None,
                    end_s: None,
                });
            }
            Ok(ResolveResponse {
                parts: out,
                ..found(Some(file), format)
            })
        }
        ResolvePurpose::Sprite => Ok(found(None, None)),
        ResolvePurpose::Subtitle if req.stream_index.is_none() => Err(Fail::Denied),
        ResolvePurpose::Subtitle => Ok(found(Some(file), Some("embedded"))),
        _ => Ok(found(Some(file), None)),
    }
}

/// A user's download is metered: both limits are always sent (0 = none), a worker's carry neither.
fn downloads_metered(
    found: ResolveResponse,
    policy: &Policy,
    purpose: ResolvePurpose,
) -> ResolveResponse {
    if purpose != ResolvePurpose::Download {
        return found;
    }
    let (rate, concurrent) = crate::access::downloads::engine_limits(policy);
    ResolveResponse {
        rate_bps: Some(rate),
        max_concurrent: Some(concurrent),
        ..found
    }
}

/// A live viewer's data plane: allowed while the channel stays playable for its owner, re-checked on every request.
async fn live(
    st: &AppState,
    viewer: &str,
    user_id: i32,
    perms: &[String],
) -> Result<ResolveResponse, Fail> {
    match crate::livetv::session::resolve_live(st, viewer, user_id, perms).await {
        Ok(true) => Ok(ResolveResponse {
            allow: true,
            path: None,
            owner_id: None,
            format: None,
            rate_bps: None,
            max_concurrent: None,
            ttl_s: Some(0.0),
            parts: vec![],
        }),
        Ok(false) => Err(Fail::Denied),
        Err(e) => Err(Fail::Fault(e)),
    }
}

/// Where a file row sits: its library, its folder root and the path stored under that root.
struct Located {
    library_id: Option<i32>,
    kind: Option<String>,
    age: Option<i16>,
    folder_path: String,
    stored: String,
}

/// Where a subtitle row sits: its library and the path stored under the folder root.
struct SubLocated {
    library_id: Option<i32>,
    kind: Option<String>,
    age: Option<i16>,
    stored: Option<String>,
    media_id: i32,
    file_id: Option<i32>,
}

async fn located(st: &AppState, id: i32) -> Result<Located, Fail> {
    sqlx::query_as!(
        Located,
        r#"SELECT m."libraryId" AS library_id, m.type AS kind, m."ageRating" AS age, lf.path AS folder_path, mf."relativePath" AS stored
           FROM media_files mf
           LEFT JOIN media m ON m."id" = mf."mediaId"
           JOIN library_folders lf ON lf."id" = mf."folderId"
           WHERE mf."id" = $1"#,
        id
    )
    .fetch_optional(&st.db)
    .await?
    .ok_or(Fail::Denied)
}

/// The row's file as an absolute path that exists and stays under the folder root through symlinks.
async fn contained_path(row: &Located) -> Result<PathBuf, Fail> {
    let absolute = crate::ingest::fsx::locate(&row.folder_path, &row.stored).ok_or(Fail::Denied)?;
    tokio::fs::metadata(&absolute)
        .await
        .map_err(|_| Fail::Denied)?;
    crate::ingest::fsx::contained(&row.folder_path, absolute)
        .await
        .ok_or(Fail::Denied)
}

/// A file read for a leased job, no user behind it: the queue's own grant is the authorization.
pub(crate) async fn library_path(st: &AppState, id: i32) -> Result<Option<PathBuf>, AppError> {
    let found = match located(st, id).await {
        Ok(row) => contained_path(&row).await,
        Err(e) => Err(e),
    };
    match found {
        Ok(p) => Ok(Some(p)),
        Err(Fail::Denied) => Ok(None),
        Err(Fail::Fault(e)) => Err(e),
    }
}

/// A media file the caller may read, as its absolute path: library ACL or share cover, then the path must
/// stay under the folder root, exist, and not escape it through a symlink. Every refusal is a 404 to the routes.
async fn resolve_file(st: &AppState, gate: &Gate<'_>, id: u32) -> Result<PathBuf, Fail> {
    let id = i32::try_from(id).map_err(|_| Fail::Denied)?;
    let row = located(st, id).await?;
    match gate {
        Gate::User { user, perms, .. } => {
            let vis = visibility_for(st, user, perms).await?;
            check_library(&vis, row.library_id, row.kind.as_deref(), row.age)?;
            check_file_edition(st, &vis, id).await?;
        }
        Gate::Share(v) => {
            if !v.share.covers_file(&st.db, id).await? {
                return Err(Fail::Denied);
            }
        }
    }
    contained_path(&row).await
}

/// The user's visibility, built once per resolution.
async fn visibility_for(
    st: &AppState,
    user: &UserRow,
    perms: &Permissions,
) -> Result<Visibility, Fail> {
    Ok(
        crate::libraries::visibility_of(&st.db, user.id, perms.can(Action::Manage, &Subject::All))
            .await?,
    )
}

/// The file gate: its media must be visible to the user.
async fn check_file_edition(st: &AppState, vis: &Visibility, file: i32) -> Result<(), Fail> {
    crate::libraries::assert_file_accessible(&st.db, file, vis)
        .await
        .map_err(|_| Fail::Denied)
}

/// An external subtitle's file: under the media directory by realpath, a regular file, never a link.
/// A file-bound token reads the subtitles of its file, or of its media for one that names no file.
async fn subtitle_on_disk(
    st: &AppState,
    gate: &Gate<'_>,
    id: u32,
    bound_file: Option<u32>,
) -> Result<PathBuf, Fail> {
    let id = i32::try_from(id).map_err(|_| Fail::Denied)?;
    let row = sqlx::query_as!(
        SubLocated,
        r#"SELECT m."libraryId" AS library_id, m.type AS kind, m."ageRating" AS age, sf."filePath" AS stored,
             sf."mediaId" AS media_id, sf."mediaFileId" AS file_id
           FROM subtitle_files sf
           LEFT JOIN media m ON m."id" = sf."mediaId"
           WHERE sf."id" = $1
             AND ($2::int IS NULL OR sf."mediaFileId" = $2 OR (sf."mediaFileId" IS NULL
               AND EXISTS (SELECT 1 FROM media_files f WHERE f.id = $2 AND f."mediaId" = sf."mediaId")))"#,
        id,
        bound_file.map(|f| f as i32)
    )
    .fetch_optional(&st.db)
    .await?
    .ok_or(Fail::Denied)?;
    match gate {
        Gate::User { user, perms, .. } => {
            let vis = visibility_for(st, user, perms).await?;
            check_library(&vis, row.library_id, row.kind.as_deref(), row.age)?;
            if let Some(f) = row.file_id {
                check_file_edition(st, &vis, f).await?;
            }
        }
        // A subtitle with no file belongs to the whole title: one episode shared does not open it.
        Gate::Share(v) => {
            let covered = match row.file_id {
                Some(f) => v.share.covers_file(&st.db, f).await?,
                None => v.share.covers_whole_media(&st.db, row.media_id).await?,
            };
            if !covered {
                return Err(Fail::Denied);
            }
        }
    }
    let stored = row
        .stored
        .filter(|s| !s.trim().is_empty())
        .ok_or(Fail::Denied)?;
    // The real parent stays under the media directory and the file is a regular one.
    let media = crate::subtitles::files::load_media_of(&st.db, row.media_id, row.file_id)
        .await?
        .ok_or(Fail::Denied)?;
    let dirs = media.dirs("no root").map_err(|_| Fail::Denied)?;
    let absolute = dirs.resolve_file(stored.trim()).map_err(|_| Fail::Denied)?;
    dunce::canonicalize(&absolute).map_err(|_| Fail::Denied)
}

/// The media's visibility to the user; a media outside a library is denied to everyone.
fn check_library(
    vis: &Visibility,
    library_id: Option<i32>,
    kind: Option<&str>,
    age: Option<i16>,
) -> Result<(), Fail> {
    vis.allows(library_id, kind.unwrap_or_default(), age)
        .then_some(())
        .ok_or(Fail::Denied)
}

/// `path.resolve(base, rel)` without touching the disk: `rel` wins when absolute, `.` and `..` fold.
pub(crate) fn lexical_resolve(base: &Path, rel: &str) -> PathBuf {
    fliks_domain::media::path::fold(&base.join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn credentials_come_as_bearer_cookie_or_bare_token() {
        for (c, want) in [
            ("Bearer abc", Some("abc")),
            ("  bearer   abc ", Some("abc")),
            ("fliks_access=abc; other=1", Some("abc")),
            ("other=1; fliks_access=a%20b", Some("a b")),
            ("abc", Some("abc")),
            ("Bearer a b", Some("Bearer a b")),
            ("Bearer", Some("Bearer")),
            ("other=1", None),
            ("fliks_access=", None),
            ("", None),
        ] {
            assert_eq!(token_of(c).as_deref(), want, "{c:?}");
        }
    }

    #[test]
    fn basic_credentials_carry_a_free_identifier_and_the_password_after_the_first_colon() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let enc = |t: &str| format!("Basic {}", STANDARD.encode(t));
        let want = |id: &str, pw: &str| Some((id.to_owned(), pw.to_owned()));
        assert_eq!(basic(&enc("reader:s3:cret")), want("reader", "s3:cret"));
        assert_eq!(basic(&enc(":pw")), want("", "pw"));
        assert_eq!(
            basic(&format!("basic  {}", STANDARD.encode("a:b"))),
            want("a", "b")
        );
        for bad in [
            "Basic".to_owned(),
            "Basic !!!".to_owned(),
            "Bearer abc".to_owned(),
            enc("no-colon"),
            enc(&format!("{}:pw", "x".repeat(256))),
            format!("{} extra", enc("a:b")),
        ] {
            assert_eq!(basic(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn lexical_resolve_folds_dots_and_lets_absolute_paths_win() {
        let root = Path::new("/m/Movie");
        assert_eq!(
            lexical_resolve(root, "a/../b.mkv"),
            Path::new("/m/Movie/b.mkv")
        );
        assert_eq!(lexical_resolve(root, ""), Path::new("/m/Movie"));
        assert_eq!(lexical_resolve(root, "/etc/x"), Path::new("/etc/x"));
        let escaped = lexical_resolve(root, "../Other/x.mkv");
        assert!(!escaped.starts_with(root));
        assert!(
            !lexical_resolve(Path::new("/m/Movie"), "../Movie2/x").starts_with(root),
            "a sibling sharing the prefix is outside"
        );
    }

    #[test]
    fn body_validation_matches_the_dto() {
        let msgs = |v: Value| parse(&v).err().unwrap();
        assert_eq!(
            msgs(json!({})),
            [
                "mediaId should not be null or undefined",
                "credential must be a string",
                "purpose must be one of the following values: stream, download, sprite, subtitle, live, probe",
            ]
        );
        assert_eq!(
            msgs(json!({"mediaId": 1, "credential": "x", "purpose": "stream", "extra": 1})),
            ["property extra should not exist"]
        );
        assert_eq!(
            msgs(
                json!({"mediaId": 1, "credential": "x", "purpose": "stream", "credentialSource": "url"})
            ),
            [format!(
                "credentialSource must be one of the following values: {SOURCES}"
            )]
        );
        assert_eq!(
            msgs(
                json!({"mediaId": 1, "credential": "x", "purpose": "stream", "subtitleId": -1, "streamIndex": 1.5})
            ),
            [
                "subtitleId must not be less than 0",
                "streamIndex must be an integer number"
            ]
        );
        assert_eq!(
            msgs(json!({"mediaId": null, "credential": 1, "purpose": "x"})).len(),
            3
        );
        let ok = parse(
            &json!({"mediaId": "12", "credential": "c", "purpose": "download", "subtitleId": null}),
        )
        .unwrap();
        assert_eq!(
            (ok.media_id, ok.subtitle_id),
            (ResolveMediaId::File(12), None)
        );
        let sourced = parse(
            &json!({"mediaId": 1, "credential": "c", "credentialSource": "path", "purpose": "stream"}),
        )
        .unwrap();
        assert_eq!(
            sourced.credential_source,
            Some(ResolveCredentialSource::Path)
        );
    }

    #[test]
    fn media_ids_are_files_or_viewers() {
        let id = |v: Value, p| normalize(&v, p);
        use ResolvePurpose::{Live, Stream};
        assert_eq!(id(json!(7), Stream), ResolveMediaId::File(7));
        assert_eq!(id(json!(" 7 "), Stream), ResolveMediaId::File(7));
        for bad in [
            json!(0),
            json!(-1),
            json!(1.5),
            json!("x"),
            json!(true),
            json!(1e12),
        ] {
            assert_eq!(id(bad, Stream), ResolveMediaId::File(u32::MAX));
        }
        assert_eq!(id(json!("abc"), Live), ResolveMediaId::Live("abc".into()));
        assert_eq!(id(json!(5), Live), ResolveMediaId::Live("5".into()));
    }
}
