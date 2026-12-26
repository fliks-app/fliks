//! Download, resize and cache artwork (`docs/spec/image-store.md`); the write side of `GET /api/images/*`.
use super::paths::{Kind, Size, Target, Variant};
use super::remote::{self, Art};
use crate::ingest::KeyedLocks;
use crate::net::guard::{self, Net};
use crate::sync::RwLockExt;
use crate::{atomic_file::write_atomic, paths::data_dir};
use fliks_domain::plugins::image_ref;
use futures_util::future::BoxFuture;
use image::{
    ColorType, DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader,
    codecs::jpeg::JpegEncoder, codecs::png::PngEncoder, imageops::FilterType,
};
use reqwest::StatusCode;
use serde::Deserialize;
use sha1::{Digest, Sha1};
use std::{
    collections::HashMap,
    future::Future,
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};
use tokio::sync::Semaphore;

const MAX_DOWNLOAD_BYTES: usize = 20 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15);
const NETWORK_SLOTS: usize = 3;
const MAX_REDIRECTS: usize = 3;
const JPEG_QUALITY: u8 = 90;
const LARGE_WIDTH: u32 = 1280;
/// Largest source decoded: 160 MB as RGBA, far above any artwork.
const MAX_PIXELS: u64 = 40_000_000;

/// Where the bytes of a plugin's stamped image references come from (`image-store.md` rule 31).
pub trait ImageSource: Send + Sync {
    fn fetch_image<'a>(&'a self, reference: &'a str) -> BoxFuture<'a, Result<Vec<u8>, String>>;
}

/// What the store holds of one provider plugin.
struct PluginImages {
    /// `imageHosts`; a bundled plugin's host also covers its subdomains (`provider-plugins.md` rule 32).
    hosts: Vec<String>,
    bundled: bool,
    /// Set only for a plugin that declares `imageBytes`.
    source: Option<Arc<dyn ImageSource>>,
}

pub struct ImageStore {
    /// `None` is the shared data directory, resolved on first use.
    root: Option<PathBuf>,
    plugin_hosts: RwLock<HashMap<String, PluginImages>>,
    dns: Arc<dyn Net>,
    net: Semaphore,
    cpu: Semaphore,
    keys: KeyedLocks<String>,
    remote_cache: remote::Cache,
    remote_net: Semaphore,
    /// One decode at a time for what a viewer waits on, apart from `cpu` (`images.md` rule 27).
    viewer_cpu: Semaphore,
}

#[derive(Deserialize)]
struct Sidecar {
    url: String,
    hash: String,
}

/// Widths of the `thumb` and `medium` files; `full` is the downloaded bytes.
fn widths(t: &Target) -> (Option<u32>, Option<u32>) {
    let variant = t.variant.unwrap_or(Variant::Poster);
    match (t.kind, variant) {
        (Kind::Media | Kind::Request, Variant::Poster) => (Some(185), Some(500)),
        (Kind::Media | Kind::Request, Variant::Fanart | Variant::FanartN(_)) => {
            (Some(300), Some(780))
        }
        (Kind::Media, Variant::Logo) => (Some(185), Some(500)),
        (Kind::Person, _) => (Some(45), Some(500)),
        (Kind::Episode, _) => (Some(300), Some(780)),
        (Kind::Season, _) => (Some(185), Some(500)),
        _ => (None, None),
    }
}

/// TMDB rendition stored as `full`: the smallest one that still covers the type's largest variant.
fn tmdb_full(t: &Target) -> &'static str {
    match t.kind {
        Kind::Person => "h632",
        Kind::Season => "w500",
        _ => "original",
    }
}

/// Shown in a 2:3 card with `object-cover`, so a landscape source is sized from the card height.
fn in_card(t: &Target) -> bool {
    matches!(
        (t.kind, t.variant.unwrap_or(Variant::Poster)),
        (Kind::Media | Kind::Request, Variant::Poster) | (Kind::Season, _)
    )
}

fn is_png(t: &Target) -> bool {
    t.kind == Kind::Livetv || (t.kind == Kind::Media && t.variant == Some(Variant::Logo))
}

/// The URL for logs: no userinfo, no query string (`image-store.md` rule 23).
fn redacted(url: &str) -> String {
    match reqwest::Url::parse(url) {
        Ok(mut u) => {
            let _ = (u.set_username(""), u.set_password(None));
            u.set_query(None);
            u.to_string()
        }
        Err(_) => "<invalid url>".into(),
    }
}

fn hash8(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .take(4)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Header-level check: a supported format with readable dimensions.
fn probe(bytes: &[u8]) -> Option<(ImageFormat, u32, u32)> {
    let r = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let format = r.format()?;
    matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif
    )
    .then_some(())?;
    let (w, h) = r.into_dimensions().ok()?;
    Some((format, w, h))
}

/// Alpha flattened onto black, as libvips' `jpegsave` does.
fn flatten(img: &DynamicImage) -> image::RgbImage {
    let rgba = img.to_rgba8();
    let mut out = image::RgbImage::new(rgba.width(), rgba.height());
    for (o, p) in out.pixels_mut().zip(rgba.pixels()) {
        let a = u16::from(p[3]);
        *o = image::Rgb([0, 1, 2].map(|i| ((u16::from(p[i]) * a + 127) / 255) as u8));
    }
    out
}

/// A reader on a supported source, within the pixel and allocation limits.
fn bounded_reader(bytes: &[u8]) -> Option<ImageReader<Cursor<&[u8]>>> {
    let (_, w, h) = probe(bytes)?;
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 8);
    reader.limits(limits);
    Some(reader)
}

/// The source decoded once, within the pixel and allocation limits.
fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    bounded_reader(bytes)?.decode().ok()
}

/// The image re-encoded as an upright JPEG at its own size.
pub fn to_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    upright(bytes, false, None)
}

/// `to_jpeg` for a logo: a PNG, so its transparency survives, scaled to `max_side` when given.
pub fn to_png(bytes: &[u8], max_side: Option<u32>) -> Option<Vec<u8>> {
    upright(bytes, true, max_side)
}

fn upright(bytes: &[u8], png: bool, max_side: Option<u32>) -> Option<Vec<u8>> {
    let mut decoder = bounded_reader(bytes)?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    if let Some(side) = max_side {
        let (w, h) = (img.width(), img.height());
        let width = (u64::from(w) * u64::from(side) / u64::from(w.max(h))).max(1) as u32;
        if let Some(small) = scaled(&img, (w, h), width) {
            img = small;
        }
    }
    encode(&img, png)
}

/// `width` wide with the source's `(w, h)` aspect, or `None` when that would enlarge it.
fn scaled(img: &DynamicImage, (w, h): (u32, u32), width: u32) -> Option<DynamicImage> {
    (w > width).then(|| {
        let nh = ((u64::from(h) * u64::from(width) + u64::from(w) / 2) / u64::from(w)).max(1);
        img.resize_exact(width, nh as u32, FilterType::Lanczos3)
    })
}

/// PNG for logos, JPEG q90 otherwise.
fn encode(img: &DynamicImage, png: bool) -> Option<Vec<u8>> {
    let mut out = vec![];
    if png {
        let rgba = img.to_rgba8();
        PngEncoder::new(&mut out)
            .write_image(&rgba, rgba.width(), rgba.height(), ColorType::Rgba8.into())
            .ok()?;
    } else {
        let rgb = flatten(img);
        JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
            .write_image(&rgb, rgb.width(), rgb.height(), ColorType::Rgb8.into())
            .ok()?;
    }
    Some(out)
}

/// Every width from one decode, each scaled from the next larger; all `None` on an undecodable source.
fn resized_all(bytes: &[u8], widths: &[u32], png: bool, card: bool) -> Vec<Option<Vec<u8>>> {
    let Some(img) = decode(bytes) else {
        return vec![None; widths.len()];
    };
    let dims = (img.width(), img.height());
    let mut order: Vec<usize> = (0..widths.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(widths[i]));
    let mut out = vec![None; widths.len()];
    let mut src: Option<DynamicImage> = None;
    for i in order {
        let width = match dims {
            (w, h) if card && w > h => {
                (u64::from(widths[i]) * 3 * u64::from(w)).div_ceil(2 * u64::from(h)) as u32
            }
            _ => widths[i],
        };
        let made = scaled(src.as_ref().unwrap_or(&img), dims, width);
        out[i] = encode(made.as_ref().unwrap_or(&img), png);
        src = made.or(src);
    }
    out
}

impl Default for ImageStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ImageStore {
    pub fn new() -> Self {
        Self::build(None)
    }

    pub fn with_root(root: PathBuf) -> Self {
        Self::build(Some(root))
    }

    pub fn root(&self) -> &Path {
        self.root.as_deref().unwrap_or_else(|| data_dir())
    }

    /// Replaces the resolver and dialler, for a test that stubs the network.
    pub fn with_net(mut self, net: Arc<dyn Net>) -> Self {
        self.dns = net;
        self
    }

    /// Forgets the hosts and the image source of an unregistered plugin.
    pub fn forget_hosts(&self, plugin: &str) {
        self.plugin_hosts.write_clean().remove(plugin);
    }

    /// The hosts `plugin`'s manifest declares as its image CDNs, with their subdomains when `bundled`, and
    /// the source of its stamped references; replaces its earlier registration.
    pub fn allow_hosts(
        &self,
        plugin: &str,
        hosts: Vec<String>,
        bundled: bool,
        source: Option<Arc<dyn ImageSource>>,
    ) {
        #[cfg(any(debug_assertions, feature = "test-seams"))]
        super::guard::register_hosts(&hosts);
        self.plugin_hosts.write_clean().insert(
            plugin.to_owned(),
            PluginImages {
                hosts,
                bundled,
                source,
            },
        );
    }

    fn listed(&self, host: &str) -> bool {
        let all = self.plugin_hosts.read_clean();
        all.values().any(|p| {
            p.hosts
                .iter()
                .any(|h| fliks_domain::net::host_listed(host, h, p.bundled))
        })
    }

    /// Rule 31: the bytes of a stamped reference come from its plugin's source, never from the network;
    /// anything else fails like an unlisted host.
    async fn plugin_bytes(&self, url: &str) -> Result<Vec<u8>, String> {
        let refused = || "host not allowed".to_owned();
        let (plugin, reference) = image_ref::parse(url).ok_or_else(refused)?;
        let source = self
            .plugin_hosts
            .read_clean()
            .get(plugin)
            .and_then(|p| p.source.clone())
            .ok_or_else(refused)?;
        let bytes = source.fetch_image(&reference).await?;
        if bytes.len() > MAX_DOWNLOAD_BYTES {
            return Err("response too large".into());
        }
        Ok(bytes)
    }

    fn build(root: Option<PathBuf>) -> Self {
        Self {
            root,
            plugin_hosts: RwLock::default(),
            dns: guard::system(),
            net: Semaphore::new(NETWORK_SLOTS),
            cpu: Semaphore::new(1),
            keys: KeyedLocks::default(),
            remote_cache: remote::Cache::default(),
            remote_net: Semaphore::new(remote::NETWORK_SLOTS),
            viewer_cpu: Semaphore::new(1),
        }
    }

    /// `image.tmdb.org/t/p/<size>/<file>` is fetched at the type's `full` rendition (rule 5).
    fn fetch_url(&self, url: &str, t: &Target) -> String {
        let Ok(mut u) = reqwest::Url::parse(url) else {
            return url.to_owned();
        };
        let rest = u
            .path()
            .strip_prefix("/t/p/")
            .and_then(|r| r.split_once('/'));
        if u.host_str() == Some("image.tmdb.org")
            && let Some((_, file)) = rest.filter(|(s, f)| !s.is_empty() && !f.is_empty())
        {
            let path = format!("/t/p/{}/{file}", tmdb_full(t));
            u.set_path(&path);
            return u.into();
        }
        url.to_owned()
    }

    /// A client for one hop: the host is listed (a Live TV logo is not held to a list), every address
    /// of its one lookup is vetted, and the connection is pinned to them.
    async fn client(&self, url: &reqwest::Url, live: bool) -> Result<reqwest::Client, String> {
        let host = url
            .host_str()
            .unwrap_or_default()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned();
        let port = url.port_or_known_default().unwrap_or(80);
        let b = guard::client_builder().redirect(reqwest::redirect::Policy::none());
        if !live && !self.listed(&host) {
            return Err("host not allowed".into());
        }
        let addrs = guard::vet(&*self.dns, &host, port, live, &[])
            .await
            .map_err(|e| format!("address refused: {e:?}"))?;
        if addrs
            .iter()
            .any(|a| fliks_domain::net::is_loopback_or_metadata(a.ip()))
        {
            return Err("address refused: loopback or metadata".into());
        }
        #[cfg(any(test, feature = "test-seams"))]
        let addrs: Vec<_> = addrs.into_iter().map(|a| self.dns.route(a)).collect();
        Ok(b.resolve_to_addrs(&host, &addrs)
            .build()
            .expect("reqwest client"))
    }

    async fn download(&self, url: &str, live: bool) -> Result<Vec<u8>, String> {
        let got = if image_ref::is_reference(url) {
            // A logo's address comes from a playlist, never from a plugin record.
            if live {
                return Err("host not allowed".into());
            }
            tokio::time::timeout(DOWNLOAD_TIMEOUT, self.plugin_bytes(url)).await
        } else {
            let first = reqwest::Url::parse(url).map_err(|_| "invalid url".to_owned())?;
            tokio::time::timeout(DOWNLOAD_TIMEOUT, self.fetch(first, live)).await
        };
        got.map_err(|_| "timeout".to_owned())?
    }

    async fn fetch(&self, mut url: reqwest::Url, live: bool) -> Result<Vec<u8>, String> {
        let mut hop = 0;
        let mut resp = loop {
            if !matches!(url.scheme(), "http" | "https") {
                return Err("unsupported scheme".into());
            }
            let resp = self
                .client(&url, live)
                .await?
                .get(url.clone())
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?;
            if !resp.status().is_redirection() || resp.status() == StatusCode::NOT_MODIFIED {
                break resp;
            }
            hop += 1;
            if hop > MAX_REDIRECTS {
                return Err("too many redirects".into());
            }
            url = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|l| l.to_str().ok())
                .and_then(|l| url.join(l).ok())
                .ok_or("redirect without a location")?;
        };
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status().as_u16()));
        }
        let mut body = vec![];
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| e.without_url().to_string())?
        {
            if body.len() + chunk.len() > MAX_DOWNLOAD_BYTES {
                return Err("response too large".into());
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    /// Sidecar says this source was stored, and every file it implies is still there (rule 10).
    async fn cached(&self, t: &Target, key: &str) -> Option<String> {
        let raw = tokio::fs::read(t.sidecar(self.root())).await.ok()?;
        let meta: Sidecar = serde_json::from_slice(&raw).ok()?;
        if meta.url != key
            || !tokio::fs::try_exists(t.file(self.root(), Size::Full))
                .await
                .ok()?
        {
            return None;
        }
        let (thumb, medium) = widths(t);
        for (px, size) in [(thumb, Size::Thumb), (medium, Size::Medium)] {
            if px.is_some()
                && !tokio::fs::try_exists(t.file(self.root(), size))
                    .await
                    .ok()?
            {
                return None;
            }
        }
        Some(format!("{}?v={}", t.api_path(), meta.hash))
    }

    /// One store at a time per target: a second call waits, then finds the files or reruns.
    async fn serialized<T>(&self, t: &Target, run: impl Future<Output = T>) -> T {
        let _held = self
            .keys
            .lock(format!("{}/{:?}", t.api_path(), t.variant))
            .await;
        run.await
    }

    async fn store(&self, t: &Target, key: &str, bytes: Vec<u8>) -> Option<String> {
        let full = t.file(self.root(), Size::Full);
        tokio::fs::create_dir_all(full.parent()?).await.ok()?;
        let (thumb, medium) = widths(t);
        let targets: Vec<(u32, PathBuf)> = [(thumb, Size::Thumb), (medium, Size::Medium)]
            .into_iter()
            .filter_map(|(px, size)| Some((px?, t.file(self.root(), size))))
            .collect();
        // A failed resize then leaves the variant absent, not the previous image's.
        for (_, p) in &targets {
            let _ = tokio::fs::remove_file(p).await;
        }
        let _ = tokio::fs::remove_file(t.file(self.root(), Size::Large)).await;
        write_atomic(&full, &bytes).await.ok()?;
        let (png, card) = (is_png(t), in_card(t));
        let bytes = Arc::new(bytes);
        let _cpu = self.cpu.acquire().await.ok()?;
        let widths: Vec<u32> = targets.iter().map(|(px, _)| *px).collect();
        let b = bytes.clone();
        let n = widths.len();
        let outs = tokio::task::spawn_blocking(move || resized_all(&b, &widths, png, card))
            .await
            .unwrap_or_else(|_| vec![None; n]);
        for ((px, dest), out) in targets.into_iter().zip(outs) {
            match out {
                Some(out) => {
                    if let Err(e) = write_atomic(&dest, &out).await {
                        tracing::warn!("image variant not written: {e}");
                    }
                }
                None => tracing::warn!("image variant {px}px not made for {}", t.api_path()),
            }
        }
        let hash = hash8(&bytes);
        let sidecar = format!(
            r#"{{"url":{},"hash":"{hash}"}}"#,
            serde_json::to_string(key).ok()?
        );
        write_atomic(&t.sidecar(self.root()), sidecar.as_bytes())
            .await
            .ok()?;
        Some(format!("{}?v={hash}", t.api_path()))
    }

    async fn run(
        &self,
        t: &Target,
        key: &str,
        source: impl Future<Output = Result<Vec<u8>, String>>,
        shown: &str,
    ) -> Option<String> {
        if let Some(hit) = self.cached(t, key).await {
            return Some(hit);
        }
        let slot = self.net.acquire().await.ok()?;
        let bytes = source.await;
        drop(slot);
        let bytes = match bytes {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!("image {shown}: {e}");
                return None;
            }
        };
        if probe(&bytes).is_none() {
            tracing::warn!("image {shown}: not a decodable image");
            return None;
        }
        let stored = self.store(t, key, bytes).await;
        if stored.is_none() {
            tracing::warn!("image {shown}: could not be stored");
        }
        stored
    }

    /// Provider artwork for `GET /api/images/remote` (`images.md` rules 20-23); `None` is a 404.
    pub async fn remote(&self, url: &str, size: Size) -> Option<Arc<Art>> {
        // Before the host list: a plugin may list a host named like its own id.
        if image_ref::is_reference(url) {
            tracing::debug!("remote image: a plugin reference is not served anonymously");
            return None;
        }
        let parsed = reqwest::Url::parse(url).ok()?;
        if url.len() > remote::MAX_URL_LEN || !self.listed(parsed.host_str()?) {
            tracing::debug!("remote image {}: host not allowed", redacted(url));
            return None;
        }
        let key = |s: Size| format!("{s:?} {url}");
        if let Some(hit) = self.remote_cache.get(&key(size)) {
            return Some(hit);
        }
        // Per URL, not per size: the thumb and medium of one picture come from one fetch.
        let _held = self.keys.lock(format!("remote {url}")).await;
        if let Some(hit) = self.remote_cache.get(&key(size)) {
            return Some(hit);
        }
        let tmdb = remote::tmdb_sized(url, size);
        // The slot is held until the decode permit is taken, so queued decodes pin at most one buffer per slot.
        let slot = self.remote_net.acquire().await.ok()?;
        let bytes = self
            .download(tmdb.as_deref().unwrap_or(url), false)
            .await
            .map_err(|e| tracing::warn!("remote image {}: {e}", redacted(url)))
            .ok()?;
        let Some((format, w, _)) = probe(&bytes) else {
            tracing::warn!("remote image {}: not a decodable image", redacted(url));
            return None;
        };
        if tmdb.is_some() || size == Size::Full {
            let art = Arc::new(Art {
                mime: remote::mime(format),
                bytes: bytes.into(),
            });
            self.remote_cache.put(key(size), art.clone());
            return Some(art);
        }
        let sized = [Size::Thumb, Size::Medium];
        let wider: Vec<u32> = sized
            .iter()
            .filter_map(|s| remote::width(*s).filter(|px| w > *px))
            .collect();
        let png = format == ImageFormat::Png;
        let (bytes, made) = if wider.is_empty() {
            (bytes, vec![])
        } else {
            let _cpu = self.viewer_cpu.acquire().await.ok()?;
            drop(slot);
            tokio::task::spawn_blocking(move || {
                let made = resized_all(&bytes, &wider, png, false);
                (bytes, made)
            })
            .await
            .ok()?
        };
        let fetched = Arc::new(Art {
            mime: remote::mime(format),
            bytes: bytes.into(),
        });
        let mut made = made.into_iter();
        let mut served = None;
        for s in sized {
            let art = if remote::width(s).is_some_and(|px| w > px) {
                Arc::new(Art {
                    bytes: made.next()??.into(),
                    mime: if png { "image/png" } else { "image/jpeg" },
                })
            } else {
                fetched.clone()
            };
            if s == size {
                served = Some(art.clone());
            }
            self.remote_cache.put(key(s), art);
        }
        served
    }

    /// `/api/images/...?v=<hash>`, or `None` when nothing could be stored.
    pub async fn download_and_store(&self, url: &str, t: &Target) -> Option<String> {
        if !t.is_valid() {
            tracing::warn!("image {}: no such target", t.api_path());
            return None;
        }
        let shown = redacted(url);
        self.serialized(
            t,
            self.run(
                t,
                url,
                self.download(&self.fetch_url(url, t), t.kind == Kind::Livetv),
                &shown,
            ),
        )
        .await
    }

    /// The bytes of a stamped reference for a preview, nothing stored; any other URL is refused.
    pub async fn reference_bytes(&self, url: &str) -> Result<Vec<u8>, String> {
        if !image_ref::is_reference(url) {
            return Err("not a plugin reference".into());
        }
        let bytes = {
            let _slot = self.net.acquire().await.map_err(|e| e.to_string())?;
            self.download(url, false).await?
        };
        match probe(&bytes) {
            Some(_) => Ok(bytes),
            None => Err("not a decodable image".into()),
        }
    }

    pub async fn store_from_disk(&self, abs: &Path, t: &Target) -> Option<String> {
        if !t.is_valid() {
            tracing::warn!("image {}: no such target", t.api_path());
            return None;
        }
        let shown = abs.display().to_string();
        let mtime = match tokio::fs::metadata(abs).await.and_then(|m| m.modified()) {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!("image {shown}: {e}");
                return None;
            }
        };
        let ms = mtime
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs_f64()
            * 1000.0;
        let key = format!("file://{}@{ms}", abs.display());
        let read = async { tokio::fs::read(abs).await.map_err(|e| e.to_string()) };
        self.serialized(t, self.run(t, &key, read, &shown)).await
    }

    pub async fn store_bytes(&self, bytes: Vec<u8>, t: &Target) -> Option<String> {
        if !t.is_valid() {
            tracing::warn!("image {}: no such target", t.api_path());
            return None;
        }
        let key = format!("bytes@{}", hash8(&bytes));
        let shown = t.api_path();
        self.serialized(t, self.run(t, &key, async { Ok(bytes) }, &shown))
            .await
    }

    /// Makes a backdrop's `large` file from `full` on first ask: `Some(false)` when `full` is no
    /// wider, `None` when it could not be made.
    pub async fn large(&self, t: &Target) -> Option<bool> {
        let dest = t.file(self.root(), Size::Large);
        if tokio::fs::try_exists(&dest).await.ok()? {
            return Some(true);
        }
        self.serialized(t, async {
            if tokio::fs::try_exists(&dest).await.ok()? {
                return Some(true);
            }
            let bytes = tokio::fs::read(t.file(self.root(), Size::Full))
                .await
                .ok()?;
            if probe(&bytes)?.1 <= LARGE_WIDTH {
                return Some(false);
            }
            let _cpu = self.viewer_cpu.acquire().await.ok()?;
            let out = tokio::task::spawn_blocking(move || {
                resized_all(&bytes, &[LARGE_WIDTH], false, false).pop()?
            })
            .await
            .ok()??;
            write_atomic(&dest, &out).await.ok()?;
            Some(true)
        })
        .await
    }

    pub fn has_image(&self, t: &Target) -> bool {
        t.is_valid() && t.file(self.root(), Size::Full).is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::MutexExt;
    use axum::{
        Router,
        extract::{Path as AxPath, State},
        http::{StatusCode, header},
        response::{IntoResponse, Redirect},
        routing::get,
    };
    use fliks_domain::{external_id::Namespace, media::kind::MediaKind};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::{collections::HashMap, sync::Mutex};

    #[derive(Clone, Default)]
    struct Mock {
        files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
        hits: Arc<AtomicUsize>,
        seen: Arc<Mutex<Vec<String>>>,
    }

    async fn serve_file(State(m): State<Mock>, uri: axum::http::Uri) -> impl IntoResponse {
        m.hits.fetch_add(1, Ordering::SeqCst);
        m.seen.lock_clean().push(uri.path().to_owned());
        let name = uri.path().rsplit('/').next().unwrap_or_default().to_owned();
        match m.files.lock_clean().get(&name) {
            Some(b) => ([(header::CONTENT_TYPE, "image/jpeg")], b.clone()).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        }
    }

    async fn hop(AxPath(n): AxPath<u32>) -> Redirect {
        Redirect::temporary(&if n == 0 {
            "/f/poster.jpg".into()
        } else {
            format!("/hop/{}", n - 1)
        })
    }

    async fn big() -> Vec<u8> {
        vec![0; MAX_DOWNLOAD_BYTES + 1]
    }

    async fn mock() -> (Mock, String) {
        let m = Mock::default();
        let app = Router::new()
            .route("/hop/{n}", get(hop))
            .route("/big.jpg", get(big))
            .route(
                "/to-meta",
                get(|| async { Redirect::temporary("http://169.254.169.254/x.jpg") }),
            )
            .route(
                "/to-other",
                get(|| async { Redirect::temporary("http://other.test/f/poster.jpg") }),
            )
            .fallback(get(serve_file))
            .with_state(m.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async { axum::serve(l, app).await.unwrap() });
        (m, base)
    }

    fn temp_root() -> PathBuf {
        let d = std::env::temp_dir().join(format!("fliks-img-{}", crate::config::random_hex(6)));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn gradient(w: u32, h: u32) -> image::RgbImage {
        image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        })
    }

    fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let mut out = vec![];
        JpegEncoder::new_with_quality(&mut out, 80)
            .encode_image(&gradient(w, h))
            .unwrap();
        out
    }

    fn png_rgba(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(w, h, |x, _| {
            image::Rgba([255, 0, 0, if x < w / 2 { 0 } else { 255 }])
        });
        let mut out = vec![];
        PngEncoder::new(&mut out)
            .write_image(&img, w, h, ColorType::Rgba8.into())
            .unwrap();
        out
    }

    fn size_of(p: &Path) -> (u32, u32, Option<ImageFormat>) {
        let r = ImageReader::open(p).unwrap().with_guessed_format().unwrap();
        let f = r.format();
        let (w, h) = r.into_dimensions().unwrap();
        (w, h, f)
    }

    /// Names resolve as told; every dial goes to the mock.
    struct Dns {
        names: HashMap<String, std::net::IpAddr>,
        mock: std::net::SocketAddr,
        tls: guard::SystemNet,
    }

    impl Net for Dns {
        fn lookup(
            &self,
            host: &str,
            port: u16,
        ) -> futures_util::future::BoxFuture<'static, std::io::Result<Vec<std::net::SocketAddr>>>
        {
            let r = match self.names.get(host) {
                Some(ip) => Ok(vec![(*ip, port).into()]),
                None => Err(std::io::ErrorKind::NotFound.into()),
            };
            Box::pin(async move { r })
        }
        fn connect(
            &self,
            _: std::net::SocketAddr,
        ) -> futures_util::future::BoxFuture<'static, std::io::Result<tokio::net::TcpStream>>
        {
            Box::pin(tokio::net::TcpStream::connect(self.mock))
        }
        fn tls(&self) -> Arc<tokio_rustls::rustls::ClientConfig> {
            self.tls.tls()
        }
        fn route(&self, _: std::net::SocketAddr) -> std::net::SocketAddr {
            self.mock
        }
    }

    struct Fx {
        store: ImageStore,
        root: PathBuf,
        mock: Mock,
        /// The mock under a listed public name: `http://cdn.test:<port>`.
        base: String,
        addr: std::net::SocketAddr,
    }

    async fn fx() -> Fx {
        let (mock, real) = mock().await;
        let root = temp_root();
        let addr: std::net::SocketAddr = real.trim_start_matches("http://").parse().unwrap();
        let base = format!("http://cdn.test:{}", addr.port());
        let mut f = Fx {
            store: ImageStore::with_root(root.clone()),
            root,
            mock,
            base,
            addr,
        };
        f.store = f.with_names(&[]);
        f
    }

    impl Fx {
        /// A store on the same root whose resolver answers `names` and `cdn.test`, with no host listed.
        fn bare(&self, names: &[(&str, &str)]) -> ImageStore {
            let dns = Dns {
                names: names
                    .iter()
                    .chain(&[
                        ("cdn.test", "93.184.216.34"),
                        ("image.tmdb.org", "93.184.216.36"),
                    ])
                    .map(|(n, ip)| ((*n).to_owned(), ip.parse().unwrap()))
                    .collect(),
                mock: self.addr,
                tls: guard::SystemNet::new(),
            };
            ImageStore::with_root(self.root.clone()).with_net(Arc::new(dns))
        }

        /// `bare`, with `cdn.test` and `image.tmdb.org` listed.
        fn with_names(&self, names: &[(&str, &str)]) -> ImageStore {
            let s = self.bare(names);
            s.allow_hosts(
                "t",
                vec!["cdn.test".into(), "image.tmdb.org".into()],
                false,
                None,
            );
            s
        }

        fn port(&self) -> &str {
            self.base.rsplit(':').next().unwrap()
        }

        fn serve(&self, name: &str, bytes: Vec<u8>) -> String {
            self.mock.files.lock_clean().insert(name.into(), bytes);
            format!("{}/f/{name}", self.base)
        }

        fn hits(&self) -> usize {
            self.mock.hits.load(Ordering::SeqCst)
        }
    }

    #[tokio::test]
    async fn downloads_and_resizes_on_a_cold_call() {
        let f = fx().await;
        let src = jpeg(1200, 1800);
        let url = f.serve("poster.jpg", src.clone());
        let t = Target::media(1, Variant::Poster);
        let got = f.store.download_and_store(&url, &t).await.unwrap();
        assert_eq!(got, format!("/api/images/media/1/poster?v={}", hash8(&src)));
        let dir = f.root.join("media/1");
        assert_eq!(std::fs::read(dir.join("poster.jpg")).unwrap(), src);
        assert_eq!(
            size_of(&dir.join("poster-thumb.jpg")),
            (185, 278, Some(ImageFormat::Jpeg))
        );
        assert_eq!(size_of(&dir.join("poster-medium.jpg")).0, 500);
        let side = std::fs::read_to_string(dir.join("poster.src.json")).unwrap();
        assert_eq!(
            side,
            format!(r#"{{"url":"{url}","hash":"{}"}}"#, hash8(&src))
        );
    }

    #[tokio::test]
    async fn skips_the_download_and_resize_on_a_repeat_call_with_the_same_url() {
        let f = fx().await;
        let url = f.serve("poster.jpg", jpeg(600, 900));
        let t = Target::media(1, Variant::Poster);
        let a = f.store.download_and_store(&url, &t).await;
        let b = f.store.download_and_store(&url, &t).await;
        assert_eq!((a.clone(), f.hits()), (b, 1));
        assert!(a.is_some());
    }

    #[tokio::test]
    async fn re_downloads_when_the_url_changes() {
        let f = fx().await;
        let a = f.serve("poster.jpg", jpeg(600, 900));
        let b = f.serve("other.jpg", jpeg(700, 900));
        let t = Target::media(1, Variant::Poster);
        let first = f.store.download_and_store(&a, &t).await;
        let second = f.store.download_and_store(&b, &t).await;
        assert_ne!(first, second);
        assert_eq!(f.hits(), 2);
    }

    #[tokio::test]
    async fn re_downloads_when_a_sized_variant_is_missing_on_disk() {
        let f = fx().await;
        let url = f.serve("poster.jpg", jpeg(600, 900));
        let t = Target::media(1, Variant::Poster);
        f.store.download_and_store(&url, &t).await.unwrap();
        std::fs::remove_file(f.root.join("media/1/poster-medium.jpg")).unwrap();
        f.store.download_and_store(&url, &t).await.unwrap();
        assert_eq!(f.hits(), 2);
        assert!(f.root.join("media/1/poster-medium.jpg").exists());
    }

    #[tokio::test]
    async fn returns_null_when_the_downloaded_bytes_are_not_a_decodable_image() {
        let f = fx().await;
        let url = f.serve("poster.jpg", b"<html>nope</html>".to_vec());
        let t = Target::media(1, Variant::Poster);
        assert_eq!(f.store.download_and_store(&url, &t).await, None);
        assert!(!f.root.join("media/1").exists());
        assert_eq!(
            f.store
                .download_and_store(&format!("{}/f/missing.jpg", f.base), &t)
                .await,
            None
        );
    }

    #[tokio::test]
    async fn serializes_two_concurrent_calls_for_the_same_target() {
        let f = fx().await;
        let (a_bytes, b_bytes) = (jpeg(600, 900), jpeg(640, 960));
        let a = f.serve("a.jpg", a_bytes);
        let b = f.serve("b.jpg", b_bytes);
        let t = Target::media(1, Variant::Poster);
        let (ra, rb) = tokio::join!(
            f.store.download_and_store(&a, &t),
            f.store.download_and_store(&b, &t)
        );
        assert!(ra.is_some() && rb.is_some());
        let full = std::fs::read(f.root.join("media/1/poster.jpg")).unwrap();
        let side: Sidecar =
            serde_json::from_slice(&std::fs::read(f.root.join("media/1/poster.src.json")).unwrap())
                .unwrap();
        assert_eq!(side.hash, hash8(&full));
        assert!(side.url == a || side.url == b);
    }

    #[tokio::test]
    async fn an_in_flight_store_with_another_url_waits_then_stores_its_own() {
        let f = fx().await;
        let a = f.serve("a.jpg", jpeg(600, 900));
        let b_bytes = jpeg(640, 960);
        let b = f.serve("b.jpg", b_bytes.clone());
        let t = Target::media(1, Variant::Poster);
        let (_, rb) = tokio::join!(
            f.store.download_and_store(&a, &t),
            f.store.download_and_store(&b, &t)
        );
        assert_eq!(
            rb,
            Some(format!("/api/images/media/1/poster?v={}", hash8(&b_bytes)))
        );
    }

    #[tokio::test]
    async fn store_from_disk_writes_the_full_image_its_variants_and_the_sidecar() {
        let f = fx().await;
        let src = f.root.join("sibling.jpg");
        std::fs::write(&src, jpeg(900, 1350)).unwrap();
        let t = Target::season(4);
        let got = f.store.store_from_disk(&src, &t).await.unwrap();
        assert!(got.starts_with("/api/images/season/4?v="));
        assert_eq!(size_of(&f.root.join("seasons/4-thumb.jpg")).0, 185);
        assert!(
            f.root.join("seasons/4-medium.jpg").exists()
                && f.root.join("seasons/4.src.json").exists()
        );
        let side: Sidecar =
            serde_json::from_slice(&std::fs::read(f.root.join("seasons/4.src.json")).unwrap())
                .unwrap();
        assert!(side.url.starts_with(&format!("file://{}@", src.display())));
        // the source is never written to
        assert_eq!(std::fs::read_dir(&f.root).unwrap().count(), 2);
    }

    #[tokio::test]
    async fn store_from_disk_is_a_cache_hit_on_a_second_call_with_an_unchanged_file() {
        let f = fx().await;
        let src = f.root.join("sibling.jpg");
        std::fs::write(&src, jpeg(900, 1350)).unwrap();
        let t = Target::season(4);
        let a = f.store.store_from_disk(&src, &t).await.unwrap();
        std::fs::remove_file(f.root.join("seasons/4.jpg")).unwrap();
        // the full file is gone, so this would be a miss: re-store, then hit
        let b = f.store.store_from_disk(&src, &t).await.unwrap();
        let before = std::fs::metadata(f.root.join("seasons/4.jpg"))
            .unwrap()
            .modified()
            .unwrap();
        let c = f.store.store_from_disk(&src, &t).await.unwrap();
        assert_eq!((a, b.clone()), (b, c));
        assert_eq!(
            std::fs::metadata(f.root.join("seasons/4.jpg"))
                .unwrap()
                .modified()
                .unwrap(),
            before
        );
    }

    #[tokio::test]
    async fn store_from_disk_returns_null_for_a_path_that_cannot_be_read_or_decoded() {
        let f = fx().await;
        let t = Target::season(4);
        assert_eq!(
            f.store.store_from_disk(&f.root.join("nope.jpg"), &t).await,
            None
        );
        let junk = f.root.join("junk.jpg");
        std::fs::write(&junk, b"not an image").unwrap();
        assert_eq!(f.store.store_from_disk(&junk, &t).await, None);
    }

    #[tokio::test]
    async fn the_size_table_follows_the_key() {
        let f = fx().await;
        let url = f.serve("x.jpg", jpeg(900, 900));
        let cases: [(Target, &str, Option<u32>, Option<u32>); 8] = [
            (
                Target::media(1, Variant::Fanart),
                "media/1/fanart",
                Some(300),
                Some(780),
            ),
            (
                Target::media(1, Variant::FanartN(3)),
                "media/1/fanart-3",
                Some(300),
                Some(780),
            ),
            (
                Target::request(MediaKind::Movie, Namespace::TMDB, "603", Variant::Poster).unwrap(),
                "requests/movie-tmdb-603/poster",
                Some(185),
                Some(500),
            ),
            (Target::person(5), "persons/5", Some(45), Some(500)),
            (Target::episode(6), "episodes/6", Some(300), Some(780)),
            (Target::season(7), "seasons/7", Some(185), Some(500)),
            (
                Target::request(MediaKind::Series, Namespace::TVDB, "9", Variant::Logo).unwrap(),
                "requests/series-tvdb-9/logo",
                None,
                None,
            ),
            (Target::livetv(8), "livetv/8", None, None),
        ];
        for (t, stem, thumb, medium) in cases {
            f.store.download_and_store(&url, &t).await.unwrap();
            let ext = if t.kind == Kind::Livetv { "png" } else { "jpg" };
            let width = |s: &str| {
                let p = f.root.join(format!("{stem}{s}.{ext}"));
                p.exists().then(|| size_of(&p).0)
            };
            assert_eq!(
                (width("-thumb"), width("-medium")),
                (thumb, medium),
                "{stem}"
            );
        }
    }

    #[tokio::test]
    async fn logos_are_png_and_everything_else_jpeg_without_enlargement() {
        let f = fx().await;
        let url = f.serve("logo.png", png_rgba(120, 60));
        let t = Target::media(2, Variant::Logo);
        f.store.download_and_store(&url, &t).await.unwrap();
        let dir = f.root.join("media/2");
        assert_eq!(
            size_of(&dir.join("logo.png")),
            (120, 60, Some(ImageFormat::Png))
        );
        // narrower than both targets: re-encoded at its own size
        assert_eq!(
            size_of(&dir.join("logo-thumb.png")),
            (120, 60, Some(ImageFormat::Png))
        );
        let img = ImageReader::open(dir.join("logo-medium.png"))
            .unwrap()
            .decode()
            .unwrap()
            .to_rgba8();
        assert_eq!(img.get_pixel(100, 0)[3], 255);
        let poster = f.serve("p.png", png_rgba(400, 200));
        f.store
            .download_and_store(&poster, &Target::media(2, Variant::Poster))
            .await
            .unwrap();
        // a PNG source is stored unchanged under the .jpg name, its variants are JPEG with alpha on black
        assert_eq!(size_of(&dir.join("poster.jpg")).2, Some(ImageFormat::Png));
        // landscape and shorter than the 278 px card: kept at its own size
        assert_eq!(
            size_of(&dir.join("poster-thumb.jpg")),
            (400, 200, Some(ImageFormat::Jpeg))
        );
        let flat = ImageReader::open(dir.join("poster-thumb.jpg"))
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8();
        assert!(flat.get_pixel(5, 5)[0] < 20, "transparent area is black");
    }

    #[tokio::test]
    async fn webp_and_gif_sources_are_accepted_and_svg_is_not() {
        let f = fx().await;
        let mut webp = vec![];
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
            .write_image(&gradient(300, 300), 300, 300, ColorType::Rgb8.into())
            .unwrap();
        let mut gif = vec![];
        image::codecs::gif::GifEncoder::new(&mut gif)
            .encode(&gradient(40, 40), 40, 40, ColorType::Rgb8.into())
            .unwrap();
        for (id, name, bytes) in [(1, "w.webp", webp), (2, "g.gif", gif)] {
            let url = f.serve(name, bytes);
            assert!(
                f.store
                    .download_and_store(&url, &Target::person(id))
                    .await
                    .is_some(),
                "{name}"
            );
        }
        let svg = f.serve(
            "s.svg",
            br#"<svg xmlns="http://www.w3.org/2000/svg"/>"#.to_vec(),
        );
        assert_eq!(
            f.store.download_and_store(&svg, &Target::person(3)).await,
            None
        );
    }

    #[tokio::test]
    async fn tmdb_urls_are_fetched_at_the_types_full_rendition_and_other_hosts_untouched() {
        let f = fx().await;
        f.serve("abc.jpg", jpeg(600, 900));
        let t = Target::media(1, Variant::Poster);
        let tmdb = format!("http://image.tmdb.org:{}", f.port());
        let url = format!("{tmdb}/t/p/w500/abc.jpg");
        let got = f.store.download_and_store(&url, &t).await.unwrap();
        assert!(got.contains("?v="));
        assert_eq!(
            f.mock.seen.lock_clean().as_slice(),
            ["/t/p/original/abc.jpg"]
        );
        let other = format!("{}/other/w500/abc.jpg", f.base);
        f.store
            .download_and_store(&other, &Target::media(3, Variant::Poster))
            .await
            .unwrap();
        assert_eq!(
            f.mock.seen.lock_clean().last().unwrap(),
            "/other/w500/abc.jpg"
        );
        // the cache key is the URL as passed in
        let side: Sidecar =
            serde_json::from_slice(&std::fs::read(f.root.join("media/1/poster.src.json")).unwrap())
                .unwrap();
        assert_eq!(side.url, url);
        assert_eq!(
            f.store.fetch_url(&format!("{tmdb}/t/p/w500"), &t),
            format!("{tmdb}/t/p/w500")
        );
        for (t, size) in [(Target::person(4), "h632"), (Target::season(5), "w500")] {
            assert_eq!(
                f.store.fetch_url(&format!("{tmdb}/t/p/w45/abc.jpg"), &t),
                format!("{tmdb}/t/p/{size}/abc.jpg")
            );
        }
    }

    #[tokio::test]
    async fn the_download_is_capped_and_redirects_are_limited() {
        let f = fx().await;
        let t = Target::media(1, Variant::Poster);
        assert_eq!(
            f.store
                .download_and_store(&format!("{}/big.jpg", f.base), &t)
                .await,
            None
        );
        f.serve("poster.jpg", jpeg(300, 450));
        assert!(
            f.store
                .download_and_store(&format!("{}/hop/2", f.base), &t)
                .await
                .is_some()
        );
        assert_eq!(
            f.store
                .download(&format!("{}/hop/3", f.base), false)
                .await
                .unwrap_err(),
            "too many redirects"
        );
        assert!(
            f.store
                .download_and_store("ftp://example.invalid/x.jpg", &t)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn a_failed_resize_leaves_no_stale_variant() {
        let f = fx().await;
        let t = Target::media(1, Variant::Poster);
        let url = f.serve("poster.jpg", jpeg(600, 900));
        f.store.download_and_store(&url, &t).await.unwrap();
        // 20000x20000 header: probes fine, every resize hits the pixel limit
        let mut huge = jpeg(8, 8);
        let sof = huge.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        huge[sof + 5..sof + 9].copy_from_slice(&[0x4E, 0x20, 0x4E, 0x20]);
        let url2 = f.serve("huge.jpg", huge);
        assert!(f.store.download_and_store(&url2, &t).await.is_some());
        let dir = f.root.join("media/1");
        assert!(dir.join("poster.jpg").exists());
        assert!(!dir.join("poster-thumb.jpg").exists() && !dir.join("poster-medium.jpg").exists());
    }

    #[tokio::test]
    async fn large_is_made_from_a_wider_backdrop_and_dropped_when_it_changes() {
        let f = fx().await;
        let t = Target::media(1, Variant::Fanart);
        let url = f.serve("big.jpg", jpeg(1920, 1080));
        f.store.download_and_store(&url, &t).await.unwrap();
        let large = f.root.join("media/1/fanart-large.jpg");
        assert!(!large.exists());
        assert_eq!(f.store.large(&t).await, Some(true));
        assert_eq!(size_of(&large).0, 1280);
        let url = f.serve("small.jpg", jpeg(1280, 720));
        f.store.download_and_store(&url, &t).await.unwrap();
        assert!(!large.exists());
        assert_eq!(f.store.large(&t).await, Some(false));
        assert!(!large.exists());
        assert_eq!(
            f.store.large(&Target::media(2, Variant::Fanart)).await,
            None
        );
    }

    #[tokio::test]
    async fn has_image_checks_the_full_file() {
        let f = fx().await;
        let t = Target::request(MediaKind::Movie, Namespace::TMDB, "603", Variant::Poster).unwrap();
        assert!(!f.store.has_image(&t));
        let url = f.serve("poster.jpg", jpeg(300, 450));
        f.store.download_and_store(&url, &t).await.unwrap();
        assert!(f.store.has_image(&t));
    }

    #[test]
    fn a_source_over_the_pixel_limit_is_not_decoded() {
        let mut png = vec![];
        PngEncoder::new(&mut png)
            .write_image(&vec![0; 7000 * 6001], 7000, 6001, ColorType::L8.into())
            .unwrap();
        assert!(decode(&png).is_none());
        assert!(
            resized_all(&png, &[185, 500], false, false)
                .iter()
                .all(Option::is_none)
        );
        assert!(decode(&jpeg(40, 30)).is_some());
    }

    #[test]
    fn a_thumb_scaled_from_the_medium_keeps_the_source_aspect() {
        let outs = resized_all(&jpeg(600, 605), &[185, 500], false, false);
        let dims = |b: &Option<Vec<u8>>| {
            ImageReader::new(Cursor::new(b.as_deref().unwrap()))
                .with_guessed_format()
                .unwrap()
                .into_dimensions()
                .unwrap()
        };
        assert_eq!((dims(&outs[0]), dims(&outs[1])), ((185, 187), (500, 504)));
    }

    #[test]
    fn a_landscape_poster_fills_the_card_height() {
        let dims = |b: &Option<Vec<u8>>| {
            ImageReader::new(Cursor::new(b.as_deref().unwrap()))
                .with_guessed_format()
                .unwrap()
                .into_dimensions()
                .unwrap()
        };
        let card = resized_all(&jpeg(1920, 1080), &[185, 500], false, true);
        assert_eq!((dims(&card[0]), dims(&card[1])), ((494, 278), (1334, 750)));
        let fanart = resized_all(&jpeg(1920, 1080), &[300], false, false);
        assert_eq!(dims(&fanart[0]), (300, 169));
    }

    #[test]
    fn log_urls_carry_no_userinfo_or_query() {
        assert_eq!(
            redacted("https://u:p@host/x/y.png?token=s3cret"),
            "https://host/x/y.png"
        );
        assert_eq!(redacted("not a url"), "<invalid url>");
    }

    #[tokio::test]
    async fn no_caller_reaches_loopback_link_local_or_metadata_addresses() {
        let f = fx().await;
        let s = f.with_names(&[
            ("lo.test", "127.0.0.1"),
            ("meta.test", "169.254.169.254"),
            ("alibaba.test", "100.100.100.200"),
        ]);
        let urls = [
            "http://127.0.0.1:9/x.png",
            "http://[::1]:9/x.png",
            "http://[::ffff:7f00:1]:9/x.png",
            "http://[64:ff9b::7f00:1]:9/x.png",
            "http://[64:ff9b::6464:64c8]/x.png",
            "http://169.254.169.254/x.png",
            "http://100.100.100.200/x.png",
            "http://[fd00:ec2::254]/x.png",
            "http://0.0.0.0:9/x.png",
            "http://224.0.0.1:9/x.png",
            "http://lo.test/x.png",
            "http://meta.test/x.png",
            "http://alibaba.test/x.png",
            &format!("{}/to-meta", f.base),
        ];
        for url in urls {
            // a live TV logo is the most permissive caller
            let err = s.download(url, true).await.unwrap_err();
            assert!(err.starts_with("address refused"), "{url}: {err}");
        }
    }

    #[tokio::test]
    async fn a_large_backdrop_does_not_wait_on_library_resizes() {
        let f = fx().await;
        let t = Target::media(1, Variant::Fanart);
        let url = f.serve("big.jpg", jpeg(1920, 1080));
        f.store.download_and_store(&url, &t).await.unwrap();
        let _library = f.store.cpu.acquire().await.unwrap();
        let made = tokio::time::timeout(Duration::from_secs(20), f.store.large(&t)).await;
        assert_eq!(made.ok(), Some(Some(true)));
    }

    #[tokio::test]
    async fn remote_resizes_decode_one_at_a_time() {
        let f = fx().await;
        let big = f.serve("big.jpg", jpeg(1000, 1500));
        let held = f.store.viewer_cpu.acquire().await.unwrap();
        let job = f.store.remote(&big, Size::Thumb);
        tokio::pin!(job);
        let wait = Duration::from_millis(300);
        let early = tokio::time::timeout(wait, &mut job).await;
        assert!(
            early.is_err(),
            "a resize ran while the decode permit was held"
        );
        drop(held);
        assert!(job.await.is_some());
    }

    #[tokio::test]
    async fn remote_art_is_sized_cached_and_bound_to_listed_hosts() {
        let f = fx().await;
        let width = |a: &Art| image::load_from_memory(&a.bytes).unwrap().width();
        let big = f.serve("big.jpg", jpeg(1000, 1500));
        let thumb = f.store.remote(&big, Size::Thumb).await.unwrap();
        assert_eq!((thumb.mime, width(&thumb)), ("image/jpeg", 342));
        f.store.remote(&big, Size::Thumb).await.unwrap();
        assert_eq!(f.hits(), 1);
        let full = f.store.remote(&big, Size::Full).await.unwrap();
        assert_eq!(&full.bytes[..], &jpeg(1000, 1500)[..]);

        let small = f.serve("small.jpg", jpeg(200, 300));
        let a = f.store.remote(&small, Size::Medium).await.unwrap();
        assert_eq!(&a.bytes[..], &jpeg(200, 300)[..]);
        let logo = f.serve("logo.png", png_rgba(1000, 400));
        let a = f.store.remote(&logo, Size::Medium).await.unwrap();
        assert_eq!((a.mime, width(&a)), ("image/png", 780));

        let tmdb = format!("http://image.tmdb.org:{}/t/p/w500/big.jpg", f.port());
        let a = f.store.remote(&tmdb, Size::Thumb).await.unwrap();
        assert_eq!(width(&a), 1000);
        assert!(
            f.mock
                .seen
                .lock_clean()
                .iter()
                .any(|p| p == "/t/p/w342/big.jpg")
        );

        let hits = f.hits();
        assert!(f.bare(&[]).remote(&big, Size::Thumb).await.is_none());
        assert_eq!(f.hits(), hits);
        let junk = f.serve("junk.jpg", b"not an image".to_vec());
        assert!(f.store.remote(&junk, Size::Full).await.is_none());
    }

    #[tokio::test]
    async fn artwork_comes_from_listed_hosts_at_public_addresses() {
        let f = fx().await;
        f.serve("poster.jpg", jpeg(300, 450));
        let s = f.bare(&[
            ("other.test", "93.184.216.35"),
            ("lan.test", "192.168.1.50"),
        ]);
        let port = f.port();
        let cdn = format!("http://cdn.test:{port}/f/poster.jpg");
        assert_eq!(
            s.download(&cdn, false).await.unwrap_err(),
            "host not allowed"
        );
        s.allow_hosts(
            "org.example",
            vec!["cdn.test".into(), "lan.test".into()],
            false,
            None,
        );
        assert!(s.download(&cdn, false).await.is_ok());
        s.forget_hosts("org.example");
        assert_eq!(
            s.download(&cdn, false).await.unwrap_err(),
            "host not allowed"
        );
        s.allow_hosts(
            "org.example",
            vec!["cdn.test".into(), "lan.test".into()],
            false,
            None,
        );
        let lan = format!("http://lan.test:{port}/f/poster.jpg");
        assert_eq!(
            s.download(&lan, false).await.unwrap_err(),
            "address refused: Address(\"private\", 192.168.1.50)"
        );
        // a redirect keeps to the list
        let hop = format!("http://cdn.test:{port}/to-other");
        assert_eq!(
            s.download(&hop, false).await.unwrap_err(),
            "host not allowed"
        );
        s.allow_hosts("org.example", vec!["archive.org".into()], false, None);
        assert!(s.listed("archive.org") && !s.listed("ia800.us.archive.org"));
        s.allow_hosts(
            "org.example.bundled",
            vec!["archive.org".into()],
            true,
            None,
        );
        for host in ["archive.org", "ia800.us.archive.org"] {
            assert!(s.listed(host), "{host}");
        }
        for host in ["notarchive.org", "evil.org", "archive.org.evil.org"] {
            assert!(!s.listed(host), "{host}");
        }
    }

    /// Serves `bytes` for every reference and counts the calls.
    struct Source {
        bytes: Vec<u8>,
        asked: Mutex<Vec<String>>,
    }

    impl ImageSource for Source {
        fn fetch_image<'a>(&'a self, r: &'a str) -> BoxFuture<'a, Result<Vec<u8>, String>> {
            self.asked.lock_clean().push(r.to_owned());
            Box::pin(async move { Ok(self.bytes.clone()) })
        }
    }

    fn source(bytes: Vec<u8>) -> Arc<Source> {
        Arc::new(Source {
            bytes,
            asked: Mutex::default(),
        })
    }

    #[tokio::test]
    async fn a_stamped_reference_is_stored_from_its_plugin_and_never_dialled() {
        let f = fx().await;
        let s = f.bare(&[]);
        let src = source(jpeg(300, 450));
        s.allow_hosts("org.example", vec![], false, Some(src.clone()));
        let url = image_ref::stamp("org.example", "plugin:poster/1").unwrap();
        let t = Target::media(1, Variant::Poster);
        let got = s.download_and_store(&url, &t).await.unwrap();
        assert_eq!(
            got,
            format!("/api/images/media/1/poster?v={}", hash8(&jpeg(300, 450)))
        );
        let side: Sidecar =
            serde_json::from_slice(&std::fs::read(f.root.join("media/1/poster.src.json")).unwrap())
                .unwrap();
        assert_eq!(side.url, url);
        s.download_and_store(&url, &t).await.unwrap();
        assert_eq!(
            src.asked.lock_clean().as_slice(),
            ["poster/1"],
            "a cache hit"
        );
        assert_eq!(f.hits(), 0);
        assert!(s.reference_bytes(&url).await.is_ok());
        assert!(
            s.reference_bytes(&format!("{}/f/x.jpg", f.base))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_reference_without_a_registered_source_fails_like_an_unlisted_host() {
        let f = fx().await;
        let s = f.bare(&[]);
        let url = image_ref::stamp("org.example", "plugin:p").unwrap();
        let refused = Err("host not allowed".to_owned());
        assert_eq!(s.download(&url, false).await, refused, "unknown plugin");
        s.allow_hosts("org.example", vec!["cdn.test".into()], false, None);
        assert_eq!(s.download(&url, false).await, refused, "no imageBytes");
        s.allow_hosts("org.example", vec![], false, Some(source(jpeg(8, 8))));
        assert!(s.download(&url, false).await.is_ok());
        assert_eq!(s.download(&url, true).await, refused, "a live TV logo");
        for unstamped in [
            "plugin:p",
            "PLUGIN://org.example/p",
            "plugin://org.example/%2Fp",
        ] {
            assert_eq!(s.download(unstamped, false).await, refused, "{unstamped}");
        }
        s.forget_hosts("org.example");
        assert_eq!(s.download(&url, false).await, refused, "forgotten");
    }

    #[tokio::test]
    async fn a_reference_over_the_cap_or_undecodable_is_not_stored() {
        let f = fx().await;
        let s = f.bare(&[]);
        let t = Target::media(1, Variant::Poster);
        let url = image_ref::stamp("org.example", "plugin:p").unwrap();
        s.allow_hosts(
            "org.example",
            vec![],
            false,
            Some(source(vec![0; MAX_DOWNLOAD_BYTES + 1])),
        );
        assert_eq!(
            s.download(&url, false).await.unwrap_err(),
            "response too large"
        );
        assert_eq!(s.download_and_store(&url, &t).await, None);
        s.allow_hosts(
            "org.example",
            vec![],
            false,
            Some(source(b"<html>".to_vec())),
        );
        assert_eq!(s.download_and_store(&url, &t).await, None);
        assert_eq!(
            s.reference_bytes(&url).await.unwrap_err(),
            "not a decodable image"
        );
        assert!(!f.root.join("media/1").exists());
    }

    #[tokio::test]
    async fn the_proxy_refuses_a_reference_even_on_a_host_named_like_the_plugin() {
        let f = fx().await;
        let s = f.bare(&[("org.example", "93.184.216.34")]);
        let src = source(jpeg(300, 450));
        s.allow_hosts(
            "org.example",
            vec!["org.example".into()],
            false,
            Some(src.clone()),
        );
        let url = image_ref::stamp("org.example", "plugin:p").unwrap();
        assert!(s.remote(&url, Size::Thumb).await.is_none());
        assert!(s.remote("plugin:p", Size::Thumb).await.is_none());
        assert!(src.asked.lock_clean().is_empty() && f.hits() == 0);
    }

    #[tokio::test]
    async fn a_live_tv_logo_may_sit_on_a_lan_host() {
        let f = fx().await;
        f.serve("logo.png", png_rgba(64, 64));
        let s = f.with_names(&[("tuner.lan", "192.168.1.50")]);
        let url = format!("http://tuner.lan:{}/f/logo.png", f.port());
        assert!(
            s.download_and_store(&url, &Target::livetv(1))
                .await
                .is_some()
        );
        assert!(
            s.download_and_store(&url, &Target::media(1, Variant::Logo))
                .await
                .is_none()
        );
    }
}
