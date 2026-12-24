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
    extract::{Path, Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use reqwest::Url;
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
const UPSTREAM: &str = "https://os.fliks.media";
const FAILED: Duration = Duration::from_secs(5 * 60);
/// A manifest is a few hundred bytes; the box reads no more.
const SMALL: u64 = 64 << 10;
const BUNDLE_MAX: u64 = 1 << 30;
/// Left free on the disk beside a download.
const SPARE: u64 = 256 << 20;
const HOPS: usize = 5;
/// The box gives up on an answer after 20 s; the download goes on without it.
const PATIENCE: Duration = Duration::from_secs(15);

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
    /// Lets the upstream be a private http address: tests only.
    internal: bool,
    /// The drop folder and the download folder; `None` is under the data and cache directories.
    dirs: Option<(PathBuf, PathBuf)>,
    slots: Mutex<HashMap<(String, String), Arc<Slot>>>,
    downloading: tokio::sync::Mutex<()>,
}

impl Default for Relay {
    fn default() -> Self {
        Self {
            upstream: UPSTREAM.into(),
            internal: false,
            dirs: None,
            slots: Mutex::default(),
            downloading: Default::default(),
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

/// `manifest` and `manifest.sig` of a bundle: the first members of the tar `make-update.sh` writes.
fn members(path: &FsPath) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut tar = std::fs::File::open(path).ok()?;
    let (mut manifest, mut sig) = (None, None);
    for _ in 0..2 {
        let mut head = [0; 512];
        tar.read_exact(&mut head).ok()?;
        let text = |r: std::ops::Range<usize>| {
            let field = head[r].split(|b| *b == 0).next().unwrap_or_default();
            std::str::from_utf8(field).unwrap_or_default().trim()
        };
        let size = u64::from_str_radix(text(124..136), 8)
            .ok()
            .filter(|s| *s <= SMALL)?;
        let mut body = vec![0; size as usize];
        tar.read_exact(&mut body).ok()?;
        tar.seek_relative((size.next_multiple_of(512) - size) as i64)
            .ok()?;
        match text(0..100) {
            "manifest" => manifest = Some(body),
            "manifest.sig" => sig = Some(body),
            _ => return None,
        }
    }
    Some((manifest?, sig?))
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
        if path.extension().is_none_or(|e| e != "tar") {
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
            slots.clear();
        }
        slots
            .entry((model.into(), channel.into()))
            .or_default()
            .clone()
    }

    /// One GET of the upstream, vetted: a public https address, unless `internal`.
    async fn get(&self, url: &Url, whole: Duration) -> Result<reqwest::Response, String> {
        if url.scheme() != "https" && !self.internal {
            return Err("not https".into());
        }
        let addrs = vetted::pin(url, self.internal, &[]).await?;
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
            let manifest = self.small(&format!("{model}/{channel}/manifest")).await?;
            let sig = self
                .small(&format!("{model}/{channel}/manifest.sig"))
                .await?;
            Published::read(manifest, sig, model).ok_or_else(|| "unusable manifest".to_owned())
        }
        .await
        .inspect_err(|e| tracing::warn!("box update lookup for {model}/{channel}: {e}"))
        .ok();
        let ttl = if found.is_some() { update::TTL } else { FAILED };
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
        // Under the 15 minutes a box gives one step.
        let whole = Duration::from_secs(14 * 60);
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

    /// The model's bundle on disk, downloaded first if it is not the published one.
    async fn fetch(&self, slot: &Slot, model: &str, p: &Published) -> Option<PathBuf> {
        let (_, dir) = self.dirs();
        let file = dir.join(format!("{model}.tar"));
        let _one = self.downloading.lock().await;
        if holds(&file, p) {
            return Some(file);
        }
        if slot.bundle_failed.get().is_some() {
            return None;
        }
        let part = dir.join(format!("{model}.part"));
        let done = async {
            tokio::fs::create_dir_all(&dir)
                .await
                .map_err(|e| e.to_string())?;
            let disk = crate::libraries::disk(&dir.to_string_lossy()).await;
            if !disk.accessible || (disk.free_space as u64) < p.size + SPARE {
                return Err("not enough free space".into());
            }
            self.download(p, &part).await?;
            if !holds(&part, p) {
                return Err("cut, or not this manifest's bundle".into());
            }
            tokio::fs::rename(&part, &file)
                .await
                .map_err(|e| e.to_string())
        }
        .await;
        if let Err(e) = done {
            tracing::warn!("box update download for {model}: {e}");
            let _ = tokio::fs::remove_file(&part).await;
            slot.bundle_failed.put((), FAILED);
            return None;
        }
        Some(file)
    }

    async fn bundle(
        self: Arc<Self>,
        model: String,
        channel: String,
        online: bool,
    ) -> Result<PathBuf, AppError> {
        let p = self
            .published(&model, &channel, online)
            .await
            .ok_or_else(none)?;
        if let Some(file) = p.file {
            return Ok(file);
        }
        let slot = self.slot(&model, &channel);
        // Spawned: a box that hangs up must not cancel the download.
        let task = tokio::spawn(async move { self.fetch(&slot, &model, &p).await });
        match tokio::time::timeout(PATIENCE, task).await {
            Ok(done) => done.ok().flatten().ok_or_else(none),
            Err(_) => Err(
                AppError::plain(StatusCode::SERVICE_UNAVAILABLE, "Still downloading")
                    .retry_after(60),
            ),
        }
    }
}

fn none() -> AppError {
    AppError::not_found("No update source")
}

/// `ServeFile` answers `Range`.
async fn serve(file: &FsPath, req: Request) -> Response {
    let mime = "application/x-tar".parse().expect("mime");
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

#[utoipa::path(get, path = "/api/box/update/{model}/{channel}/bundle", params(("model" = String, Path), ("channel" = String, Path)), responses((status = 200), (status = 206)))]
pub async fn box_bundle(
    _: Authed,
    State(st): State<AppState>,
    Path((model, channel)): Path<(String, String)>,
    req: Request,
) -> Result<Response, AppError> {
    let relay = st.system.boxes.clone();
    let file = relay.bundle(model, channel, !update::disabled()).await?;
    Ok(serve(&file, req).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, extract::Request as Req, routing::any};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn tar_of(manifest: &str, rest: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, body) in [("manifest", manifest.as_bytes()), ("manifest.sig", b"sig")] {
            let mut head = [0; 512];
            head[..name.len()].copy_from_slice(name.as_bytes());
            head[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
            out.extend(head);
            out.extend(body);
            out.resize(out.len().next_multiple_of(512), 0);
        }
        out.extend(rest);
        out
    }

    /// A manifest and its bundle; `size` is fixed width so it can be settled first.
    fn release(version: &str, url: &str) -> (String, Vec<u8>) {
        let text =
            |size: usize| format!("model=pi4\nversion={version}\nurl={url}\nsize={size:010}\n");
        let size = tar_of(&text(0), b"image").len();
        let manifest = text(size);
        let tar = tar_of(&manifest, b"image");
        (manifest, tar)
    }

    struct Upstream {
        relay: Arc<Relay>,
        manifest: String,
        tar: Vec<u8>,
        hits: Arc<AtomicUsize>,
        dir: PathBuf,
    }

    impl Drop for Upstream {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// `/asset` redirects to the file, like a release asset; `spoil` changes what is served.
    async fn upstream(name: &str, spoil: fn(&mut Vec<u8>)) -> Upstream {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let (manifest, tar) = release("1.0.0", &format!("{base}/asset"));
        let hits: Arc<AtomicUsize> = Arc::default();
        let (seen, text, mut body) = (hits.clone(), manifest.clone(), tar.clone());
        spoil(&mut body);
        let router = Router::new().fallback(any(move |req: Req| {
            let (seen, text, body) = (seen.clone(), text.clone(), body.clone());
            async move {
                seen.fetch_add(1, Ordering::SeqCst);
                match req.uri().path() {
                    "/v1/pi4/stable/manifest" => text.into_response(),
                    "/v1/pi4/stable/manifest.sig" => "sig".into_response(),
                    "/asset" => (StatusCode::FOUND, [(header::LOCATION, "/file")]).into_response(),
                    "/file" => body.into_response(),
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
            hits,
            dir,
        }
    }

    async fn bundle(u: &Upstream) -> Result<PathBuf, AppError> {
        u.relay
            .clone()
            .bundle("pi4".into(), "stable".into(), true)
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
            assert!(
                u.relay.published(model, channel, true).await.is_none(),
                "{model} {channel}"
            );
        }
        assert_eq!(u.hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn two_boxes_cost_one_download_and_a_range_resumes_it() {
        let u = upstream("once", |_| {}).await;
        let (a, b) = tokio::join!(bundle(&u), bundle(&u));
        let file = a.unwrap();
        assert_eq!(file, b.unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), u.tar);
        // manifest, signature, redirect, file
        assert_eq!(u.hits.load(Ordering::SeqCst), 4);
        let p = u.relay.published("pi4", "stable", true).await.unwrap();
        assert_eq!(
            (p.manifest, p.sig),
            (u.manifest.clone().into_bytes(), b"sig".to_vec())
        );
        let req = Request::builder()
            .header(header::RANGE, "bytes=1024-")
            .body(Body::empty())
            .unwrap();
        let res = serve(&file, req).await;
        assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
        let got = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(got[..], u.tar[1024..]);
    }

    #[tokio::test]
    async fn a_cut_or_longer_bundle_is_not_kept_and_the_failure_is() {
        for (name, spoil) in [
            ("cut", (|b| b.truncate(b.len() - 1)) as fn(&mut Vec<u8>)),
            ("long", |b| b.push(0)),
        ] {
            let u = upstream(name, spoil).await;
            assert_eq!(
                bundle(&u).await.unwrap_err().status(),
                StatusCode::NOT_FOUND
            );
            assert!(
                std::fs::read_dir(u.dir.join("cache"))
                    .unwrap()
                    .next()
                    .is_none()
            );
            let hits = u.hits.load(Ordering::SeqCst);
            assert!(bundle(&u).await.is_err());
            assert_eq!(u.hits.load(Ordering::SeqCst), hits);
        }
    }

    #[tokio::test]
    async fn the_opt_out_leaves_only_the_drop_folder() {
        let u = upstream("drop", |_| {}).await;
        assert!(u.relay.published("pi4", "stable", false).await.is_none());
        let (manifest, tar) = release("0.9.0", "https://example.com/x");
        std::fs::write(u.dir.join("drop/half.tar"), &tar[..tar.len() - 1]).unwrap();
        assert!(u.relay.published("pi4", "stable", false).await.is_none());
        std::fs::write(u.dir.join("drop/old.tar"), &tar).unwrap();
        let p = u.relay.published("pi4", "stable", false).await.unwrap();
        assert_eq!(p.manifest, manifest.into_bytes());
        assert_eq!(u.hits.load(Ordering::SeqCst), 0);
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
        assert_eq!(u.hits.load(Ordering::SeqCst), 0);
        let huge = format!("model=pi4\nversion=1.0.0\nurl=u\nsize={}\n", BUNDLE_MAX + 1);
        assert!(Published::read(huge.into_bytes(), Vec::new(), "pi4").is_none());
    }
}
