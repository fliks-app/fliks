//! `GET /api/comics/:itemId/pages` and `/pages/:index` (`docs/spec/comics.md`, pages rules).
use super::{
    archive::{self, Error},
    cache::{self, Entry, Key},
};
use crate::sync::MutexExt;
use crate::{
    access::share::{OrShare, Viewer},
    http::{
        AppError,
        auth::{Authed, FileBoundAuthed},
        validate::PathParams,
    },
    state::AppState,
    stream::resolve_file,
};
use axum::{
    Json, Router,
    extract::Query,
    http::{
        HeaderMap, HeaderName, HeaderValue, StatusCode,
        header::{
            CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ETAG, IF_NONE_MATCH,
            X_CONTENT_TYPE_OPTIONS,
        },
    },
    response::{IntoResponse, Response},
    routing::get,
};
use fliks_domain::acl::{Action, Subject};
use image::{DynamicImage, ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};
use tokio::sync::{OwnedMutexGuard, Semaphore};

/// Pages decoded at once: a job peaks near 340 MB (page bytes, decoder allocation, RGB copy).
const PAGE_JOBS: usize = 3;
const MAX_PIXELS: u64 = 25_000_000;
const MAX_ALLOC: u64 = MAX_PIXELS * 8;
pub(crate) const MAX_WIDTH: u32 = 4096;
const JPEG_QUALITY: u8 = 82;
/// Revalidated on every use: a page is cheap to confirm and the ACL can change.
const NO_CACHE: &str = "private, no-cache";
const IMAGE_CSP: &str = "default-src 'none'; sandbox";
const CORP: HeaderName = HeaderName::from_static("cross-origin-resource-policy");

static JOBS: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(PAGE_JOBS)));
/// Archive work of the ingest has its own slot, so a library scan cannot starve the readers.
static INGEST_JOB: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(1)));

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/comics/{itemId}/pages", get(pages))
        .route("/api/comics/{itemId}/pages/{index}", get(page))
}

fn item_missing(item: i32) -> AppError {
    AppError::not_found(format!("Item #{item} not found"))
}

fn unprocessable(msg: &str) -> AppError {
    AppError::plain(StatusCode::UNPROCESSABLE_ENTITY, msg)
}

fn failure(e: Error, item: i32) -> AppError {
    match e {
        Error::Missing => item_missing(item),
        Error::TooLarge => AppError::payload_too_large("Archive too large"),
        Error::Unsupported(_) => unprocessable("Archive is not readable"),
        Error::Corrupt => unprocessable("Archive cannot be read"),
        Error::NoPages => unprocessable("Issue has no pages"),
    }
}

struct Source {
    path: PathBuf,
    key: Key,
}

impl Source {
    /// Changes with the file's bytes: the file row, its size and mtime.
    fn tag(&self) -> String {
        self.key.tag()
    }
}

/// The ACL comes first, so a hidden issue reads like a missing one.
async fn source(
    st: &AppState,
    viewer: &Viewer,
    bound_file: Option<u32>,
    item: i32,
) -> Result<Source, AppError> {
    viewer.check_item(&st.db, item).await?;
    let row: Option<(i32, String)> = sqlx::query_as(
        r#"SELECT mf.id, mf."relativePath" FROM items i
           JOIN editions e ON e.id = i."editionId" AND (e.family = 'image'
             OR (e.family = 'text' AND lower(e.format) = 'cbz'))
           JOIN media_files mf ON mf.id = comic_part(i.id, $2)
           WHERE i.id = $1"#,
    )
    .bind(item)
    // A share has no saved version: the latest one is read.
    .bind(viewer.user().map(|a| a.user.id))
    .fetch_optional(&st.db)
    .await?;
    let (file, rel) = row.ok_or_else(|| item_missing(item))?;
    if rel.to_ascii_lowercase().ends_with(".pdf") {
        return Err(AppError::not_found(format!("Issue #{item} is a PDF")));
    }
    // A token bound to a file reads the pages of that file only.
    if bound_file.is_some_and(|b| i64::from(b) != i64::from(file)) {
        return Err(item_missing(item));
    }
    let f = resolve_file(st, None, i64::from(file)).await.map_err(|e| {
        if e.status() == StatusCode::NOT_FOUND {
            item_missing(item)
        } else {
            e
        }
    })?;
    let key = Key::of(file, &f).await;
    Ok(Source {
        path: f.absolute,
        key,
    })
}

fn not_modified(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim() == etag || t.trim() == "*"))
}

/// The 304 answer when the caller already holds `etag`.
fn cached(headers: &HeaderMap, etag: &str) -> Option<Response> {
    not_modified(headers, etag).then(|| {
        (
            StatusCode::NOT_MODIFIED,
            [
                (ETAG, etag.to_owned()),
                (CACHE_CONTROL, NO_CACHE.to_owned()),
            ],
        )
            .into_response()
    })
}

#[utoipa::path(get, path = "/api/comics/{itemId}/pages", responses((status = 200)))]
pub async fn pages(
    axum::extract::State(st): axum::extract::State<AppState>,
    a: OrShare<FileBoundAuthed>,
    headers: HeaderMap,
    p: Result<PathParams<i32>, AppError>,
) -> Result<Response, AppError> {
    require_read(&a.viewer)?;
    let PathParams(item) = p?;
    let src = source(&st, &a.viewer, a.bound_file, item).await?;
    let etag = format!("\"p-{}\"", src.tag());
    if let Some(r) = cached(&headers, &etag) {
        return Ok(r);
    }
    let key = src.key;
    let entry = match cache::list(key) {
        Some(e) => e,
        None => {
            let path = src.path.clone();
            let turn = turn(&st, &a.viewer).await;
            run(
                move || {
                    let _turn = turn;
                    fill(&path, key)
                },
                item,
            )
            .await?
        }
    };
    let list = &entry.pages;
    let body = json!({"pages": list.iter().map(|p| json!({"width": p.width, "height": p.height})).collect::<Vec<_>>()});
    Ok((
        [(ETAG, etag), (CACHE_CONTROL, NO_CACHE.to_owned())],
        Json(body),
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct PageQuery {
    width: Option<u32>,
}

/// One pass over the archive: the list is cached and, for a solid archive, so are the pages when
/// they fit. One fill per archive at a time, the others wait for it.
fn fill(path: &Path, key: Key) -> Result<Arc<Entry>, Failed> {
    let flight = cache::flight(key);
    let _one = flight.lock_clean();
    if let Some(e) = cache::list(key) {
        return Ok(e);
    }
    let listing = archive::list(path)?;
    let entry = Arc::new(Entry {
        pages: listing.pages,
        ordinals: listing.ordinals,
    });
    cache::put_list(key, entry.clone());
    if let Some(s) = listing.solid {
        cache::put_solid(key, Arc::new(s));
    }
    Ok(entry)
}

/// A solid archive is decoded once and kept (`cache.rs`), or, over the cache cap, read in one pass
/// per page; an EPUB reads its entry by position; the others read the one entry.
fn read_page(path: &Path, key: Key, index: usize) -> Result<Vec<u8>, Failed> {
    let missing = || Failed::App(AppError::not_found("Page not found"));
    if let Some(s) = cache::solid(key) {
        return s.get(index).cloned().ok_or_else(missing);
    }
    if archive::by_position(path)? {
        let entry = match cache::list(key) {
            Some(e) => e,
            None => fill(path, key)?,
        };
        if let Some(s) = cache::solid(key) {
            return s.get(index).cloned().ok_or_else(missing);
        }
        let at = entry
            .ordinals
            .as_ref()
            .and_then(|o| o.get(index))
            .ok_or_else(missing)?;
        return archive::page_at(path, *at).map_err(Failed::from);
    }
    archive::page(path, index).map_err(|e| match e {
        Error::Missing => missing(),
        e => Failed::Archive(e),
    })
}

#[utoipa::path(get, path = "/api/comics/{itemId}/pages/{index}", responses((status = 200)))]
pub async fn page(
    axum::extract::State(st): axum::extract::State<AppState>,
    a: OrShare<FileBoundAuthed>,
    headers: HeaderMap,
    p: Result<PathParams<(i32, i64)>, AppError>,
    Query(q): Query<PageQuery>,
) -> Result<Response, AppError> {
    require_read(&a.viewer)?;
    let PathParams((item, index)) = p?;
    viewer_page(&st, &a.viewer, a.bound_file, &headers, item, index, q.width).await
}

/// A share's owner is checked for this right when the share is loaded.
fn require_read(viewer: &Viewer) -> Result<(), AppError> {
    match viewer.user() {
        Some(u) => u.require(Action::Read, Subject::Media),
        None => Ok(()),
    }
}

/// Moved into the job, so a dropped request does not give up the share's turn early.
pub(crate) async fn turn(st: &AppState, viewer: &Viewer) -> Option<OwnedMutexGuard<()>> {
    match viewer.share() {
        Some(s) => Some(st.rooms.page_job(s.share.id).await),
        None => None,
    }
}

/// The page route's answer for an account: the OPDS-PSE route calls it.
pub(crate) async fn serve_page(
    st: &AppState,
    auth: &Authed,
    bound_file: Option<u32>,
    headers: &HeaderMap,
    item: i32,
    index: i64,
    width: Option<u32>,
) -> Result<Response, AppError> {
    let viewer = Viewer::User(Box::new(auth.clone()));
    viewer_page(st, &viewer, bound_file, headers, item, index, width).await
}

async fn viewer_page(
    st: &AppState,
    viewer: &Viewer,
    bound_file: Option<u32>,
    headers: &HeaderMap,
    item: i32,
    index: i64,
    width: Option<u32>,
) -> Result<Response, AppError> {
    if width.is_some_and(|w| w == 0 || w > MAX_WIDTH) {
        return Err(AppError::bad_request(format!(
            "width must be 1 to {MAX_WIDTH}"
        )));
    }
    // Widths snap up to the next 256 px step, so the client's steps share one answer.
    let width = width.map(|w| w.div_ceil(256) * 256);
    let index = usize::try_from(index).map_err(|_| AppError::not_found("Page not found"))?;
    let src = source(st, viewer, bound_file, item).await?;
    let etag = format!("\"{}-{index}-{}\"", src.tag(), width.unwrap_or(0));
    if let Some(r) = cached(headers, &etag) {
        return Ok(r);
    }
    let key = src.key;
    let turn = turn(st, viewer).await;
    let (content_type, body) = run(
        move || {
            let _turn = turn;
            let bytes = read_page(&src.path, key, index)?;
            render(&bytes, width).map_err(|m| Failed::App(unprocessable(m)))
        },
        item,
    )
    .await?;
    Ok((
        [
            (CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (
                ETAG,
                HeaderValue::from_str(&etag).map_err(|e| AppError::internal(e.to_string()))?,
            ),
            (CACHE_CONTROL, HeaderValue::from_static(NO_CACHE)),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
            (CONTENT_SECURITY_POLICY, HeaderValue::from_static(IMAGE_CSP)),
            (CORP, HeaderValue::from_static("cross-origin")),
        ],
        body,
    )
        .into_response())
}

/// `work` on the blocking pool, holding one of the `PAGE_JOBS` slots until it returns.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    run_in(&JOBS, work).await
}

/// `blocking` on the ingest's own single slot.
pub(crate) async fn blocking_ingest<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    run_in(&INGEST_JOB, work).await
}

pub(crate) async fn run_in<T: Send + 'static>(
    slots: &Arc<Semaphore>,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let slot = slots.clone().acquire_owned().await.ok()?;
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        work()
    })
    .await
    .ok()
}

async fn run<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failed> + Send + 'static,
    item: i32,
) -> Result<T, AppError> {
    blocking(work)
        .await
        .ok_or_else(|| AppError::internal("page job failed"))?
        .map_err(|f| f.into_error(item))
}

pub enum Failed {
    Archive(Error),
    App(AppError),
}

impl From<Error> for Failed {
    fn from(e: Error) -> Self {
        Self::Archive(e)
    }
}

impl From<AppError> for Failed {
    fn from(e: AppError) -> Self {
        Self::App(e)
    }
}

impl Failed {
    fn into_error(self, item: i32) -> AppError {
        match self {
            Self::Archive(e) => failure(e, item),
            Self::App(e) => e,
        }
    }
}

fn reader(bytes: &[u8]) -> Option<ImageReader<Cursor<&[u8]>>> {
    let (w, h) = archive::dimensions(bytes);
    if w == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    let mut r = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    limits.max_image_width = Some(w);
    limits.max_image_height = Some(h);
    r.limits(limits);
    Some(r)
}

fn jpeg(img: &DynamicImage) -> Result<Vec<u8>, &'static str> {
    let rgb = img.to_rgb8();
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&rgb)
        .map_err(|_| "Page cannot be encoded")?;
    Ok(out)
}

/// The page as served: the original bytes of a jpeg, png, webp or gif when `width` is absent
/// (the sniffed type, never the entry's name), else a JPEG at `width` at most.
fn render(bytes: &[u8], width: Option<u32>) -> Result<(&'static str, Vec<u8>), &'static str> {
    let bad = "Page is not a readable image";
    let r = reader(bytes).ok_or(bad)?;
    let kind = match r.format() {
        Some(ImageFormat::Jpeg) => Some("image/jpeg"),
        Some(ImageFormat::Png) => Some("image/png"),
        Some(ImageFormat::WebP) => Some("image/webp"),
        Some(ImageFormat::Gif) => Some("image/gif"),
        _ => None,
    };
    let Some(width) = width else {
        return match kind {
            Some(k) => Ok((k, bytes.to_vec())),
            None => jpeg(&r.decode().map_err(|_| bad)?).map(|b| ("image/jpeg", b)),
        };
    };
    if kind == Some("image/jpeg") && archive::dimensions(bytes).0 <= width {
        return Ok(("image/jpeg", bytes.to_vec()));
    }
    let img = r.decode().map_err(|_| bad)?;
    let img = if img.width() > width {
        let h = (u64::from(img.height()) * u64::from(width) + u64::from(img.width()) / 2)
            / u64::from(img.width());
        img.thumbnail_exact(width, h.max(1) as u32)
    } else {
        img
    };
    jpeg(&img).map(|b| ("image/jpeg", b))
}

/// A JPEG cover of at most `width` from a page's bytes.
fn cover(bytes: &[u8], width: u32) -> Option<Vec<u8>> {
    render(bytes, Some(width)).ok().map(|r| r.1)
}

const COVER_WIDTH: u32 = 1000;

/// The poster a first page gives, as a JPEG; blocking.
pub(crate) fn poster_of(page: &[u8]) -> Option<Vec<u8>> {
    cover(page, COVER_WIDTH)
}

/// The poster an archive gives: its first page as a JPEG; blocking.
pub(crate) fn first_page_cover(path: &std::path::Path) -> Option<Vec<u8>> {
    poster_of(&super::archive::page(path, 0).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = vec![];
        image::RgbImage::new(w, h)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn a_page_is_downscaled_to_the_width_never_upscaled() {
        let (ct, body) = render(&png(600, 900), Some(256)).unwrap();
        let img = image::load_from_memory(&body).unwrap();
        assert_eq!((ct, img.width(), img.height()), ("image/jpeg", 256, 384));
        let (_, body) = render(&png(100, 50), Some(256)).unwrap();
        assert_eq!(image::load_from_memory(&body).unwrap().width(), 100);
    }

    #[test]
    fn a_jpeg_within_the_width_is_served_as_is() {
        let mut jpg = vec![];
        image::RgbImage::new(100, 50)
            .write_to(&mut Cursor::new(&mut jpg), ImageFormat::Jpeg)
            .unwrap();
        assert_eq!(render(&jpg, Some(256)).unwrap().1, jpg);
        assert_ne!(render(&jpg, Some(64)).unwrap().1, jpg);
    }

    #[test]
    fn a_page_that_is_no_image_is_refused() {
        assert!(render(b"<html></html>", None).is_err());
        assert!(render(&png(8, 8)[..20], None).is_err());
    }
}
