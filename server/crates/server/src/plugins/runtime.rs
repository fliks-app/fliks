//! Wasm runtime: engine, instances, lanes, supervision (`plugins.md` rules 39-47).
use super::db::PluginDb;
use super::logs::{Logs, Pipe};
use super::outbound::Outbound;
use crate::events::uuid_v4;
use crate::net::guard::Net;
use crate::sync::MutexExt;
use fliks_domain::metadata::limiter::Priority;
use futures_util::future::BoxFuture;
use serde_json::Value as Json;
use sqlx::PgPool;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, Semaphore, watch};
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Engine, ResourceLimiter, Store, Trap, UpdateDeadline};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};
use wasmtime_wasi_http::{WasiHttpCtx, WasiHttpCtxView, WasiHttpView};

wasmtime::component::bindgen!({
    path: "../plugin-sdk/wit",
    world: "fliks:plugin/plugin",
    imports: { default: async },
    exports: { default: async },
    with: {
        "wasi:cli": wasmtime_wasi::p2::bindings::cli,
        "wasi:clocks": wasmtime_wasi::p2::bindings::clocks,
        "wasi:filesystem": wasmtime_wasi::p2::bindings::filesystem,
        "wasi:io": wasmtime_wasi::p2::bindings::io,
        "wasi:random": wasmtime_wasi::p2::bindings::random,
        "wasi:sockets": wasmtime_wasi::p2::bindings::sockets,
        "wasi:http": wasmtime_wasi_http::p2::bindings::http,
    },
    require_store_data_send: true,
});

/// The `full-provider` world, for the `metadata-provider`, `scene`, `lyrics-provider`, `image-provider`, `image-source`
/// `kind-finder` and `music-discovery` exports only: its other interfaces are the `plugin` world's.
mod provider_world {
    wasmtime::component::bindgen!({
        path: "../plugin-sdk/wit",
        world: "fliks:plugin/full-provider",
        imports: { default: async },
        exports: { default: async },
        with: {
            "fliks:plugin/types": super::fliks::plugin::types,
            "fliks:plugin/host": super::fliks::plugin::host,
            "fliks:plugin/db": super::fliks::plugin::db,
            "fliks:plugin/log": super::fliks::plugin::log,
            "fliks:plugin/notify": super::fliks::plugin::notify,
            "fliks:plugin/watched": super::fliks::plugin::watched,
            "fliks:plugin/ratings": super::fliks::plugin::ratings,
            "fliks:plugin/watchlist": super::fliks::plugin::watchlist,
            "fliks:plugin/health": super::fliks::plugin::health,
            "wasi:cli": wasmtime_wasi::p2::bindings::cli,
            "wasi:clocks": wasmtime_wasi::p2::bindings::clocks,
            "wasi:filesystem": wasmtime_wasi::p2::bindings::filesystem,
            "wasi:io": wasmtime_wasi::p2::bindings::io,
            "wasi:random": wasmtime_wasi::p2::bindings::random,
            "wasi:sockets": wasmtime_wasi::p2::bindings::sockets,
            "wasi:http": wasmtime_wasi_http::p2::bindings::http,
        },
        require_store_data_send: true,
    });
}

pub use fliks::plugin::db::{DbError, Param, RowSet, Value};
pub use fliks::plugin::types::{
    HealthReport, HostError, HttpRequest, HttpResponse, ManifestCheck, Principal,
};
pub use provider_world::exports::fliks::plugin::{
    image_provider as wit_images, image_source as wit_bytes, kind_finder as wit_kind_finder,
    lyrics_provider as wit_lyrics, metadata_provider as wit_provider,
    music_discovery as wit_discovery, scene as wit_scene,
};

/// The capabilities that make a provider export `music-discovery`.
pub const DISCOVERY: [&str; 4] = ["topTracks", "similarArtists", "trackPopularity", "trending"];

/// Whether the manifest's `provider` block declares `cap` under any kind.
fn declares(manifest: &Json, cap: &str) -> bool {
    manifest["provider"]["kinds"]
        .as_object()
        .into_iter()
        .flatten()
        .any(|(_, caps)| caps.as_array().is_some_and(|c| c.iter().any(|c| c == cap)))
}

/// Whether the manifest's `provider` block declares the `lyrics` capability under `album`.
fn has_lyrics(manifest: &Json) -> bool {
    manifest["provider"]["kinds"]["album"]
        .as_array()
        .is_some_and(|c| c.iter().any(|c| c == "lyrics"))
}

pub const EPOCH_TICK: Duration = Duration::from_millis(100);

#[derive(Clone, Debug)]
pub struct Deadlines {
    pub hello: Duration,
    pub start: Duration,
    pub short: Duration,
    pub health: Duration,
    pub event: Duration,
    pub http: Duration,
    pub pre_roll: Duration,
    pub job: Duration,
    pub scheduled: Duration,
    pub db_query: Duration,
    pub queue_wait: Duration,
}

impl Default for Deadlines {
    fn default() -> Self {
        let s = Duration::from_secs;
        Deadlines {
            hello: s(10),
            start: s(900),
            short: s(3),
            health: s(10),
            event: s(60),
            http: s(180),
            pre_roll: s(3),
            job: s(3600),
            scheduled: s(300),
            db_query: s(60),
            queue_wait: s(30),
        }
    }
}

#[derive(Clone)]
pub struct HostConfig {
    pub core_version: String,
    pub runtime_dir: PathBuf,
    pub pg: super::db::PgTarget,
    pub net: Arc<dyn Net>,
    pub deadlines: Deadlines,
    pub health_every: Duration,
    pub ladder: Vec<Duration>,
    pub breaker_crashes: usize,
    pub breaker_window: Duration,
    pub ladder_reset: Duration,
    pub lease_extra: Duration,
    pub idle_after: Duration,
    pub db_retry: Duration,
    /// Delays before a plugin that tripped the breaker registers again: first, then every.
    pub breaker_retry: (Duration, Duration),
    pub http_max: usize,
    pub http_queue: usize,
    pub task_max: usize,
    /// Listener ports of this server, which a plugin never reaches on loopback.
    pub own_ports: Arc<[u16]>,
    /// The image the compile child runs (`/proc/self/exe` in production).
    pub compiler: PathBuf,
    pub compile_kill: Duration,
    /// Directory of a shared compile cache keyed by wasm and engine; set by test harnesses only.
    pub compile_cache: Option<PathBuf>,
    /// A test seam for the SDK harness, which has no server image to start.
    #[cfg(feature = "test-seams")]
    pub compile_in_process: bool,
}

impl HostConfig {
    pub fn new(
        core_version: &str,
        runtime_dir: PathBuf,
        pg: super::db::PgTarget,
        net: Arc<dyn Net>,
    ) -> Self {
        HostConfig {
            core_version: core_version.into(),
            runtime_dir,
            pg,
            net,
            deadlines: Deadlines::default(),
            health_every: Duration::from_secs(15),
            ladder: [1, 2, 4, 8, 16, 30].map(Duration::from_secs).to_vec(),
            breaker_crashes: 6,
            breaker_window: Duration::from_secs(600),
            ladder_reset: Duration::from_secs(120),
            lease_extra: Duration::from_secs(60),
            idle_after: Duration::from_secs(600),
            db_retry: Duration::from_secs(30),
            breaker_retry: (Duration::from_secs(600), Duration::from_secs(1800)),
            http_max: 4,
            http_queue: 32,
            task_max: 2,
            own_ports: Arc::default(),
            compiler: super::compile::own_image(),
            compile_kill: Duration::from_secs(600),
            compile_cache: None,
            #[cfg(feature = "test-seams")]
            compile_in_process: false,
        }
    }
}

pub struct Env {
    pub engine: Engine,
    pub linker: Linker<Ctx>,
    pub cfg: HostConfig,
    pub core: PgPool,
    pub logs: Arc<Logs>,
    pub wake: Notify,
    pub app: OnceLock<crate::state::AppState>,
}

/// The one engine configuration of the server and the compile child.
pub fn engine_config() -> wasmtime::Config {
    let mut c = wasmtime::Config::new();
    c.wasm_component_model(true).epoch_interruption(true);
    c
}

pub fn engine() -> anyhow::Result<Engine> {
    let engine = Engine::new(&engine_config())?;
    let weak = engine.weak();
    std::thread::Builder::new()
        .name("wasm-epoch".into())
        .spawn(move || {
            while let Some(e) = weak.upgrade() {
                std::thread::sleep(EPOCH_TICK);
                e.increment_epoch();
            }
        })?;
    Ok(engine)
}

pub fn linker(engine: &Engine) -> anyhow::Result<Linker<Ctx>> {
    let mut l = Linker::new(engine);
    wasmtime_wasi::p2::add_to_linker_async(&mut l)?;
    wasmtime_wasi_http::p2::add_only_http_to_linker_async(&mut l)?;
    fliks::plugin::types::add_to_linker::<_, HasSelf<Ctx>>(&mut l, |c| c)?;
    fliks::plugin::host::add_to_linker::<_, HasSelf<Ctx>>(&mut l, |c| c)?;
    fliks::plugin::db::add_to_linker::<_, HasSelf<Ctx>>(&mut l, |c| c)?;
    fliks::plugin::log::add_to_linker::<_, HasSelf<Ctx>>(&mut l, |c| c)?;
    fliks::plugin::notify::add_to_linker::<_, HasSelf<Ctx>>(&mut l, |c| c)?;
    fliks::plugin::watched::add_to_linker::<_, HasSelf<Ctx>>(&mut l, |c| c)?;
    fliks::plugin::ratings::add_to_linker::<_, HasSelf<Ctx>>(&mut l, |c| c)?;
    fliks::plugin::watchlist::add_to_linker::<_, HasSelf<Ctx>>(&mut l, |c| c)?;
    fliks::plugin::health::add_to_linker::<_, HasSelf<Ctx>>(&mut l, |c| c)?;
    Ok(l)
}

/// Host call counters of rule 47 (latencies: the last 256).
#[derive(Default)]
pub struct CallStats {
    pub count: AtomicU64,
    pub failures: AtomicU64,
    latencies: Mutex<VecDeque<f64>>,
}

impl CallStats {
    pub fn record(&self, started: Instant, ok: bool) {
        self.count.fetch_add(1, Ordering::Relaxed);
        if !ok {
            self.failures.fetch_add(1, Ordering::Relaxed);
        }
        let mut l = self.latencies.lock_clean();
        if l.len() == 256 {
            l.pop_front();
        }
        l.push_back(started.elapsed().as_secs_f64() * 1000.0);
    }

    /// Nearest rank, rounded to 0.1 ms; `None` with no calls.
    pub fn p95(&self) -> Option<f64> {
        let mut v: Vec<f64> = self.latencies.lock_clean().iter().copied().collect();
        if v.is_empty() {
            return None;
        }
        v.sort_by(f64::total_cmp);
        let rank = ((0.95 * v.len() as f64).ceil() as usize)
            .saturating_sub(1)
            .min(v.len() - 1);
        Some((v[rank] * 10.0).round() / 10.0)
    }
}

/// What host imports see of their plugin.
pub struct Shared {
    pub id: Arc<str>,
    pub env: Arc<Env>,
    pub db: Option<Arc<PluginDb>>,
    /// The scopes granted at registration; they only change through a re-registration.
    pub scopes: Vec<String>,
    /// The manifest carries a `provider` block.
    pub provider: bool,
    /// Fliks defaults resolved for this plugin (`defaults.rs`), never served by a route.
    pub defaults: Vec<(String, String)>,
    /// Every key of the provider's `requires` resolves non-empty (`provider-plugins.md` rule 41).
    pub requires_ok: AtomicBool,
    /// One more than the config generation of the call that last answered `unauthorized`, 0 for none (rule 15).
    pub unauthorized: AtomicU64,
    /// Bumped by a stop: instances of an older generation trap at their next epoch tick.
    pub era: AtomicU64,
    pub stopped: Notify,
    pub mem_total: AtomicUsize,
    pub stats: CallStats,
    /// In-flight guest outbound requests of this plugin, across its instances.
    pub outbound: Arc<tokio::sync::Semaphore>,
    /// The outbound limiter of a plugin with a `provider` block.
    pub gate: Option<Arc<super::outbound::Gates>>,
}

impl Shared {
    /// The plugin holds `events:receive`, the grant to be handed every domain event.
    pub fn receives_events(&self) -> bool {
        self.scopes.iter().any(|s| s == "events:receive")
    }
}

pub struct Ctx {
    wasi: WasiCtx,
    http: WasiHttpCtx,
    table: ResourceTable,
    out: Outbound,
    pub sh: Arc<Shared>,
    pub deadline: Instant,
    era: u64,
    mem: usize,
    mem_max: usize,
    /// Set by a `db` call that failed `unavailable` during the current export.
    pub db_unavailable: bool,
    /// The plugin budget refused a memory growth: a capacity limit, not a guest fault.
    pub budget_refused: bool,
}

impl Ctx {
    /// The priority of the export about to run in this Store (`provider-plugins.md` rule 58).
    pub fn set_priority(&mut self, p: Priority) {
        self.out.priority = p;
    }

    /// The gate of the latest outbound request of the export in progress.
    pub fn last_gate(&self) -> Option<super::outbound::Last> {
        let own = self
            .out
            .last_refused
            .load(std::sync::atomic::Ordering::SeqCst);
        (!own).then(|| self.out.last.clone()).flatten()
    }

    /// Starts a provider export: no request of an earlier one counts.
    pub fn begin_provider_export(&mut self, p: Priority) {
        self.out.priority = p;
        self.out.last = None;
        self.out.queued = super::outbound::RATE_WAIT.try_with(Arc::clone).ok();
    }

    /// When the call in this Store is interrupted; the outbound hook never waits past it.
    pub fn set_deadline(&mut self, at: Instant) {
        self.deadline = at;
        self.out.deadline = at;
    }
}

impl WasiView for Ctx {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl WasiHttpView for Ctx {
    fn http(&mut self) -> WasiHttpCtxView<'_> {
        WasiHttpCtxView {
            ctx: &mut self.http,
            table: &mut self.table,
            hooks: &mut self.out,
        }
    }
}

impl ResourceLimiter for Ctx {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _: Option<usize>,
    ) -> wasmtime::Result<bool> {
        if desired > self.mem_max {
            wasmtime::bail!("memory limit of {} MiB exceeded", self.mem_max >> 20);
        }
        let total = self.sh.mem_total.load(Ordering::Relaxed);
        if over_plugin_budget(total, desired - current, self.mem_max) {
            self.budget_refused = true;
            wasmtime::bail!(
                "plugin memory budget of {} MiB exceeded",
                (self.mem_max * PLUGIN_MEM_FACTOR) >> 20
            );
        }
        self.mem += desired - current;
        self.sh
            .mem_total
            .fetch_add(desired - current, Ordering::Relaxed);
        Ok(true)
    }
    fn table_growing(
        &mut self,
        _: usize,
        desired: usize,
        _: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(desired <= 100_000)
    }
}

pub struct Inst {
    store: Store<Ctx>,
    guest: Plugin,
    /// The `metadata-provider` export of a provider's instance.
    prov: Option<wit_provider::Guest>,
    /// The optional `scene` export, of a provider that declares the capability.
    scene: Option<wit_scene::Guest>,
    /// The optional `lyrics-provider` export, of a provider that declares the capability.
    lyrics: Option<wit_lyrics::Guest>,
    /// The optional `image-provider` export, of a provider that declares the capability.
    images: Option<wit_images::Guest>,
    /// The optional `image-source` export, of a provider that declares `imageBytes`.
    bytes: Option<wit_bytes::Guest>,
    /// The optional `kind-finder` export, of a provider that declares `findByKind`.
    kind_finder: Option<wit_kind_finder::Guest>,
    /// The optional `music-discovery` export, of a provider that declares a discovery capability.
    discovery: Option<wit_discovery::Guest>,
    cfg_gen: u64,
}

impl Inst {
    pub fn provider(&mut self) -> (&wit_provider::Guest, &mut Store<Ctx>) {
        let prov = self.prov.as_ref().expect("a provider instance");
        (prov, &mut self.store)
    }

    pub fn scene(&mut self) -> (&wit_scene::Guest, &mut Store<Ctx>) {
        let scene = self.scene.as_ref().expect("a scene provider instance");
        (scene, &mut self.store)
    }

    pub fn lyrics(&mut self) -> (&wit_lyrics::Guest, &mut Store<Ctx>) {
        let lyrics = self.lyrics.as_ref().expect("a lyrics provider instance");
        (lyrics, &mut self.store)
    }

    pub fn images(&mut self) -> (&wit_images::Guest, &mut Store<Ctx>) {
        let images = self.images.as_ref().expect("an image provider instance");
        (images, &mut self.store)
    }

    pub fn image_source(&mut self) -> (&wit_bytes::Guest, &mut Store<Ctx>) {
        let bytes = self.bytes.as_ref().expect("an image source instance");
        (bytes, &mut self.store)
    }

    pub fn kind_finder(&mut self) -> (&wit_kind_finder::Guest, &mut Store<Ctx>) {
        let finder = self.kind_finder.as_ref().expect("a kind finder instance");
        (finder, &mut self.store)
    }

    pub fn discovery(&mut self) -> (&wit_discovery::Guest, &mut Store<Ctx>) {
        let d = self.discovery.as_ref().expect("a discovery instance");
        (d, &mut self.store)
    }
}

impl Drop for Inst {
    fn drop(&mut self) {
        let d = self.store.data();
        d.sh.mem_total.fetch_sub(d.mem, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CallError {
    /// Not ready, lane in backoff, queue full or waited too long, stopped: the proxy answers 503.
    Unavailable(String),
    /// The deadline passed; the instance was dropped and the crash counted.
    Timeout,
    /// A trap; the instance was dropped and the crash counted.
    Crashed(String),
    /// A job lane is already running (no-overlap guard).
    Busy,
    /// The guest answered `Err`: not a crash.
    Guest(String),
}

impl CallError {
    /// The lane had no room for the call: it can be asked again later.
    pub fn is_saturated(&self) -> bool {
        matches!(self, Self::Busy)
            || matches!(self, Self::Unavailable(m) if m == QUEUE_FULL || m == QUEUE_WAIT)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneKind {
    Core,
    Event,
    Http,
    Task,
    Job,
    Provider,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Stopped,
    Starting,
    Handshaking,
    Ready,
    Degraded,
    Crashed,
    Backoff,
    Failed,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Stopped => "stopped",
            State::Starting => "starting",
            State::Handshaking => "handshaking",
            State::Ready => "ready",
            State::Degraded => "degraded",
            State::Crashed => "crashed",
            State::Backoff => "backoff",
            State::Failed => "failed",
        }
    }
}

struct Sup {
    crashes: VecDeque<Instant>,
    ladder: usize,
    ready_since: Option<Instant>,
    misses: u32,
    message: String,
    /// `start` failed only because the database was unreachable.
    db_down: bool,
    /// A core instance is being created: a second crash must not start another.
    recreating: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Timings {
    pub compile: Duration,
    pub cache_hit: bool,
    pub first_hello: Duration,
    pub start: Duration,
}

pub struct PluginRt {
    pub sh: Arc<Shared>,
    pub timings: Mutex<Timings>,
    pub manifest: Json,
    pre: PluginPre<Ctx>,
    internal: bool,
    mem_max: usize,
    pub core: Lane,
    pub event: Lane,
    pub http: Lane,
    pub task: Lane,
    /// A plugin with a `provider` block only (`provider-plugins.md` rule 50).
    pub provider: Option<Lane>,
    provider_idx: Option<wit_provider::GuestIndices>,
    scene_idx: Option<wit_scene::GuestIndices>,
    lyrics_idx: Option<wit_lyrics::GuestIndices>,
    images_idx: Option<wit_images::GuestIndices>,
    bytes_idx: Option<wit_bytes::GuestIndices>,
    kind_finder_idx: Option<wit_kind_finder::GuestIndices>,
    discovery_idx: Option<wit_discovery::GuestIndices>,
    pub jobs: HashMap<String, Lane>,
    sup: Mutex<Sup>,
    state: watch::Sender<State>,
    ring: Mutex<VecDeque<(String, String)>>,
    ring_wake: Notify,
    pub event_drops: AtomicU64,
    cfg_gen: AtomicU64,
    cfg_keys: Mutex<Vec<String>>,
    pub restarts: AtomicU64,
}

#[derive(Debug)]
pub enum SpawnError {
    Mismatch(String),
    Failed(String),
    /// The plugin's memory budget refused the instance: no crash.
    Budget(String),
}

impl std::fmt::Display for SpawnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SpawnError::Mismatch(d) => write!(f, "manifest-mismatch: {d}"),
            SpawnError::Failed(d) | SpawnError::Budget(d) => write!(f, "spawn-failed: {d}"),
        }
    }
}

const RING: usize = 64;
/// `provider-plugins.md` rule 50.
const PROVIDER_INSTANCES: usize = 8;
const PROVIDER_QUEUE: usize = 64;
fn over_plugin_budget(total: usize, grow: usize, mem_max: usize) -> bool {
    total.saturating_add(grow) > mem_max.saturating_mul(PLUGIN_MEM_FACTOR)
}

/// All instances of a plugin together may hold this many times its `memoryMb`.
const PLUGIN_MEM_FACTOR: usize = 2;

fn call_fn<R: Send + 'static>(
    f: impl for<'a> FnOnce(&'a mut Inst) -> BoxFuture<'a, wasmtime::Result<R>> + Send + 'static,
) -> CallFn<R> {
    Box::new(f)
}

/// A component linked against this core's interface: the part of `PluginRt::new` that fails
/// when the plugin was built for another core.
pub struct Linked {
    pre: PluginPre<Ctx>,
    provider_idx: Option<wit_provider::GuestIndices>,
    scene_idx: Option<wit_scene::GuestIndices>,
    lyrics_idx: Option<wit_lyrics::GuestIndices>,
    images_idx: Option<wit_images::GuestIndices>,
    bytes_idx: Option<wit_bytes::GuestIndices>,
    kind_finder_idx: Option<wit_kind_finder::GuestIndices>,
    discovery_idx: Option<wit_discovery::GuestIndices>,
}

impl Linked {
    pub fn new(env: &Env, component: &Component, manifest: &Json) -> anyhow::Result<Self> {
        let provider = manifest.get("provider").is_some();
        let instance_pre = env.linker.instantiate_pre(component)?;
        let provider_idx = provider
            .then(|| wit_provider::GuestIndices::new(&instance_pre))
            .transpose()?;
        let scene_idx = (provider && declares(manifest, "scene"))
            .then(|| wit_scene::GuestIndices::new(&instance_pre))
            .transpose()?;
        let lyrics_idx = (provider && has_lyrics(manifest))
            .then(|| wit_lyrics::GuestIndices::new(&instance_pre))
            .transpose()?;
        let images_idx = (provider && declares(manifest, "images"))
            .then(|| wit_images::GuestIndices::new(&instance_pre))
            .transpose()?;
        let bytes_idx = (provider && declares(manifest, "imageBytes"))
            .then(|| wit_bytes::GuestIndices::new(&instance_pre))
            .transpose()?;
        let kind_finder_idx = (provider && declares(manifest, "findByKind"))
            .then(|| wit_kind_finder::GuestIndices::new(&instance_pre))
            .transpose()?;
        let discovery_idx = (provider && DISCOVERY.iter().any(|c| declares(manifest, c)))
            .then(|| wit_discovery::GuestIndices::new(&instance_pre))
            .transpose()?;
        Ok(Linked {
            pre: PluginPre::new(instance_pre)?,
            provider_idx,
            scene_idx,
            lyrics_idx,
            images_idx,
            bytes_idx,
            kind_finder_idx,
            discovery_idx,
        })
    }
}

impl PluginRt {
    /// The plugin holds the `network.internal` grant.
    pub fn is_internal(&self) -> bool {
        self.internal
    }

    pub fn new(sh: Arc<Shared>, manifest: Json, linked: Linked, internal: bool) -> Arc<Self> {
        let env = sh.env.clone();
        let Linked {
            pre,
            provider_idx,
            scene_idx,
            lyrics_idx,
            images_idx,
            bytes_idx,
            kind_finder_idx,
            discovery_idx,
        } = linked;
        let jobs = manifest["jobs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|j| j["name"].as_str())
            .map(|n| (n.to_owned(), Lane::new(LaneKind::Job, 1, 0)))
            .collect();
        let c = &env.cfg;
        Arc::new(PluginRt {
            mem_max: manifest["memoryMb"].as_f64().unwrap_or(64.0).max(1.0) as usize * (1 << 20),
            manifest,
            pre,
            internal,
            core: Lane::new(LaneKind::Core, 1, 32),
            event: Lane::new(LaneKind::Event, 1, 0),
            http: Lane::new(LaneKind::Http, c.http_max, c.http_queue),
            task: Lane::new(LaneKind::Task, c.task_max, 0),
            provider: provider_idx
                .is_some()
                .then(|| Lane::new(LaneKind::Provider, PROVIDER_INSTANCES, PROVIDER_QUEUE)),
            provider_idx,
            scene_idx,
            lyrics_idx,
            images_idx,
            bytes_idx,
            kind_finder_idx,
            discovery_idx,
            jobs,
            sup: Mutex::new(Sup {
                crashes: VecDeque::new(),
                ladder: 0,
                ready_since: None,
                misses: 0,
                message: String::new(),
                db_down: false,
                recreating: false,
            }),
            state: watch::channel(State::Stopped).0,
            ring: Mutex::new(VecDeque::new()),
            ring_wake: Notify::new(),
            event_drops: AtomicU64::new(0),
            cfg_gen: AtomicU64::new(0),
            cfg_keys: Mutex::new(Vec::new()),
            restarts: AtomicU64::new(0),
            timings: Mutex::default(),
            sh,
        })
    }

    pub fn state(&self) -> State {
        *self.state.borrow()
    }

    pub fn watch(&self) -> watch::Receiver<State> {
        self.state.subscribe()
    }

    /// The breaker message, else (in a down state) the stderr tail.
    pub fn message(&self) -> String {
        let m = self.sup.lock_clean().message.clone();
        if !m.is_empty() {
            return m;
        }
        if matches!(
            self.state(),
            State::Crashed | State::Backoff | State::Failed | State::Degraded
        ) {
            return self.sh.env.logs.tail(&self.sh.id);
        }
        String::new()
    }

    fn set_state(&self, s: State) {
        {
            let mut sup = self.sup.lock_clean();
            if s == State::Ready && sup.ready_since.is_none() {
                sup.ready_since = Some(Instant::now());
            } else if s != State::Ready && s != State::Degraded {
                sup.ready_since = None;
            }
        }
        self.state.send_replace(s);
        if s == State::Ready {
            self.ring_wake.notify_one();
            self.sh.env.wake.notify_one();
        }
    }

    fn lanes(&self) -> impl Iterator<Item = &Lane> {
        [&self.core, &self.event, &self.http, &self.task]
            .into_iter()
            .chain(&self.provider)
            .chain(self.jobs.values())
    }

    pub fn live_instances(&self) -> usize {
        self.lanes().map(|l| l.live.load(Ordering::SeqCst)).sum()
    }

    /// A fresh instance that passed `hello` and the manifest check.
    pub async fn instantiate(self: &Arc<Self>) -> Result<Inst, SpawnError> {
        let env = &self.sh.env;
        let id = self.sh.id.clone();
        let mut b = WasiCtxBuilder::new();
        b.stdout(Pipe {
            logs: env.logs.clone(),
            plugin: id.clone(),
            stderr: false,
        })
        .stderr(Pipe {
            logs: env.logs.clone(),
            plugin: id.clone(),
            stderr: true,
        })
        .allow_ip_name_lookup(false)
        .socket_addr_check(|_, _| Box::pin(async { false }));
        let data = data_dir(&env.cfg.runtime_dir, &id);
        match std::fs::create_dir_all(&data) {
            Ok(()) => {
                set_mode(&data, 0o700);
                b.preopened_dir(&data, "/data", FsPerms::ReadWrite)
                    .map_err(|e| SpawnError::Failed(e.to_string()))?;
            }
            Err(e) => tracing::warn!("plugin \"{id}\" starts without /data: {e}"),
        }
        let ctx = Ctx {
            wasi: b.build(),
            http: WasiHttpCtx::new(),
            table: ResourceTable::new(),
            out: Outbound {
                plugin_id: id.clone(),
                internal: self.internal,
                net: env.cfg.net.clone(),
                own_ports: env.cfg.own_ports.clone(),
                permits: self.sh.outbound.clone(),
                gate: self.sh.gate.clone(),
                last: None,
                priority: Priority::Background,
                deadline: Instant::now() + env.cfg.deadlines.hello,
                last_refused: Arc::default(),
                queued: None,
            },
            sh: self.sh.clone(),
            deadline: Instant::now() + env.cfg.deadlines.hello,
            era: self.sh.era.load(Ordering::SeqCst),
            mem: 0,
            mem_max: self.mem_max,
            db_unavailable: false,
            budget_refused: false,
        };
        let mut store = Store::new(&env.engine, ctx);
        store.limiter(|c| c);
        store.epoch_deadline_callback(|cx| {
            let d = cx.data();
            if Instant::now() >= d.deadline || d.sh.era.load(Ordering::SeqCst) != d.era {
                Err(Trap::Interrupt.into())
            } else {
                Ok(UpdateDeadline::Yield(1))
            }
        });
        store.set_epoch_deadline(1);
        let hello = env.cfg.deadlines.hello;
        let config = super::imports::config_for(&env.core, &id, &self.sh.defaults, None)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("plugin \"{id}\" starts with an empty config: {e}");
                vec![]
            });
        let fail = |e: String| SpawnError::Failed(e);
        let work = async {
            let (guest, prov, scene, lyrics, images, bytes, kind_finder, discovery) =
                match &self.provider_idx {
                    None => (
                        self.pre
                            .instantiate_async(&mut store)
                            .await
                            .map_err(|e| fail(format!("{e:?}")))?,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    ),
                    Some(idx) => {
                        let instance = self
                            .pre
                            .instance_pre()
                            .instantiate_async(&mut store)
                            .await
                            .map_err(|e| fail(format!("{e:?}")))?;
                        let guest = Plugin::new(&mut store, &instance)
                            .map_err(|e| fail(format!("{e:?}")))?;
                        let prov = idx
                            .load(&mut store, &instance)
                            .map_err(|e| fail(format!("{e:?}")))?;
                        let scene = self
                            .scene_idx
                            .as_ref()
                            .map(|i| i.load(&mut store, &instance))
                            .transpose()
                            .map_err(|e| fail(format!("{e:?}")))?;
                        let lyrics = self
                            .lyrics_idx
                            .as_ref()
                            .map(|i| i.load(&mut store, &instance))
                            .transpose()
                            .map_err(|e| fail(format!("{e:?}")))?;
                        let images = self
                            .images_idx
                            .as_ref()
                            .map(|i| i.load(&mut store, &instance))
                            .transpose()
                            .map_err(|e| fail(format!("{e:?}")))?;
                        let bytes = self
                            .bytes_idx
                            .as_ref()
                            .map(|i| i.load(&mut store, &instance))
                            .transpose()
                            .map_err(|e| fail(format!("{e:?}")))?;
                        let kind_finder = self
                            .kind_finder_idx
                            .as_ref()
                            .map(|i| i.load(&mut store, &instance))
                            .transpose()
                            .map_err(|e| fail(format!("{e:?}")))?;
                        let discovery = self
                            .discovery_idx
                            .as_ref()
                            .map(|i| i.load(&mut store, &instance))
                            .transpose()
                            .map_err(|e| fail(format!("{e:?}")))?;
                        (
                            guest,
                            Some(prov),
                            scene,
                            lyrics,
                            images,
                            bytes,
                            kind_finder,
                            discovery,
                        )
                    }
                };
            let check = guest
                .fliks_plugin_guest()
                .call_hello(&mut store, &env.cfg.core_version, &config)
                .await
                .map_err(|e| fail(format!("{e:?}")))?
                .map_err(fail)?;
            Ok::<_, SpawnError>((
                guest,
                prov,
                scene,
                lyrics,
                images,
                bytes,
                kind_finder,
                discovery,
                check,
            ))
        };
        let (guest, prov, scene, lyrics, images, bytes, kind_finder, discovery, check) =
            match tokio::time::timeout(hello, work).await {
                Ok(Ok(r)) => r,
                Ok(Err(SpawnError::Failed(m))) if store.data().budget_refused => {
                    return Err(SpawnError::Budget(m));
                }
                Ok(Err(e)) => return Err(e),
                Err(_) => return Err(fail("hello deadline".into())),
            };
        let m = &self.manifest;
        let mut bad = Vec::new();
        if m["id"].as_str() != Some(&check.id) {
            bad.push("id");
        }
        if m["version"].as_str() != Some(&check.version) {
            bad.push("version");
        }
        if m["pluginApi"].as_f64() != Some(check.plugin_api as f64) {
            bad.push("pluginApi");
        }
        if !bad.is_empty() {
            return Err(SpawnError::Mismatch(bad.join(", ")));
        }
        Ok(Inst {
            store,
            guest,
            prov,
            scene,
            lyrics,
            images,
            bytes,
            kind_finder,
            discovery,
            cfg_gen: self.cfg_gen.load(Ordering::SeqCst),
        })
    }

    /// First core instance and its `hello`, under the registration lock; `start` comes after.
    pub async fn hello(self: &Arc<Self>) -> Result<(), SpawnError> {
        self.set_state(State::Starting);
        self.spawn_loops();
        let t = Instant::now();
        self.set_state(State::Handshaking);
        match self.instantiate().await {
            Ok(inst) => {
                self.timings.lock_clean().first_hello = t.elapsed();
                self.core.put(inst);
                Ok(())
            }
            Err(SpawnError::Mismatch(d)) => {
                self.sup.lock_clean().message = format!("manifest-mismatch: {d}");
                self.set_state(State::Failed);
                self.drop_all();
                Err(SpawnError::Mismatch(d))
            }
            Err(e) => {
                self.crash(&self.core, &e.to_string());
                Ok(())
            }
        }
    }

    /// `start` in the background (rule 41); a caller watches the state for `ready`.
    pub fn spawn_start(self: &Arc<Self>) {
        if self.core.live.load(Ordering::SeqCst) == 0 {
            return;
        }
        let rt = self.clone();
        tokio::spawn(async move { rt.run_start().await });
    }
}

mod calls;
mod lane;
pub use lane::*;
mod supervision;

/// The host side of the guest's `/data`.
pub fn data_dir(runtime_dir: &std::path::Path, id: &str) -> PathBuf {
    runtime_dir.join("data").join(id)
}

pub fn set_mode(p: &std::path::Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    let _ = (p, mode);
}

#[cfg(test)]
mod tests {
    use super::over_plugin_budget;

    #[test]
    fn instances_share_a_budget_of_twice_the_declared_memory() {
        let mib = 1 << 20;
        assert!(!over_plugin_budget(64 * mib, 64 * mib, 64 * mib));
        assert!(over_plugin_budget(100 * mib, 64 * mib, 64 * mib));
    }
}
