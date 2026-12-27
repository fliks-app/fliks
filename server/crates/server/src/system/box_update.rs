//! The Fliks Box update relay (`docs/spec/system.md` rules 11a-11f). Nothing here is trusted by a box:
//! it checks the signature of what it gets.
use super::update::{self, Fresh};
use crate::{
    http::{AppError, auth::Authed},
    state::AppState,
    sync::MutexExt,
    vetted,
};
use axum::{
    body::Body,
    extract::{Path, Query, Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use reqwest::Url;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Read, Seek},
    path::{Path as FsPath, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::io::AsyncWriteExt;
use tower::ServiceExt;
use tower_http::services::ServeFile;

/// Burnt into every box (`fliks-os`), never taken from a request.
const UPSTREAM: &str = "https://fliksos-ota-manifest.fliks.media";
const FAILED: Duration = Duration::from_secs(5 * 60);
/// A manifest is a few hundred bytes; the box reads no more.
const SMALL: u64 = 64 << 10;
const BUNDLE_MAX: u64 = 1 << 30;
/// Left free on the disk beside a download.
const SPARE: u64 = 256 << 20;
const HOPS: usize = 5;
/// The box gives up on an answer after 20 s; the download goes on without it.
const PATIENCE: Duration = Duration::from_secs(15);
/// Bundle requests waiting on a download at once.
const QUEUE: usize = 4;

#[derive(Clone)]
struct Published {
    manifest: Vec<u8>,
    sig: Vec<u8>,
    version: String,
    url: String,
    size: u64,
    /// Set for a bundle the admin dropped.
    file: Option<PathBuf>,
}

impl Published {
    fn read(manifest: Vec<u8>, sig: Vec<u8>, model: &str) -> Option<Self> {
        let values: HashMap<&str, &str> = std::str::from_utf8(&manifest)
            .ok()?
            .lines()
            .filter_map(|l| l.split_once('='))
            .collect();
        if values.get("model") != Some(&model) {
            return None;
        }
        let version = values.get("version")?.to_string();
        let url = values.get("url")?.to_string();
        let size = values
            .get("size")?
            .parse()
            .ok()
            .filter(|s| *s <= BUNDLE_MAX)?;
        Some(Self {
            manifest,
            sig,
            version,
            url,
            size,
            file: None,
        })
    }
}

#[derive(Default)]
struct Slot {
    published: Fresh<Option<Published>>,
    asking: tokio::sync::Mutex<()>,
    bundle_failed: Fresh<()>,
}

pub struct Relay {
    upstream: String,
    /// Lets the upstream's own origin be a private http address: tests only.
    internal: bool,
    /// The drop folder and the download folder; `None` is under the data and cache directories.
    dirs: Option<(PathBuf, PathBuf)>,
    slots: Mutex<HashMap<(String, String), Arc<Slot>>>,
    downloading: tokio::sync::Mutex<()>,
    queued: Arc<tokio::sync::Semaphore>,
    patience: Duration,
}

impl Default for Relay {
    fn default() -> Self {
        Self {
            upstream: UPSTREAM.into(),
            internal: false,
            dirs: None,
            slots: Mutex::default(),
            downloading: Default::default(),
            queued: Arc::new(tokio::sync::Semaphore::new(QUEUE)),
            patience: PATIENCE,
        }
    }
}

/// Both names end up in a path and an address.
fn names(model: &str, channel: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    (1..=32).contains(&model.len())
        && model.bytes().all(plain)
        && !model.starts_with('-')
        && matches!(channel, "stable" | "beta")
}

/// Name and size of the next member, the reader left at its bytes.
fn member(tar: &mut std::fs::File) -> Option<(String, u64)> {
    let mut head = [0; 512];
    tar.read_exact(&mut head).ok()?;
    let text = |r: std::ops::Range<usize>| {
        let field = head[r].split(|b| *b == 0).next().unwrap_or_default();
        std::str::from_utf8(field).unwrap_or_default().trim()
    };
    let size = u64::from_str_radix(text(124..136), 8)
        .ok()
        .filter(|s| *s <= BUNDLE_MAX)?;
    Some((text(0..100).to_owned(), size))
}

/// From the end of a member's bytes to the next header.
fn pad(tar: &mut std::fs::File, size: u64) -> Option<()> {
    tar.seek_relative((size.next_multiple_of(512) - size) as i64)
        .ok()
}

/// `manifest` and `manifest.sig` of a bundle: the first members of the tar `make-update.sh` writes.
fn members(path: &FsPath) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut tar = std::fs::File::open(path).ok()?;
    let (mut manifest, mut sig) = (None, None);
    for _ in 0..2 {
        let (name, size) = member(&mut tar).filter(|(_, size)| *size <= SMALL)?;
        let mut body = vec![0; size as usize];
        tar.read_exact(&mut body).ok()?;
        pad(&mut tar, size)?;
        match name.as_str() {
            "manifest" => manifest = Some(body),
            "manifest.sig" => sig = Some(body),
            _ => return None,
        }
    }
    Some((manifest?, sig?))
}

/// Every `<sha256>  <name>` line of the manifest matches a member of the bundle.
fn intact(path: &FsPath, manifest: &[u8]) -> bool {
    let text = String::from_utf8_lossy(manifest);
    let mut wanted: HashMap<&str, &str> = text
        .lines()
        .filter_map(|l| l.split_once("  "))
        .filter(|(sum, _)| sum.len() == 64)
        .map(|(sum, name)| (name, sum))
        .collect();
    if wanted.is_empty() {
        return false;
    }
    let mut check = || -> Option<()> {
        let mut tar = std::fs::File::open(path).ok()?;
        let mut buffer = vec![0; 64 << 10];
        while !wanted.is_empty() {
            let (name, size) = member(&mut tar)?;
            let sum = wanted.remove(name.as_str());
            let (mut hash, mut left) = (Sha256::new(), size);
            while left > 0 {
                let n = left.min(buffer.len() as u64) as usize;
                tar.read_exact(&mut buffer[..n]).ok()?;
                hash.update(&buffer[..n]);
                left -= n as u64;
            }
            let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
            if sum.is_some_and(|s| s != hex) {
                return None;
            }
            pad(&mut tar, size)?;
        }
        Some(())
    };
    check().is_some()
}

/// The bytes are all there and carry this manifest.
fn holds(path: &FsPath, p: &Published) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() == p.size)
        && members(path).is_some_and(|(m, _)| m == p.manifest)
}

/// The newest complete bundle of the drop folder for this model.
fn dropped(dir: &FsPath, model: &str) -> Option<Published> {
    let mut best: Option<Published> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        // A FIFO would block the read.
        if path.extension().is_none_or(|e| e != "tar") || !path.is_file() {
            continue;
        }
        let Some(mut p) = members(&path).and_then(|(m, s)| Published::read(m, s, model)) else {
            continue;
        };
        if holds(&path, &p)
            && best
                .as_ref()
                .is_none_or(|b| update::is_newer(&p.version, &b.version))
        {
            p.file = Some(path);
            best = Some(p);
        }
    }
    best
}

impl Relay {
    fn dirs(&self) -> (PathBuf, PathBuf) {
        self.dirs.clone().unwrap_or_else(|| {
            (
                crate::paths::data_dir().join("box-update"),
                crate::paths::cache_dir().join("box-update"),
            )
        })
    }

    fn slot(&self, model: &str, channel: &str) -> Arc<Slot> {
        let mut slots = self.slots.lock_clean();
        // Any signed-in user can ask for any name.
        if slots.len() >= 32 {
            slots.retain(|_, s| s.published.peek().flatten().is_some());
        }
        slots
            .entry((model.into(), channel.into()))
            .or_default()
            .clone()
    }

    /// One GET, vetted: https to a public address.
    async fn get(&self, url: &Url, whole: Duration) -> Result<reqwest::Response, String> {
        let own =
            self.internal && Url::parse(&self.upstream).is_ok_and(|u| u.origin() == url.origin());
        if url.scheme() != "https" && !own {
            return Err("not https".into());
        }
        let addrs = vetted::pin(url, own, &[]).await?;
        let base = update::client_builder()
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(60))
            .timeout(whole);
        vetted::client_from(url, &addrs, base)?
            .get(url.clone())
            .send()
            .await
            .map_err(crate::outbound::error_text)
    }

    /// `manifest` or `manifest.sig`, no redirect followed.
    async fn small(&self, path: &str) -> Result<Vec<u8>, String> {
        let url = Url::parse(&format!("{}/v1/{path}", self.upstream)).map_err(|e| e.to_string())?;
        let mut res = self.get(&url, Duration::from_secs(5)).await?;
        if res.status() != StatusCode::OK {
            return Err(format!("HTTP {}", res.status().as_u16()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(crate::outbound::error_text)? {
            body.extend_from_slice(&chunk);
            if body.len() as u64 > SMALL {
                return Err("too big".into());
            }
        }
        Ok(body)
    }

    async fn upstream(&self, slot: &Slot, model: &str, channel: &str) -> Option<Published> {
        let _one = slot.asking.lock().await;
        if let Some(kept) = slot.published.get() {
            return kept;
        }
        let found = async {
            let path = format!("{model}/{channel}/manifest");
            let manifest = self.small(&path).await?;
            let sig = self.small(&format!("{path}.sig")).await?;
            // The pointer may move between the two.
            if self.small(&path).await? != manifest {
                return Err("manifest changed while read".to_owned());
            }
            Published::read(manifest, sig, model).ok_or_else(|| "unusable manifest".to_owned())
        }
        .await
        .inspect_err(|e| tracing::warn!("box update lookup for {model}/{channel}: {e}"))
        .ok();
        let ttl = if found.is_some() { update::TTL } else { FAILED };
        // A failed refresh keeps what was known.
        let found = found.or_else(|| slot.published.peek().flatten());
        slot.published.put(found.clone(), ttl);
        found
    }

    /// What this server offers: the newer of a dropped bundle and the upstream one.
    async fn published(&self, model: &str, channel: &str, online: bool) -> Option<Published> {
        if !names(model, channel) {
            return None;
        }
        let (drop, _) = self.dirs();
        let name = model.to_owned();
        let local = tokio::task::spawn_blocking(move || dropped(&drop, &name))
            .await
            .ok()?;
        let remote = match online {
            true => {
                self.upstream(&self.slot(model, channel), model, channel)
                    .await
            }
            false => None,
        };
        match (local, remote) {
            (Some(l), Some(r)) if update::is_newer(&r.version, &l.version) => Some(r),
            (l, r) => l.or(r),
        }
    }

    /// The bundle's redirects are followed (release assets have one), each hop vetted again.
    async fn download(&self, p: &Published, part: &FsPath) -> Result<(), String> {
        let text = |e: std::io::Error| e.to_string();
        let mut url = Url::parse(&p.url).map_err(|e| e.to_string())?;
        // For a slow line; the read timeout ends a stall.
        let whole = Duration::from_secs(2 * 3600);
        let mut res = self.get(&url, whole).await?;
        for _ in 0..HOPS {
            let Some(next) = vetted::next_hop(&url, res.status(), res.headers()) else {
                break;
            };
            url = next;
            res = self.get(&url, whole).await?;
        }
        if res.status() != StatusCode::OK {
            return Err(format!("HTTP {}", res.status().as_u16()));
        }
        let mut out = tokio::fs::File::create(part).await.map_err(text)?;
        let mut have = 0;
        while let Some(chunk) = res.chunk().await.map_err(crate::outbound::error_text)? {
            have += chunk.len() as u64;
            if have > p.size {
                return Err("longer than the manifest says".into());
            }
            out.write_all(&chunk).await.map_err(text)?;
        }
        out.sync_all().await.map_err(text)
    }

    fn file(&self, model: &str, channel: &str) -> PathBuf {
        self.dirs().1.join(format!("{model}-{channel}.tar"))
    }

    /// The channel's bundle on disk, downloaded first if it is not the published one.
    async fn fetch(&self, slot: &Slot, file: PathBuf, p: &Published) -> Option<PathBuf> {
        let _one = self.downloading.lock().await;
        if holds(&file, p) {
            return Some(file);
        }
        if slot.bundle_failed.get().is_some() {
            return None;
        }
        let part = file.with_extension("part");
        let done = async {
            let dir = file.parent().ok_or("no folder")?.to_string_lossy();
            tokio::fs::create_dir_all(&*dir)
                .await
                .map_err(|e| e.to_string())?;
            // A leftover of a killed run would count against the free space.
            let _ = tokio::fs::remove_file(&part).await;
            let disk = crate::libraries::path::probe(&dir).await.ok().flatten();
            if disk.is_none_or(|d| (d.avail as u64) < p.size + SPARE) {
                return Err("not enough free space".into());
            }
            self.download(p, &part).await?;
            let (path, manifest, size) = (part.clone(), p.manifest.clone(), p.size);
            let whole = tokio::task::spawn_blocking(move || {
                std::fs::metadata(&path).is_ok_and(|m| m.len() == size)
                    && members(&path).is_some_and(|(m, _)| m == manifest)
                    && intact(&path, &manifest)
            });
            if !whole.await.unwrap_or(false) {
                return Err("cut, or not this manifest's bundle".into());
            }
            tokio::fs::rename(&part, &file)
                .await
                .map_err(|e| e.to_string())
        }
        .await;
        if let Err(e) = done {
            tracing::warn!("box update download of {}: {e}", file.display());
            let _ = tokio::fs::remove_file(&part).await;
            slot.bundle_failed.put((), FAILED);
            return None;
        }
        Some(file)
    }

    /// `version` is the manifest the box holds: a resume must not mix two bundles.
    async fn bundle(
        self: Arc<Self>,
        model: String,
        channel: String,
        version: Option<String>,
        online: bool,
    ) -> Result<PathBuf, AppError> {
        let p = self
            .published(&model, &channel, online)
            .await
            .filter(|p| version.is_none_or(|v| v == p.version))
            .ok_or_else(none)?;
        if let Some(file) = p.file {
            return Ok(file);
        }
        let file = self.file(&model, &channel);
        if holds(&file, &p) {
            return Ok(file);
        }
        let busy = || {
            AppError::plain(StatusCode::SERVICE_UNAVAILABLE, "Still downloading").retry_after(60)
        };
        let permit = self
            .queued
            .clone()
            .try_acquire_owned()
            .map_err(|_| busy())?;
        let slot = self.slot(&model, &channel);
        let patience = self.patience;
        // Spawned: a box that hangs up must not cancel the download.
        let task = tokio::spawn(async move {
            let _permit = permit;
            self.fetch(&slot, file, &p).await
        });
        match tokio::time::timeout(patience, task).await {
            Ok(done) => done.ok().flatten().ok_or_else(none),
            Err(_) => Err(busy()),
        }
    }
}

fn none() -> AppError {
    AppError::not_found("No update source")
}

/// `ServeFile` answers `Range`.
async fn serve(file: &FsPath, req: Request) -> Response {
    // Never compressed, so `Range` counts the file's bytes.
    let mime = "application/octet-stream".parse().expect("mime");
    ServeFile::new_with_mime(file, &mime)
        .oneshot(req)
        .await
        .map_or_else(|e| match e {}, |r| r.map(Body::new))
}

fn bytes(body: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "application/octet-stream")], body).into_response()
}

#[utoipa::path(get, path = "/api/box/update/{model}/{channel}/manifest", params(("model" = String, Path), ("channel" = String, Path)), responses((status = 200)))]
pub async fn box_manifest(
    _: Authed,
    State(st): State<AppState>,
    Path((model, channel)): Path<(String, String)>,
) -> Result<Response, AppError> {
    let p = st
        .system
        .boxes
        .published(&model, &channel, !update::disabled())
        .await;
    Ok(bytes(p.ok_or_else(none)?.manifest))
}

#[utoipa::path(get, path = "/api/box/update/{model}/{channel}/manifest.sig", params(("model" = String, Path), ("channel" = String, Path)), responses((status = 200)))]
pub async fn box_signature(
    _: Authed,
    State(st): State<AppState>,
    Path((model, channel)): Path<(String, String)>,
) -> Result<Response, AppError> {
    let p = st
        .system
        .boxes
        .published(&model, &channel, !update::disabled())
        .await;
    Ok(bytes(p.ok_or_else(none)?.sig))
}

/// `x.y.z`, as `make-update.sh` writes it.
fn version_text(v: &str) -> bool {
    let number = |n: &str| (1..=9).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit());
    v.split('.').count() == 3 && v.split('.').all(number)
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BundleQuery {
    /// The version of the box's manifest, `x.y.z`: 404 when another one is offered.
    #[param(value_type = Option<String>)]
    version: Option<String>,
}

#[utoipa::path(get, path = "/api/box/update/{model}/{channel}/bundle", params(("model" = String, Path), ("channel" = String, Path), BundleQuery), responses((status = 200), (status = 206)))]
pub async fn box_bundle(
    _: Authed,
    State(st): State<AppState>,
    Path((model, channel)): Path<(String, String)>,
    Query(q): Query<BundleQuery>,
    req: Request,
) -> Result<Response, AppError> {
    if q.version.as_deref().is_some_and(|v| !version_text(v)) {
        return Err(AppError::bad_request("version: x.y.z"));
    }
    let relay = st.system.boxes.clone();
    let online = !update::disabled();
    let file = relay.bundle(model, channel, q.version, online).await?;
    Ok(serve(&file, req).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app, config::Config, system::Shared};
    use axum::{Router, extract::Request as Req, routing::any};
    use sqlx::PgPool;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn tar_of(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, body) in members {
            let mut head = [0; 512];
            head[..name.len()].copy_from_slice(name.as_bytes());
            head[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
            out.extend(head);
            out.extend(*body);
            out.resize(out.len().next_multiple_of(512), 0);
        }
        out
    }

    /// A manifest and its bundle; `size` is fixed width so it can be settled first.
    fn release(version: &str, url: &str) -> (String, Vec<u8>) {
        let sum: String = Sha256::digest(b"image")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let pack = |size: usize| {
            let manifest =
                format!("model=pi4\nversion={version}\nurl={url}\nsize={size:010}\n{sum}  image\n");
            let tar = tar_of(&[
                ("manifest", manifest.as_bytes()),
                ("manifest.sig", b"sig"),
                ("image", b"image"),
            ]);
            (manifest, tar)
        };
        pack(pack(0).1.len())
    }

    #[derive(Default)]
    struct Knobs {
        hits: Mutex<Vec<String>>,
        down: AtomicBool,
        slow: AtomicBool,
        /// Where `/asset` redirects, instead of `/file`.
        location: Mutex<Option<String>>,
    }

    struct Upstream {
        relay: Arc<Relay>,
        manifest: String,
        tar: Vec<u8>,
        knobs: Arc<Knobs>,
        dir: PathBuf,
    }

    impl Drop for Upstream {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Upstream {
        fn hits(&self, path: &str) -> usize {
            let hits = self.knobs.hits.lock_clean();
            hits.iter().filter(|h| h.ends_with(path)).count()
        }
    }

    /// `/asset` redirects to the file, like a release asset; `spoil` changes what is served.
    async fn upstream(name: &str, spoil: fn(&mut Vec<u8>)) -> Upstream {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let (manifest, tar) = release("1.0.0", &format!("{base}/asset"));
        let knobs: Arc<Knobs> = Arc::default();
        let (seen, text, mut body) = (knobs.clone(), manifest.clone(), tar.clone());
        spoil(&mut body);
        let router = Router::new().fallback(any(move |req: Req| {
            let (knobs, text, body) = (seen.clone(), text.clone(), body.clone());
            async move {
                let path = req.uri().path().to_owned();
                knobs.hits.lock_clean().push(path.clone());
                if knobs.down.load(Ordering::SeqCst) {
                    return StatusCode::BAD_GATEWAY.into_response();
                }
                match path.as_str() {
                    "/v1/pi4/stable/manifest" | "/v1/pi4/beta/manifest" => text.into_response(),
                    "/v1/pi4/stable/manifest.sig" | "/v1/pi4/beta/manifest.sig" => {
                        "sig".into_response()
                    }
                    "/asset" => {
                        let to = knobs.location.lock_clean().clone();
                        let to = to.unwrap_or_else(|| "/file".into());
                        (StatusCode::FOUND, [(header::LOCATION, to)]).into_response()
                    }
                    "/file" => {
                        if knobs.slow.load(Ordering::SeqCst) {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                        }
                        body.into_response()
                    }
                    _ => StatusCode::NOT_FOUND.into_response(),
                }
            }
        }));
        tokio::spawn(async { axum::serve(l, router).await.unwrap() });
        let dir = std::env::temp_dir().join(format!("fliks-box-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("drop")).unwrap();
        let relay = Arc::new(Relay {
            upstream: base,
            internal: true,
            dirs: Some((dir.join("drop"), dir.join("cache"))),
            ..Relay::default()
        });
        Upstream {
            relay,
            manifest,
            tar,
            knobs,
            dir,
        }
    }

    async fn bundle(u: &Upstream, channel: &str) -> Result<PathBuf, AppError> {
        u.relay
            .clone()
            .bundle("pi4".into(), channel.into(), None, true)
            .await
    }

    #[tokio::test]
    async fn bad_names_ask_nobody() {
        let u = upstream("names", |_| {}).await;
        for (model, channel) in [
            ("..", "stable"),
            ("Pi4", "stable"),
            ("pi4/x", "beta"),
            ("pi4", "dev"),
            ("-a", "beta"),
            ("", "beta"),
        ] {
            let p = u.relay.published(model, channel, true).await;
            assert!(p.is_none(), "{model} {channel}");
        }
        assert_eq!(u.hits(""), 0);
    }

    #[tokio::test]
    async fn two_boxes_cost_one_download_and_two_channels_two() {
        let u = upstream("once", |_| {}).await;
        let (a, b) = tokio::join!(bundle(&u, "stable"), bundle(&u, "stable"));
        let file = a.unwrap();
        assert_eq!(file, b.unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), u.tar);
        assert_eq!(u.hits("/file"), 1);
        bundle(&u, "beta").await.unwrap();
        bundle(&u, "stable").await.unwrap();
        assert_eq!(u.hits("/file"), 2);
    }

    #[tokio::test]
    async fn a_cut_longer_or_altered_bundle_is_not_kept_and_the_failure_is() {
        for (name, spoil) in [
            ("cut", (|b| b.truncate(b.len() - 1)) as fn(&mut Vec<u8>)),
            ("long", |b| b.push(0)),
            ("altered", |b| {
                let at = b.windows(5).rposition(|w| w == b"image").unwrap();
                b[at] = b'I';
            }),
        ] {
            let u = upstream(name, spoil).await;
            let e = bundle(&u, "stable").await.unwrap_err();
            assert_eq!(e.status(), StatusCode::NOT_FOUND, "{name}");
            assert!(
                std::fs::read_dir(u.dir.join("cache"))
                    .unwrap()
                    .next()
                    .is_none()
            );
            let hits = u.hits("");
            assert!(bundle(&u, "stable").await.is_err());
            assert_eq!(u.hits(""), hits);
        }
    }

    #[tokio::test]
    async fn a_redirect_to_a_private_or_http_address_is_refused() {
        let other = upstream("elsewhere", |_| {}).await;
        for (name, to) in [
            ("private-http", format!("{}/file", other.relay.upstream)),
            (
                "private-https",
                format!("{}/file", other.relay.upstream.replace("http:", "https:")),
            ),
            ("public-http", "http://example.com/file".into()),
        ] {
            let u = upstream(name, |_| {}).await;
            *u.knobs.location.lock_clean() = Some(to);
            assert!(bundle(&u, "stable").await.is_err(), "{name}");
        }
        assert_eq!(other.hits(""), 0);
    }

    #[tokio::test]
    async fn the_opt_out_leaves_only_the_drop_folder() {
        let u = upstream("drop", |_| {}).await;
        assert!(u.relay.published("pi4", "stable", false).await.is_none());
        let (manifest, tar) = release("0.9.0", "https://example.com/x");
        std::fs::create_dir(u.dir.join("drop/folder.tar")).unwrap();
        std::fs::write(u.dir.join("drop/half.tar"), &tar[..tar.len() - 1]).unwrap();
        assert!(u.relay.published("pi4", "stable", false).await.is_none());
        std::fs::write(u.dir.join("drop/old.tar"), &tar).unwrap();
        let p = u.relay.published("pi4", "stable", false).await.unwrap();
        assert_eq!(p.manifest, manifest.into_bytes());
        assert_eq!(u.hits(""), 0);
        // Online, the newer upstream version wins.
        let p = u.relay.published("pi4", "stable", true).await.unwrap();
        assert_eq!(p.version, "1.0.0");
    }

    #[tokio::test]
    async fn a_private_upstream_is_refused_and_so_is_an_oversized_manifest() {
        let u = upstream("private", |_| {}).await;
        let relay = Relay {
            upstream: u.relay.upstream.replace("http:", "https:"),
            dirs: u.relay.dirs.clone(),
            ..Relay::default()
        };
        assert!(relay.published("pi4", "stable", true).await.is_none());
        assert_eq!(u.hits(""), 0);
        let huge = format!("model=pi4\nversion=1.0.0\nurl=u\nsize={}\n", BUNDLE_MAX + 1);
        assert!(Published::read(huge.into_bytes(), Vec::new(), "pi4").is_none());
    }

    /// The whole router over `relay`, and an admin's session, stream token and API key.
    async fn server(pool: PgPool, relay: Arc<Relay>) -> (Router, [String; 3]) {
        crate::db::migrate(&pool).await.unwrap();
        let role: i32 = sqlx::query_scalar(
            "INSERT INTO roles (name, permissions) VALUES ('r', '[]') RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let user: i32 = sqlx::query_scalar(
            r#"INSERT INTO users (username, "roleId", "isAdmin") VALUES ('a', $1, true) RETURNING id"#,
        )
        .bind(role)
        .fetch_one(&pool)
        .await
        .unwrap();
        let sid: i32 = sqlx::query_scalar(
            r#"INSERT INTO sessions ("userId", method) VALUES ($1, 'password') RETURNING id"#,
        )
        .bind(user)
        .fetch_one(&pool)
        .await
        .unwrap();
        let mut st = AppState::new(pool, Config::from_lookup(|_| None), "secret");
        st.system = Arc::new(Shared {
            boxes: relay,
            ..Shared::supervised_by(None)
        });
        let session = st.jwt.sign_access(user, "a", sid).unwrap().token;
        let stream = st.jwt.sign_stream(user, "a", sid).unwrap().token;
        let router = app::router(st, None, "/nonexistent".into(), None);
        let req = Request::post("/api/admin/api-keys")
            .header(header::AUTHORIZATION, format!("Bearer {session}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"name":"k","scopes":["media.read"],"libraryIds":[]}"#,
            ))
            .unwrap();
        let res = router.clone().oneshot(req).await.unwrap();
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let key: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let key = key["token"].as_str().unwrap().to_owned();
        (router, [session, stream, key])
    }

    async fn get(router: &Router, path: &str, token: &str, range: Option<&str>) -> Response {
        let mut req = Request::get(format!("/api/box/update/{path}"));
        if !token.is_empty() {
            req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        if let Some(range) = range {
            req = req.header(header::RANGE, range);
        }
        let req = req.body(Body::empty()).unwrap();
        router.clone().oneshot(req).await.unwrap()
    }

    async fn body(res: Response) -> Vec<u8> {
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await;
        bytes.unwrap().to_vec()
    }

    #[sqlx::test(migrations = false)]
    async fn the_routes_take_a_session_and_answer_a_range(pool: PgPool) {
        let u = upstream("routes", |_| {}).await;
        let (app, [session, stream, key]) = server(pool, u.relay.clone()).await;
        for file in ["manifest", "manifest.sig", "bundle"] {
            for token in ["", stream.as_str(), key.as_str()] {
                let res = get(&app, &format!("pi4/stable/{file}"), token, None).await;
                assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{file} {token}");
            }
        }
        assert_eq!(u.hits(""), 0);
        for path in [
            "%2e%2e/stable",
            "pi4%2Fx/stable",
            "pi4%00/stable",
            "Pi4/stable",
            "pi4/dev",
            "pi4/%2e%2e",
        ] {
            let res = get(&app, &format!("{path}/bundle"), &session, None).await;
            assert_eq!(res.status(), StatusCode::NOT_FOUND, "{path}");
        }
        let res = get(&app, "pi4/stable/manifest", &session, None).await;
        assert_eq!(body(res).await, u.manifest.as_bytes());
        for (version, status) in [
            ("0.9.0", StatusCode::NOT_FOUND),
            ("1.0", StatusCode::BAD_REQUEST),
            ("1.0.0%0A", StatusCode::BAD_REQUEST),
            ("1.0.0", StatusCode::OK),
        ] {
            let path = format!("pi4/stable/bundle?version={version}");
            let res = get(&app, &path, &session, None).await;
            assert_eq!(res.status(), status, "{version}");
        }
        let res = get(&app, "pi4/stable/bundle", &session, Some("bytes=1024-")).await;
        assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(body(res).await, u.tar[1024..]);
    }

    #[sqlx::test(migrations = false)]
    async fn a_slow_download_answers_503_and_a_failed_refresh_keeps_the_manifest(pool: PgPool) {
        let mut u = upstream("slow", |_| {}).await;
        Arc::get_mut(&mut u.relay).unwrap().patience = Duration::from_millis(50);
        u.knobs.slow.store(true, Ordering::SeqCst);
        let (app, [session, ..]) = server(pool, u.relay.clone()).await;
        let res = get(&app, "pi4/stable/bundle", &session, None).await;
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(res.headers()[header::RETRY_AFTER], "60");
        // The queue is full.
        let others = u.relay.queued.try_acquire_many(QUEUE as u32 - 1).unwrap();
        let res = get(&app, "pi4/beta/bundle", &session, None).await;
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
        drop(others);
        let ready = async {
            while get(&app, "pi4/stable/bundle", &session, None)
                .await
                .status()
                != StatusCode::OK
            {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let ready = tokio::time::timeout(Duration::from_secs(30), ready).await;
        ready.expect("the download goes on");

        let slot = u.relay.slot("pi4", "stable");
        let kept = slot.published.peek().unwrap();
        slot.published.put(kept, Duration::ZERO);
        u.knobs.down.store(true, Ordering::SeqCst);
        let hits = u.hits("");
        for _ in 0..2 {
            let res = get(&app, "pi4/stable/manifest", &session, None).await;
            assert_eq!(body(res).await, u.manifest.as_bytes());
        }
        // One try, then the delay.
        assert_eq!(u.hits(""), hits + 1);
    }
}
