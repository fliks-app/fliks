//! `GET /api/images/*` (`docs/spec/images.md`): public artwork read from the shared data directory.
use crate::{
    http::{
        AppError,
        static_files::{matches_etag, weak_etag},
    },
    images::paths::{Size, Target},
    paths::data_dir,
    state::AppState,
};
use axum::{
    Router,
    body::Body,
    extract::{Path, RawQuery, Request, State},
    http::{
        HeaderValue, StatusCode,
        header::{
            CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH, LAST_MODIFIED, USER_AGENT,
            X_CONTENT_TYPE_OPTIONS,
        },
    },
    response::{IntoResponse, Response},
    routing::get,
};
use std::time::{SystemTime, UNIX_EPOCH};
use tower::ServiceExt;
use tower_http::services::ServeFile;

#[cfg(any(debug_assertions, feature = "test-seams"))]
pub mod guard;
pub mod keys;
pub mod paths;
pub mod remote;
pub mod store;
pub mod upload;

pub use store::ImageStore;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/images/remote", get(proxied))
        .route("/api/images/remote/{key}/{url}", get(proxied_keyed))
        .route("/api/images/{kind}/{id}", get(without_variant))
        .route("/api/images/{kind}/{id}/{variant}", get(with_variant))
        .route("/api/images/{kind}/{id}/{variant}/{key}", get(with_key))
}

fn not_found() -> AppError {
    AppError::bare(StatusCode::NOT_FOUND)
}

#[utoipa::path(get, path = "/api/images/{kind}/{id}", responses((status = 200)))]
pub async fn without_variant(
    State(st): State<AppState>,
    Path((kind, id)): Path<(String, String)>,
    RawQuery(q): RawQuery,
    req: Request,
) -> Result<Response, AppError> {
    keyless(&st, &Caller::of(&req), &kind, &id, None).await?;
    serve(&st, &kind, &id, None, q.as_deref(), req).await
}

/// `media` and `request` take a variant here; every other kind takes its key (`images.md` rule 5).
#[utoipa::path(get, path = "/api/images/{kind}/{id}/{variant}", responses((status = 200)))]
pub async fn with_variant(
    State(st): State<AppState>,
    Path((kind, id, third)): Path<(String, String, String)>,
    RawQuery(q): RawQuery,
    req: Request,
) -> Result<Response, AppError> {
    if is_variant_kind(&kind) {
        keyless(&st, &Caller::of(&req), &kind, &id, Some(&third)).await?;
        return serve(&st, &kind, &id, Some(&third), q.as_deref(), req).await;
    }
    keyed(&st, &kind, &id, None, &third, q.as_deref(), req).await
}

#[utoipa::path(get, path = "/api/images/{kind}/{id}/{variant}/{key}", responses((status = 200)))]
pub async fn with_key(
    State(st): State<AppState>,
    Path((kind, id, variant, key)): Path<(String, String, String, String)>,
    RawQuery(q): RawQuery,
    req: Request,
) -> Result<Response, AppError> {
    if !is_variant_kind(&kind) {
        return Err(not_found());
    }
    keyed(&st, &kind, &id, Some(&variant), &key, q.as_deref(), req).await
}

fn is_variant_kind(kind: &str) -> bool {
    matches!(kind, "media" | "request")
}

/// Who asked, read before any await (a `Request` is not `Sync`).
struct Caller {
    anonymous: bool,
    agent: Option<String>,
}

impl Caller {
    fn of(req: &Request) -> Self {
        Self {
            anonymous: !crate::http::auth::carries_credentials(req),
            agent: req
                .headers()
                .get(USER_AGENT)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned),
        }
    }
}

/// Whether a keyless URL is served: during the grace only. An anonymous hit is counted (D8, D9).
async fn admit_keyless(st: &AppState, who: &Caller, what: &str) -> bool {
    let allowed = st.image_keys.ring().await.keyless_allowed();
    if who.anonymous {
        st.image_keys.count_keyless(allowed, who.agent.as_deref());
    }
    tracing::debug!(target: "fliks::images::keyless", what, served = allowed, agent = ?who.agent);
    allowed
}

/// A path that names no image on this server is a 404 and never a counted keyless hit.
async fn keyless(
    st: &AppState,
    who: &Caller,
    kind: &str,
    id: &str,
    variant: Option<&str>,
) -> Result<(), AppError> {
    if kind == "livetv" || paths::disk_path(data_dir(), kind, id, variant, "full").is_none() {
        return Err(not_found());
    }
    if admit_keyless(st, who, &format!("{kind}/{id}")).await {
        Ok(())
    } else {
        Err(not_found())
    }
}

/// The image of `<kind>/<id>` when `key` signs that entity, else 404.
async fn keyed(
    st: &AppState,
    kind: &str,
    id: &str,
    variant: Option<&str>,
    key: &str,
    query: Option<&str>,
    req: Request,
) -> Result<Response, AppError> {
    if !st
        .image_keys
        .ring()
        .await
        .verify(&format!("{kind}/{id}"), key)
    {
        return Err(not_found());
    }
    serve(st, kind, id, variant, query, req).await
}

/// Provider artwork the store has not stored (`images.md` section E).
#[utoipa::path(get, path = "/api/images/remote", responses((status = 200)))]
pub async fn proxied(
    State(st): State<AppState>,
    RawQuery(q): RawQuery,
    req: Request,
) -> Result<Response, AppError> {
    if !admit_keyless(&st, &Caller::of(&req), "remote").await {
        return Err(not_found());
    }
    let q = q.unwrap_or_default();
    let mut urls = url::form_urlencoded::parse(q.as_bytes())
        .filter(|(k, _)| k == "url")
        .map(|(_, v)| v);
    let (Some(u), None) = (urls.next(), urls.next()) else {
        return Err(not_found());
    };
    remote(&st, &u, &q).await
}

/// The keyed form: the key signs the base64url of the provider URL.
#[utoipa::path(get, path = "/api/images/remote/{key}/{url}", responses((status = 200)))]
pub async fn proxied_keyed(
    State(st): State<AppState>,
    Path((key, encoded)): Path<(String, String)>,
    RawQuery(q): RawQuery,
) -> Result<Response, AppError> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let u = URL_SAFE_NO_PAD
        .decode(encoded)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(not_found)?;
    if !st
        .image_keys
        .ring()
        .await
        .verify(&format!("remote/{u}"), &key)
    {
        return Err(not_found());
    }
    remote(&st, &u, &q.unwrap_or_default()).await
}

async fn remote(st: &AppState, url: &str, query: &str) -> Result<Response, AppError> {
    let size = match size_of(Some(query)) {
        "thumb" => Size::Thumb,
        "medium" => Size::Medium,
        _ => Size::Full,
    };
    let art = st.images.remote(url, size).await.ok_or_else(not_found)?;
    let headers = [
        (CONTENT_TYPE, art.mime),
        (CACHE_CONTROL, "public, max-age=604800"),
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok((headers, art.bytes.clone()).into_response())
}

/// `thumb` / `medium` / `large` only when `size` appears exactly once; anything else is `full`.
fn size_of(query: Option<&str>) -> &'static str {
    let mut sizes = query
        .unwrap_or_default()
        .split('&')
        .filter_map(|kv| kv.strip_prefix("size="));
    match (sizes.next(), sizes.next()) {
        (Some("thumb"), None) => "thumb",
        (Some("medium"), None) => "medium",
        (Some("large"), None) => "large",
        _ => "full",
    }
}

/// A fallback is revalidated so the sized file replaces it once made; a `?v=<hash>` URL names fixed bytes.
fn cache_control(fallback: bool, query: Option<&str>) -> HeaderValue {
    let versioned = query
        .unwrap_or_default()
        .split('&')
        .any(|kv| kv.strip_prefix("v=").is_some_and(|v| !v.is_empty()));
    HeaderValue::from_static(match (fallback, versioned) {
        (true, _) => "no-cache",
        (false, true) => "public, max-age=31536000, immutable",
        (false, false) => "public, max-age=86400",
    })
}

/// The stored image at `size`, else the full one.
pub async fn read(t: &Target, size: Size) -> Option<Vec<u8>> {
    for s in [size, Size::Full] {
        if let Ok(b) = tokio::fs::read(t.file(data_dir(), s)).await {
            return Some(b);
        }
    }
    None
}

async fn serve(
    st: &AppState,
    kind: &str,
    id: &str,
    variant: Option<&str>,
    query: Option<&str>,
    req: Request,
) -> Result<Response, AppError> {
    let mut size = size_of(query);
    // `large` is `full` for anything but a wider backdrop.
    if size == "large" {
        size = match Target::backdrop(kind, id, variant) {
            Some(t) if st.images.large(&t).await != Some(false) => "large",
            _ => "full",
        };
    }
    let mut served = size;
    let mut path = paths::disk_path(data_dir(), kind, id, variant, size)
        .filter(|_| kind != "livetv")
        .ok_or_else(not_found)?;
    if size != "full" && tokio::fs::metadata(&path).await.is_err() {
        served = "full";
        path = paths::disk_path(data_dir(), kind, id, variant, "full").ok_or_else(not_found)?;
    }
    let meta = match tokio::fs::metadata(&path).await {
        Ok(m) if m.is_file() => m,
        Ok(_) => return Err(not_found()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(not_found()),
        Err(e) => {
            tracing::error!(error = %e, "image read");
            return Err(AppError::plain(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error",
            ));
        }
    };
    // Weak ETag from the mtime in seconds.
    let secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let etag = weak_etag(meta.len(), secs);
    let hit = req
        .headers()
        .get(IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| matches_etag(v, &etag));
    let mut res = if hit {
        let mut r = Response::new(Body::empty());
        *r.status_mut() = StatusCode::NOT_MODIFIED;
        if let Ok(t) = meta.modified() {
            r.headers_mut().insert(
                LAST_MODIFIED,
                HeaderValue::from_str(&httpdate::fmt_http_date(t as SystemTime)).expect("ascii"),
            );
        }
        r
    } else {
        let r = ServeFile::new(path).oneshot(req).await.expect("infallible");
        r.map(Body::new).into_response()
    };
    let h = res.headers_mut();
    h.insert(CACHE_CONTROL, cache_control(served != size, query));
    if served != size {
        h.insert("x-image-size-served", HeaderValue::from_static("full"));
    }
    if matches!(
        res.status(),
        StatusCode::OK | StatusCode::PARTIAL_CONTENT | StatusCode::NOT_MODIFIED
    ) {
        res.headers_mut()
            .insert(ETAG, HeaderValue::from_str(&etag).expect("ascii"));
    }
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_parsing() {
        assert_eq!(size_of(Some("size=thumb")), "thumb");
        assert_eq!(size_of(Some("v=1&size=medium")), "medium");
        assert_eq!(size_of(Some("size=thumb&size=medium")), "full");
        assert_eq!(size_of(Some("size[]=thumb")), "full");
        assert_eq!(size_of(Some("size=large")), "large");
        assert_eq!(size_of(Some("size=huge")), "full");
        assert_eq!(size_of(Some("size=")), "full");
        assert_eq!(size_of(None), "full");
    }

    #[test]
    fn cache_control_by_version_and_fallback() {
        let cc = |f, q| cache_control(f, q).to_str().unwrap().to_owned();
        assert_eq!(
            cc(false, Some("v=ab12&size=thumb")),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(cc(true, Some("v=ab12&size=thumb")), "no-cache");
        assert_eq!(cc(false, Some("v=&size=thumb")), "public, max-age=86400");
        assert_eq!(cc(false, None), "public, max-age=86400");
    }
}
