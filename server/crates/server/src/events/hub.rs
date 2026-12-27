//! The SSE hub (`docs/spec/events-hub.md`): connection registry, audiences, polled
//! targets and attribution. Every method locks briefly and never awaits; the household hook runs unlocked.
use super::{
    Bus, DomainEvent, SseEvent,
    event::{RawEvent, RemoteAction, Screen},
};
use crate::sync::MutexExt;
use fliks_domain::js::now_ms;
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use std::{future::Future, pin::Pin};
use tokio::sync::{Notify, broadcast, mpsc, watch};

/// A polled target is present only while it keeps polling.
const POLLED_TARGET_TTL: Duration = Duration::from_secs(30);
/// An SSE target that sends keepalives is listed only while its last one is this fresh.
const SSE_SILENCE: Duration = Duration::from_secs(120);
/// A remote launch is claimed here and taken by the playback that starts a moment later.
const ATTRIBUTION_TTL: Duration = Duration::from_secs(60);
/// How long a `remote.command` lives from its send (its `expiresAt`).
pub const COMMAND_TTL_MS: i64 = 10_000;
/// How long a released face's event waits for the device's next web stream: the sender's ack budget,
/// past which it reports no response and may send again. A `load` waits for its own expiry.
const PARK_TTL_MS: i64 = 6_000;
/// Bounds a device that registers and never polls.
const POLLED_QUEUE_MAX: usize = 20;
const BUS_CAPACITY: usize = 4096;
/// Frames a stream may lag behind; past it the connection is closed and the client reconnects.
const CONN_QUEUE_MAX: usize = 1024;
/// Scoped frames waiting for their recipients; a frame past it is dropped with a warning.
const SCOPED_QUEUE_MAX: usize = 4096;

/// What a connection (or polled target) knows about itself; absent query params stay `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Identity {
    /// `deviceId#tabNonce`; empty counts as absent.
    pub target_id: Option<String>,
    pub form_factor: Option<String>,
    pub tv_platform: Option<String>,
    pub device_name: Option<String>,
    pub user_agent: Option<String>,
    /// `lang` query parameter: the language a `notification` event is rendered in.
    pub lang: Option<String>,
}

impl Identity {
    fn target(&self) -> Option<&str> {
        self.target_id.as_deref().filter(|t| !t.is_empty())
    }

    /// The device part of the target, without the tab nonce: a reload or a second tab is the same device.
    pub fn device_key(&self) -> Option<&str> {
        self.target().map(device_of)
    }
}

/// One row of the target registry; `connection_id` is `polled:<targetId>` for a polled target.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub connection_id: String,
    pub user_id: i32,
    pub identity: Identity,
    /// Epoch ms the target appeared.
    pub since: i64,
    /// What a polled target declared it applies (`remote.md` rule 21d); `None` means everything.
    pub actions: Option<Vec<String>>,
    pub screen: Option<TargetScreen>,
}

/// What a polled target said its screen is doing, and the address it said it from.
#[derive(Debug, Clone, PartialEq)]
pub struct TargetScreen {
    pub screen: Screen,
    pub ip: Option<IpAddr>,
}

impl Target {
    /// A TV app's party stream (`<device>#party`) carries a party, never a remote command.
    pub fn is_polled(&self) -> bool {
        self.connection_id.starts_with("polled:")
    }

    pub fn device_id(&self) -> &str {
        device_of(self.identity.target().unwrap_or_default())
    }

    pub fn is_remote(&self) -> bool {
        let tab = self.identity.target().and_then(|t| t.split_once('#'));
        tab.is_none_or(|(_, tab)| tab != "party")
    }
}

pub(super) enum Msg {
    Event(Arc<str>),
    Close,
}

struct Conn {
    user: i32,
    session: Option<i32>,
    identity: Identity,
    since: i64,
    seq: u64,
    tx: mpsc::Sender<Msg>,
    /// `None` until the client sends its first keepalive: one that never does is never silent.
    keepalive: Option<Instant>,
    /// The silence was announced to the owner's lists; cleared by the next keepalive.
    silence_announced: bool,
}

impl Conn {
    fn silent(&self, now: Instant) -> bool {
        self.keepalive
            .is_some_and(|at| now.saturating_duration_since(at) > SSE_SILENCE)
    }
}

struct Polled {
    identity: Identity,
    actions: Option<Vec<String>>,
    screen: Option<TargetScreen>,
    since: i64,
    seq: u64,
    queue: Vec<SseEvent>,
    last_poll: Instant,
    /// The held `commands` request; dropping it (newer poll, sign-out, removal) ends that request.
    waiter: Option<Waiter>,
}

struct Waiter {
    session: Option<i32>,
    notify: Arc<Notify>,
}

impl Drop for Waiter {
    fn drop(&mut self) {
        self.notify.notify_one();
    }
}

/// An event a released native face had not drained, and the epoch ms it stops being worth sending.
struct Parked {
    deadline: i64,
    event: SseEvent,
}

struct Claim {
    user: i32,
    media_file_id: i64,
    at: Instant,
}

#[derive(Default)]
struct Inner {
    conns: HashMap<String, Conn>,
    /// Keyed by owner and `polled:<targetId>`: another account cannot take a device over.
    polled: HashMap<(i32, String), Polled>,
    /// What released native faces left, per owner and device, for the device's next web stream.
    parked: HashMap<(i32, String), Vec<Parked>>,
    claims: HashMap<String, Claim>,
    seq: u64,
    /// Owners of targets evicted for a full queue, announced to their household once unlocked.
    evicted: Vec<i32>,
}

type FanOut = Arc<dyn Fn(&SseEvent, i32) + Send + Sync>;
type UsersHook = Arc<dyn Fn(&SseEvent, &[i32]) + Send + Sync>;

/// Who may receive a frame that names library content; resolved per recipient by the registered resolver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// Users whose `Visibility` allows this media.
    Media(i32),
    /// Users who may read the settings (the task list's audience).
    Settings,
    /// Users with `livetv.read`.
    LiveTv,
}

/// Narrows the connected users to those allowed `Scope`.
pub type Invalidate = Arc<dyn Fn() + Send + Sync>;

pub type ScopeResolver =
    Arc<dyn Fn(Scope, Vec<i32>) -> Pin<Box<dyn Future<Output = Vec<i32>> + Send>> + Send + Sync>;

/// Within a batch only the last `task.progress` of a command and scope survives; every other frame keeps its place.
fn coalesce(batch: Vec<(Scope, SseEvent)>) -> Vec<(Scope, SseEvent)> {
    let key = |(scope, ev): &(Scope, SseEvent)| match ev {
        SseEvent::TaskProgress { command, .. } => Some((*scope, command.clone())),
        _ => None,
    };
    let last: HashMap<_, _> = batch
        .iter()
        .enumerate()
        .filter_map(|(i, f)| key(f).map(|k| (k, i)))
        .collect();
    batch
        .into_iter()
        .enumerate()
        .filter(|(i, f)| key(f).is_none_or(|k| last[&k] == *i))
        .map(|(_, f)| f)
        .collect()
}

pub struct Shared {
    inner: Mutex<Inner>,
    scoped: Mutex<Option<mpsc::Sender<(Scope, SseEvent)>>>,
    invalidate_scopes: Mutex<Option<Invalidate>>,
    bus: broadcast::Sender<Arc<Bus>>,
    domain: broadcast::Sender<Arc<DomainEvent>>,
    fan_out: Mutex<Option<FanOut>>,
    to_users: Mutex<Option<UsersHook>>,
    down: watch::Sender<bool>,
}

#[derive(Clone)]
pub struct Hub(pub(super) Arc<Shared>);

enum Aud<'a> {
    All,
    Users(&'a [i32]),
    Conn(&'a str),
    /// One user's connections that declared this language (`None`: none declared).
    UserLang(i32, Option<&'a str>),
}

struct Out {
    json: Arc<str>,
    bus: Bus,
}

impl Out {
    fn sse(ev: SseEvent) -> Self {
        let json = serde_json::to_string(&ev).expect("typed event");
        #[cfg(any(debug_assertions, feature = "test-seams"))]
        crate::images::guard::deny_json(
            "an SSE event",
            &serde_json::from_str(&json).expect("json"),
        );
        Self {
            json: json.into(),
            bus: Bus::Sse(ev),
        }
    }
}

/// A live SSE stream: frames queue here until the response body drains them. Dropping it tears the
/// connection down (rule 15).
pub struct Connection {
    pub id: String,
    pub(super) rx: mpsc::Receiver<Msg>,
    _teardown: Teardown,
}

struct Teardown(Hub, String);

impl Drop for Teardown {
    fn drop(&mut self) {
        self.0.teardown(&self.1);
    }
}

pub(crate) fn uuid_v4() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("os rng");
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h = crate::hex(&b);
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

impl Hub {
    pub fn new() -> Self {
        Self(Arc::new(Shared {
            inner: Mutex::default(),
            scoped: Mutex::new(None),
            invalidate_scopes: Mutex::new(None),
            bus: broadcast::channel(BUS_CAPACITY).0,
            domain: broadcast::channel(BUS_CAPACITY).0,
            fan_out: Mutex::new(None),
            to_users: Mutex::new(None),
            down: watch::channel(false).0,
        }))
    }

    /// Every event of every kind, whatever its audience: the tests' feed, never a production subscriber's.
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Bus>> {
        self.0.bus.subscribe()
    }

    /// The domain events only, so a burst of UI frames never lags a business subscriber.
    /// At-most-once: a lagged receiver runs its reconcile (`events::listen`).
    pub fn subscribe_domain(&self) -> broadcast::Receiver<Arc<DomainEvent>> {
        self.0.domain.subscribe()
    }

    /// Closes every SSE stream and refuses new ones, so a graceful shutdown is not held open.
    pub fn shutdown(&self) {
        self.0.down.send_replace(true);
        for (_, c) in self.lock().conns.drain() {
            let _ = c.tx.try_send(Msg::Close);
        }
    }

    /// Set once by the remote module: widens `remote.state|targets_changed|stopped` sent through
    /// `emit_to_user` past their owner. It must use `emit_to_users`, which never calls it back.
    pub fn register_household_fan_out(&self, f: impl Fn(&SseEvent, i32) + Send + Sync + 'static) {
        *self.0.fan_out.lock_clean() = Some(Arc::new(f));
    }

    /// Set once by the push module: sees every event sent to a list of users, outside the hub lock;
    /// it must return at once.
    pub fn register_users_hook(&self, f: impl Fn(&SseEvent, &[i32]) + Send + Sync + 'static) {
        *self.0.to_users.lock_clean() = Some(Arc::new(f));
    }

    /// To every connection of `user`, once per declared language: `build` renders for that language.
    pub fn emit_to_user_langs(&self, user: i32, build: impl Fn(Option<&str>) -> SseEvent) {
        let mut langs: Vec<Option<String>> = vec![];
        for c in self.lock().conns.values().filter(|c| c.user == user) {
            if !langs.contains(&c.identity.lang) {
                langs.push(c.identity.lang.clone());
            }
        }
        for lang in langs {
            self.send(
                Aud::UserLang(user, lang.as_deref()),
                Out::sse(build(lang.as_deref())),
            );
        }
    }

    /// To every connection of every user.
    pub fn emit(&self, ev: SseEvent) {
        self.send(Aud::All, Out::sse(ev));
    }

    /// Set once at boot. Scoped frames queue here in emit order and a worker resolves their recipients,
    /// so a sync caller never awaits and frames never overtake each other. `invalidate` drops what the
    /// resolver caches (see `invalidate_scopes`).
    pub fn register_scope_resolver(&self, resolve: ScopeResolver, invalidate: Invalidate) {
        let (tx, mut rx) = mpsc::channel::<(Scope, SseEvent)>(SCOPED_QUEUE_MAX);
        *self.0.scoped.lock_clean() = Some(tx);
        *self.0.invalidate_scopes.lock_clean() = Some(invalidate);
        let hub = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            while let Some(first) = rx.recv().await {
                let Some(shared) = hub.upgrade() else { break };
                let hub = Hub(shared);
                let mut batch = vec![first];
                while let Ok(next) = rx.try_recv() {
                    batch.push(next);
                }
                for (scope, ev) in coalesce(batch) {
                    let allowed = resolve(scope, hub.connected_users()).await;
                    hub.emit_to_users(&allowed, ev);
                }
            }
        });
    }

    /// A grant, role, policy or library write: the resolver forgets what it cached about the recipients.
    pub fn invalidate_scopes(&self) {
        let invalidate = self.0.invalidate_scopes.lock_clean().clone();
        if let Some(invalidate) = invalidate {
            invalidate();
        }
    }

    /// To the connected users `scope` admits; dropped when no resolver is registered (fail closed)
    /// or the queue is full.
    pub fn emit_scoped(&self, scope: Scope, ev: SseEvent) {
        if let Some(tx) = &*self.0.scoped.lock_clean()
            && tx.try_send((scope, ev)).is_err()
        {
            tracing::warn!("Scoped event queue full or closed: frame dropped");
        }
    }

    /// A task frame: the viewers of its subject's media, else the settings readers.
    pub fn emit_task(&self, ev: SseEvent) {
        let scope = match &ev {
            SseEvent::TaskProgress {
                subject:
                    Some(super::Subject {
                        media_id: Some(id), ..
                    }),
                ..
            } => i32::try_from(*id).map_or(Scope::Settings, Scope::Media),
            _ => Scope::Settings,
        };
        self.emit_scoped(scope, ev);
    }

    /// To the settings readers, in order with the scoped frames of the same task.
    pub fn emit_admin(&self, ev: SseEvent) {
        if matches!(ev, SseEvent::TaskChanged {}) {
            self.emit_scoped(Scope::Settings, SseEvent::ActivityChanged {});
        }
        self.emit_scoped(Scope::Settings, ev);
    }

    pub fn connected_users(&self) -> Vec<i32> {
        let mut users: Vec<i32> = self.lock().conns.values().map(|c| c.user).collect();
        users.sort_unstable();
        users.dedup();
        users
    }

    pub fn emit_to_user(&self, user: i32, ev: SseEvent) {
        if matches!(ev, SseEvent::PlaylistChanged { .. }) {
            self.queue_for_polled(user, &ev);
        }
        let widened = ev.is_household_scoped().then(|| ev.clone());
        self.send(Aud::Users(&[user]), Out::sse(ev));
        if let Some(ev) = widened {
            self.fan_out(&ev, user);
        }
    }

    /// One waiting copy per polled target of `user`, in half the queue so commands keep room.
    fn queue_for_polled(&self, user: i32, ev: &SseEvent) {
        for ((owner, connection_id), p) in &mut self.lock().polled {
            let room = p.queue.len() < POLLED_QUEUE_MAX / 2;
            if *owner == user && room && !p.queue.contains(ev) {
                p.push(connection_id, ev.clone());
            }
        }
    }

    /// An empty list delivers to nobody.
    pub fn emit_to_users(&self, users: &[i32], ev: SseEvent) {
        self.send(Aud::Users(users), Out::sse(ev));
    }

    /// A plugin event (`type` is the full `plugin.<id>.<type>`); `None` broadcasts.
    pub fn emit_raw(&self, r#type: &str, payload: serde_json::Value, users: Option<&[i32]>) {
        debug_assert!(r#type.starts_with("plugin."), "core events are `SseEvent`s");
        let raw = RawEvent {
            r#type: r#type.to_owned(),
            payload,
        };
        let out = Out {
            json: serde_json::to_string(&raw).expect("json value").into(),
            bus: Bus::Raw(raw),
        };
        self.send(users.map_or(Aud::All, Aud::Users), out);
    }

    /// In-process only (rules 37-39); never reaches a browser.
    pub fn emit_domain(&self, ev: DomainEvent) {
        let _ = self.0.domain.send(Arc::new(ev.clone()));
        let _ = self.0.bus.send(Arc::new(Bus::Domain(ev)));
    }

    /// To exactly one connection or polled target of `owner`; false when it is gone or its queue is
    /// full. A caller must not fall back to `emit_to_user` for `remote.command`.
    pub fn emit_to_connection(&self, owner: i32, connection_id: &str, ev: SseEvent) -> bool {
        let mut g = self.lock();
        if let Some(p) = g.polled.get_mut(&(owner, connection_id.to_owned())) {
            return p.push(connection_id, ev);
        }
        if !g.conns.get(connection_id).is_some_and(|c| c.user == owner) {
            tracing::warn!(
                "Dropped {}: SSE connection {connection_id} is gone",
                name(&ev)
            );
            return false;
        }
        let delivered = self.dispatch(&mut g, Aud::Conn(connection_id), Out::sse(ev));
        drop(g);
        self.announce_evicted();
        delivered
    }

    /// Registers the connection and queues `sse.connected` (rule 9).
    pub fn connect(&self, user: i32, identity: Identity) -> Connection {
        self.connect_session(user, None, identity)
    }

    /// `connect` bound to the session that authenticated it, so revoking that session closes it.
    pub fn connect_session(
        &self,
        user: i32,
        session: Option<i32>,
        identity: Identity,
    ) -> Connection {
        let id = uuid_v4();
        let (tx, rx) = mpsc::channel(CONN_QUEUE_MAX);
        let has_target = identity.target().is_some();
        {
            let mut g = self.lock();
            if let Some(target) = identity.target() {
                let stale: Vec<String> = g
                    .conns
                    .iter()
                    .filter(|(_, c)| c.user == user && c.identity.target() == Some(target))
                    .map(|(id, _)| id.clone())
                    .collect();
                for sid in stale {
                    if let Some(c) = g.conns.remove(&sid) {
                        let _ = c.tx.try_send(Msg::Close);
                    }
                    tracing::info!("Evicted superseded connection for target {target}");
                }
                // Before registering, so the new stream does not receive its own announce.
                self.dispatch(
                    &mut g,
                    Aud::Users(&[user]),
                    Out::sse(SseEvent::RemoteTargetsChanged {}),
                );
            }
            g.seq += 1;
            let seq = g.seq;
            let connected = Out::sse(SseEvent::SseConnected {
                connection_id: id.clone(),
            });
            let _ = tx.try_send(Msg::Event(connected.json));
            let handover = identity
                .target()
                .filter(|t| !t.ends_with("#party"))
                .map(|t| (user, device_of(t).to_owned()));
            // A request accepted while shutting down would otherwise hold the graceful shutdown open.
            if *self.0.down.borrow() {
                let _ = tx.try_send(Msg::Close);
            } else {
                g.conns.insert(
                    id.clone(),
                    Conn {
                        user,
                        session,
                        identity,
                        since: now_ms(),
                        seq,
                        tx,
                        keepalive: None,
                        silence_announced: false,
                    },
                );
                sweep_parked(&mut g);
                for ev in handover.map_or_else(Vec::new, |k| take_parked(&mut g, &k)) {
                    self.dispatch(&mut g, Aud::Conn(&id), Out::sse(ev));
                }
            }
        }
        self.announce_evicted();
        if has_target {
            self.fan_out(&SseEvent::RemoteTargetsChanged {}, user);
        }
        Connection {
            _teardown: Teardown(self.clone(), id.clone()),
            id,
            rx,
        }
    }

    /// Every connection and polled target of the user, SSE and polled alike (account disabled or role
    /// changed). Each closed stream with a target announces itself like a normal teardown.
    pub fn drop_connections_for_user(&self, user: i32) {
        let mut announces = 0;
        let mut sse = 0;
        let polled;
        {
            let mut g = self.lock();
            let ids: Vec<String> = g
                .conns
                .iter()
                .filter(|(_, c)| c.user == user)
                .map(|(id, _)| id.clone())
                .collect();
            for id in ids {
                announces += self.close_locked(&mut g, &id) as usize;
                sse += 1;
            }
            g.parked.retain(|(owner, _), _| *owner != user);
            let before = g.polled.len();
            g.polled.retain(|(owner, _), _| *owner != user);
            polled = before - g.polled.len();
            if polled > 0 {
                self.dispatch(
                    &mut g,
                    Aud::Users(&[user]),
                    Out::sse(SseEvent::RemoteTargetsChanged {}),
                );
                announces += 1;
            }
        }
        if sse > 0 || polled > 0 {
            tracing::info!(
                "Dropped {sse} SSE connection(s) and {polled} polled target(s) for user {user}"
            );
        }
        self.announce_n(user, announces);
    }

    /// Every SSE connection opened under `session` (revoked, logged out or refresh token reused).
    pub fn drop_connections_for_session(&self, session: i32) {
        let mut users = Vec::new();
        {
            let mut g = self.lock();
            let ids: Vec<(String, i32)> = g
                .conns
                .iter()
                .filter(|(_, c)| c.session == Some(session))
                .map(|(id, c)| (id.clone(), c.user))
                .collect();
            for (id, user) in ids {
                users.push((user, self.close_locked(&mut g, &id) as usize));
            }
            for p in g.polled.values_mut() {
                if p.waiter
                    .as_ref()
                    .is_some_and(|w| w.session == Some(session))
                {
                    p.waiter = None;
                }
            }
        }
        for (user, n) in users {
            self.announce_n(user, n);
        }
    }

    /// Only the caller's own device (a plain logout); a miss is logged, not an error. Returns what a
    /// polled target had not drained yet.
    pub fn drop_connections_for_target(&self, user: i32, target_id: &str) -> Vec<SseEvent> {
        let pending = self.drop_target(user, target_id);
        self.lock()
            .parked
            .remove(&(user, device_of(target_id).to_owned()));
        pending
    }

    /// Closes the target's connections and returns what its polled queue had not drained.
    fn drop_target(&self, user: i32, target_id: &str) -> Vec<SseEvent> {
        let mut announces = 0;
        let (mut sse, mut polled) = (0, 0);
        let mut pending = vec![];
        {
            let mut g = self.lock();
            let ids: Vec<String> = g
                .conns
                .iter()
                .filter(|(_, c)| {
                    c.user == user && c.identity.target_id.as_deref() == Some(target_id)
                })
                .map(|(id, _)| id.clone())
                .collect();
            for id in ids {
                announces += self.close_locked(&mut g, &id) as usize;
                sse += 1;
            }
            if let Some(p) = g.polled.remove(&(user, format!("polled:{target_id}"))) {
                polled += 1;
                pending = p.queue;
                self.dispatch(
                    &mut g,
                    Aud::Users(&[user]),
                    Out::sse(SseEvent::RemoteTargetsChanged {}),
                );
                announces += 1;
            }
        }
        if sse + polled == 0 {
            tracing::warn!("Logout target scope: no connection for user {user} target {target_id}");
            return pending;
        }
        tracing::info!(
            "Dropped {} connection(s) for user {user} target {target_id}",
            sse + polled
        );
        self.announce_n(user, announces);
        pending
    }

    /// A native face handing its device back to the web layer: what it had not drained goes to the
    /// device's newest web stream, else waits for the next one until each event's own expiry.
    pub fn release_polled_target(&self, user: i32, target_id: &str) {
        let pending = self.drop_target(user, target_id);
        if pending.is_empty() {
            return;
        }
        {
            let mut g = self.lock();
            let now = now_ms();
            if let Some(conn) = newest_web_stream(&g, user, target_id) {
                for ev in pending.into_iter().filter(|e| park_deadline(e, now) > now) {
                    self.dispatch(&mut g, Aud::Conn(&conn), Out::sse(ev));
                }
            } else {
                sweep_parked(&mut g);
                g.parked
                    .entry((user, device_of(target_id).to_owned()))
                    .or_default()
                    .extend(pending.into_iter().map(|event| Parked {
                        deadline: park_deadline(&event, now),
                        event,
                    }));
            }
        }
        self.announce_evicted();
    }

    pub fn has_connection(&self, connection_id: &str) -> bool {
        self.lock().conns.contains_key(connection_id)
    }

    /// What the SSE connection or polled target `connection_id` of `user` knows about itself.
    pub fn identity_for(&self, user: i32, connection_id: Option<&str>) -> Option<Identity> {
        let id = connection_id?;
        let g = self.lock();
        g.conns
            .get(id)
            .filter(|c| c.user == user)
            .map(|c| c.identity.clone())
            .or_else(|| {
                g.polled
                    .iter()
                    .find(|((u, key), _)| *u == user && key == id)
                    .map(|(_, p)| p.identity.clone())
            })
    }

    /// Targets owned by `user`, newest first.
    pub fn list_for_user(&self, user: i32) -> Vec<Target> {
        self.collect(Some(user), Instant::now())
    }

    /// Every target whichever account owns it (admin listing).
    pub fn list_all(&self) -> Vec<Target> {
        self.collect(None, Instant::now())
    }

    fn collect(&self, owner: Option<i32>, now: Instant) -> Vec<Target> {
        let mut expired = vec![];
        let mut rows = vec![];
        {
            let mut g = self.lock();
            let mut newly_silent = vec![];
            for c in g.conns.values_mut() {
                if c.silent(now) && !c.silence_announced {
                    c.silence_announced = true;
                    newly_silent.push(c.user);
                }
            }
            for user in newly_silent {
                self.dispatch(
                    &mut g,
                    Aud::Users(&[user]),
                    Out::sse(SseEvent::RemoteTargetsChanged {}),
                );
                expired.push(user);
            }
            let mut conns: Vec<_> = g
                .conns
                .iter()
                .filter(|(_, c)| {
                    owner.is_none_or(|u| c.user == u)
                        && c.identity.target().is_some()
                        && !c.silent(now)
                })
                .map(|(id, c)| (c.seq, id.clone(), c.user, c.identity.clone(), c.since))
                .collect();
            conns.sort_by_key(|r| r.0);
            rows.extend(
                conns
                    .into_iter()
                    .map(|(_, id, user_id, identity, since)| Target {
                        connection_id: id,
                        user_id,
                        identity,
                        since,
                        actions: None,
                        screen: None,
                    }),
            );
            let mut keys: Vec<_> = g.polled.iter().map(|(k, p)| (p.seq, k.clone())).collect();
            keys.sort();
            for (_, key) in keys {
                let p = &g.polled[&key];
                let user = key.0;
                if now.saturating_duration_since(p.last_poll) > POLLED_TARGET_TTL {
                    tracing::info!(
                        "Polled target {} stopped polling",
                        p.identity.target_id.as_deref().unwrap_or_default()
                    );
                    g.polled.remove(&key);
                    self.dispatch(
                        &mut g,
                        Aud::Users(&[user]),
                        Out::sse(SseEvent::RemoteTargetsChanged {}),
                    );
                    expired.push(user);
                    continue;
                }
                if owner.is_none_or(|u| user == u) && p.identity.target().is_some() {
                    rows.push(Target {
                        connection_id: key.1,
                        user_id: user,
                        identity: p.identity.clone(),
                        since: p.since,
                        actions: p.actions.clone(),
                        screen: p.screen.clone(),
                    });
                }
            }
        }
        for user in expired {
            self.fan_out(&SseEvent::RemoteTargetsChanged {}, user);
        }
        // A registered native face speaks for its device: the device's SSE streams are hidden.
        let faces: Vec<(i32, String)> = rows
            .iter()
            .filter(|t| t.is_polled())
            .map(|t| (t.user_id, t.device_id().to_owned()))
            .collect();
        rows.retain(|t| {
            t.is_polled()
                || !t.is_remote()
                || !faces.contains(&(t.user_id, t.device_id().to_owned()))
        });
        rows.sort_by_key(|t| std::cmp::Reverse(t.since));
        rows
    }

    /// The registered native face of `user`'s device, if any.
    pub fn native_face(&self, user: i32, device: &str) -> Option<Target> {
        self.list_for_user(user)
            .into_iter()
            .find(|t| t.is_polled() && t.device_id() == device)
    }

    /// The newest connection of `user` with this target, else the other half of the device (a native
    /// face and its web layer are one owner, `session.md` rule 6); scoping to the user is the
    /// authorization.
    pub fn resolve_target(&self, user: i32, target_id: &str) -> Option<String> {
        let rows = self.list_for_user(user);
        let mut matches: Vec<_> = rows
            .iter()
            .filter(|t| t.is_remote() && t.identity.target_id.as_deref() == Some(target_id))
            .collect();
        if matches.is_empty() {
            let device = device_of(target_id);
            let face = target_id.ends_with("#native");
            matches = rows
                .iter()
                .filter(|t| t.device_id() == device && t.is_remote() && t.is_polled() != face)
                .collect();
        }
        if matches.len() > 1 {
            tracing::warn!(
                "Target {target_id} maps to {} live connections for user {user}: using the newest",
                matches.len()
            );
        }
        matches.into_iter().next().map(|t| t.connection_id.clone())
    }

    /// A client's proof of life for its SSE stream; false for another account's or an unknown connection.
    pub fn keepalive(&self, user: i32, connection_id: &str) -> bool {
        let back = {
            let mut g = self.lock();
            let Some(c) = g.conns.get_mut(connection_id).filter(|c| c.user == user) else {
                return false;
            };
            let was_silent = c.keepalive.is_some_and(|at| at.elapsed() > SSE_SILENCE);
            c.keepalive = Some(Instant::now());
            c.silence_announced = false;
            was_silent
        };
        if back {
            self.emit_to_user(user, SseEvent::RemoteTargetsChanged {});
        }
        true
    }

    /// For a client that cannot hold an SSE stream (the native TV app); the key doubles as its connection id.
    pub fn register_polled_target(
        &self,
        user: i32,
        identity: Identity,
        actions: Option<Vec<String>>,
    ) {
        let Some(target) = identity.target_id.clone().filter(|t| !t.is_empty()) else {
            tracing::warn!("Refused a polled-target registration with no target id (user {user})");
            return;
        };
        let key = (user, format!("polled:{target}"));
        let changed = {
            let mut g = self.lock();
            let existing = g.polled.remove(&key);
            let changed = existing.as_ref().is_none_or(|p| p.actions != actions);
            let (since, seq, queue, waiter, screen) = match existing {
                Some(p) => (p.since, p.seq, p.queue, p.waiter, p.screen),
                None => {
                    g.seq += 1;
                    (now_ms(), g.seq, vec![], None, None)
                }
            };
            g.polled.insert(
                key,
                Polled {
                    identity,
                    actions,
                    screen,
                    since,
                    seq,
                    queue,
                    waiter,
                    last_poll: Instant::now(),
                },
            );
            changed
        };
        if changed {
            self.emit_to_user(user, SseEvent::RemoteTargetsChanged {});
        }
    }

    /// What the owner's polled target shows, announced to its owner when it changed; false for an
    /// unknown target or another owner.
    pub fn set_screen(&self, user: i32, target_id: &str, said: TargetScreen) -> bool {
        let screen = said.screen.clone();
        let changed = {
            let mut g = self.lock();
            let Some(p) = g.polled.get_mut(&(user, format!("polled:{target_id}"))) else {
                return false;
            };
            let before = p.screen.replace(said);
            before.is_none_or(|b| b.screen != screen)
        };
        if changed {
            self.emit_to_user(
                user,
                SseEvent::RemoteScreen {
                    target_id: target_id.to_owned(),
                    screen,
                },
            );
        }
        true
    }

    /// The pending events minus the commands past their `expires_at` on the server clock, each at
    /// most once; `None` for an unknown target or another owner.
    pub fn drain_commands(&self, user: i32, target_id: &str) -> Option<Vec<SseEvent>> {
        let mut g = self.lock();
        let p = g.polled.get_mut(&(user, format!("polled:{target_id}")))?;
        Some(drain(p))
    }

    /// `drain_commands`, held until there is something or `wait` is up. Nothing is drained across an
    /// await, so a dropped request loses no command.
    pub async fn wait_commands(
        &self,
        user: i32,
        session: Option<i32>,
        target_id: &str,
        wait: Duration,
    ) -> Option<Vec<SseEvent>> {
        let key = (user, format!("polled:{target_id}"));
        let notify = Arc::new(Notify::new());
        self.lock().polled.get_mut(&key)?.waiter = Some(Waiter {
            session,
            notify: notify.clone(),
        });
        let mut down = self.0.down.subscribe();
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            {
                let mut g = self.lock();
                let Some(p) = g.polled.get_mut(&key) else {
                    return Some(vec![]);
                };
                if !p
                    .waiter
                    .as_ref()
                    .is_some_and(|w| Arc::ptr_eq(&w.notify, &notify))
                {
                    p.last_poll = Instant::now();
                    return Some(vec![]);
                }
                let events = drain(p);
                if !events.is_empty() || *down.borrow() || tokio::time::Instant::now() >= deadline {
                    return Some(events);
                }
            }
            tokio::select! {
                _ = notify.notified() => {}
                _ = tokio::time::sleep_until(deadline) => {}
                _ = down.changed() => {}
            }
        }
    }

    /// `user` started this file on `target_id` from elsewhere; one claim per target.
    pub fn claim_attribution(&self, target_id: &str, user: i32, media_file_id: i64) {
        tracing::debug!("User {user} claims file {media_file_id} on {target_id}");
        self.lock().claims.insert(
            target_id.to_owned(),
            Claim {
                user,
                media_file_id,
                at: Instant::now(),
            },
        );
    }

    /// The claim is consumed by any read; it only counts when fresh and for the same file.
    pub fn take_attribution(&self, target_id: Option<&str>, media_file_id: i64) -> Option<i32> {
        self.take_attribution_at(target_id, media_file_id, Instant::now())
    }

    fn take_attribution_at(
        &self,
        target_id: Option<&str>,
        media_file_id: i64,
        now: Instant,
    ) -> Option<i32> {
        let claim = self.lock().claims.remove(target_id?)?;
        (now.saturating_duration_since(claim.at) <= ATTRIBUTION_TTL
            && claim.media_file_id == media_file_id)
            .then_some(claim.user)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.inner.lock_clean()
    }

    fn send(&self, aud: Aud<'_>, out: Out) {
        if let (Aud::Users(users), Bus::Sse(ev)) = (&aud, &out.bus) {
            let hook = self.0.to_users.lock_clean().clone();
            if let Some(hook) = hook {
                hook(ev, users);
            }
        }
        {
            let mut g = self.lock();
            self.dispatch(&mut g, aud, out);
        }
        self.announce_evicted();
    }

    fn announce_evicted(&self) {
        let users = std::mem::take(&mut self.lock().evicted);
        for user in users {
            self.fan_out(&SseEvent::RemoteTargetsChanged {}, user);
        }
    }

    /// The single funnel of every emit: delivers, then feeds the in-process bus. For an `Aud::Conn`
    /// it says whether that connection accepted the frame; a full queue closes it.
    fn dispatch(&self, inner: &mut Inner, aud: Aud<'_>, out: Out) -> bool {
        let mut full = vec![];
        let mut accepted = false;
        for (id, c) in &inner.conns {
            let to_it = match &aud {
                Aud::All => true,
                Aud::Users(users) => users.contains(&c.user),
                Aud::Conn(only) => only == id,
                Aud::UserLang(user, lang) => c.user == *user && c.identity.lang.as_deref() == *lang,
            };
            if to_it {
                if c.tx.try_send(Msg::Event(out.json.clone())).is_err() {
                    full.push(id.clone());
                } else {
                    accepted = true;
                }
            }
        }
        let _ = self.0.bus.send(Arc::new(out.bus));
        for id in full {
            tracing::warn!("Closing SSE connection {id}: its queue is full");
            let user = inner.conns.get(&id).map(|c| c.user);
            if let Some(user) = user.filter(|_| self.close_locked(inner, &id)) {
                inner.evicted.push(user);
            }
        }
        accepted
    }

    fn fan_out(&self, ev: &SseEvent, owner: i32) {
        let hook = self.0.fan_out.lock_clean().clone();
        if let Some(hook) = hook {
            hook(ev, owner);
        }
    }

    fn announce_n(&self, user: i32, n: usize) {
        for _ in 0..n {
            self.fan_out(&SseEvent::RemoteTargetsChanged {}, user);
        }
    }

    /// Removes the connection, ends its stream and announces it when it was a target; true if announced.
    fn close_locked(&self, inner: &mut Inner, id: &str) -> bool {
        let Some(c) = inner.conns.remove(id) else {
            return false;
        };
        let _ = c.tx.try_send(Msg::Close);
        let had_target = c.identity.target().is_some();
        if had_target {
            self.dispatch(
                inner,
                Aud::Users(&[c.user]),
                Out::sse(SseEvent::RemoteTargetsChanged {}),
            );
        }
        had_target
    }

    /// Runs when the client's stream ends. An evicted or dropped connection is already gone and says nothing.
    fn teardown(&self, id: &str) {
        let user = {
            let mut g = self.lock();
            let user = g.conns.get(id).map(|c| c.user);
            user.filter(|_| self.close_locked(&mut g, id))
        };
        if let Some(user) = user {
            self.fan_out(&SseEvent::RemoteTargetsChanged {}, user);
        }
    }
}

fn device_of(target_id: &str) -> &str {
    target_id.split('#').next().unwrap_or_default()
}

/// What a released face left for this device that has not expired yet.
fn take_parked(inner: &mut Inner, key: &(i32, String)) -> Vec<SseEvent> {
    let now = now_ms();
    let (live, late): (Vec<_>, Vec<_>) = inner
        .parked
        .remove(key)
        .unwrap_or_default()
        .into_iter()
        .partition(|p| p.deadline > now);
    if !late.is_empty() {
        tracing::warn!(
            "Dropped {} pending event(s) of {}: no web stream took over in time",
            late.len(),
            key.1
        );
    }
    live.into_iter().map(|p| p.event).collect()
}

impl Polled {
    /// Queues and wakes a held `commands` request; false when the queue is full.
    fn push(&mut self, connection_id: &str, ev: SseEvent) -> bool {
        if self.queue.len() >= POLLED_QUEUE_MAX {
            tracing::warn!(
                "Dropped {}: queue full for polled target {connection_id}",
                name(&ev)
            );
            return false;
        }
        self.queue.push(ev);
        if let Some(w) = &self.waiter {
            w.notify.notify_one();
        }
        true
    }
}

fn drain(p: &mut Polled) -> Vec<SseEvent> {
    p.last_poll = Instant::now();
    let now = now_ms();
    std::mem::take(&mut p.queue)
        .into_iter()
        .filter(|ev| !is_expired_command(ev, now))
        .collect()
}

fn is_expired_command(ev: &SseEvent, now: i64) -> bool {
    matches!(ev, SseEvent::RemoteCommand { expires_at, .. } if *expires_at <= now)
}

/// A `load` is worth sending until its own `expiresAt`; any other command or event only until the
/// sender's ack budget has run out, counted from the send for a command.
fn park_deadline(ev: &SseEvent, now: i64) -> i64 {
    match ev {
        SseEvent::RemoteCommand {
            action: RemoteAction::Load,
            expires_at,
            ..
        } => *expires_at,
        SseEvent::RemoteCommand { expires_at, .. } => *expires_at - COMMAND_TTL_MS + PARK_TTL_MS,
        _ => now + PARK_TTL_MS,
    }
}

/// Parked events past their deadline are dropped, so a device that never reconnects leaves nothing.
fn sweep_parked(inner: &mut Inner) {
    let now = now_ms();
    inner.parked.retain(|_, events| {
        events.retain(|p| p.deadline > now);
        !events.is_empty()
    });
}

/// The newest live web stream of the device of `target_id`, else the newest silent one: a frozen
/// WebView resumes its keepalive once foregrounded, and what it is sent waits in its queue.
fn newest_web_stream(inner: &Inner, user: i32, target_id: &str) -> Option<String> {
    let device = device_of(target_id);
    let now = Instant::now();
    inner
        .conns
        .iter()
        .filter(|(_, c)| {
            c.user == user
                && c.identity
                    .target()
                    .is_some_and(|t| device_of(t) == device && !t.ends_with("#party"))
        })
        .max_by_key(|(_, c)| (!c.silent(now), c.seq))
        .map(|(id, _)| id.clone())
}

fn name(ev: &SseEvent) -> String {
    serde_json::to_value(ev)
        .ok()
        .and_then(|v| v["type"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn at(device: &str) -> Identity {
        Identity {
            target_id: Some(device.into()),
            ..Identity::default()
        }
    }

    /// Queued messages as event types, `<close>` for the end marker.
    fn got(c: &mut Connection) -> Vec<String> {
        let mut out = vec![];
        while let Ok(m) = c.rx.try_recv() {
            out.push(match m {
                Msg::Close => "<close>".into(),
                Msg::Event(j) => serde_json::from_str::<serde_json::Value>(&j).unwrap()["type"]
                    .as_str()
                    .unwrap()
                    .into(),
            });
        }
        out
    }

    const CHANGED: &str = "remote.targets_changed";

    #[test]
    fn connect_sends_connected_and_announces_to_the_others_only() {
        let hub = Hub::new();
        let mut other = hub.connect(1, Identity::default());
        let _ = got(&mut other);
        let mut c = hub.connect(1, at("d1#a"));
        assert_eq!(got(&mut c), ["sse.connected"]);
        assert_eq!(got(&mut other), [CHANGED]);
        hub.emit(SseEvent::QueueUpdated {});
        assert_eq!(got(&mut c), ["queue.updated"]);
    }

    #[test]
    fn a_party_stream_is_never_a_remote_target() {
        let hub = Hub::new();
        let _tv = hub.connect(1, at("tv#party"));
        let _web = hub.connect(1, at("tv#ab12cd34"));
        let remote: Vec<_> = hub
            .list_for_user(1)
            .into_iter()
            .filter(Target::is_remote)
            .map(|t| t.identity.target_id.unwrap())
            .collect();
        assert_eq!(remote, ["tv#ab12cd34"]);
        assert!(hub.resolve_target(1, "tv#party").is_none());
    }

    #[test]
    fn audiences_filter_by_user_and_connection() {
        let hub = Hub::new();
        let (mut a, mut b) = (
            hub.connect(1, Identity::default()),
            hub.connect(2, Identity::default()),
        );
        let (ida, _) = (a.id.clone(), got(&mut a));
        let _ = got(&mut b);
        hub.emit_to_user(1, SseEvent::QueueUpdated {});
        hub.emit_to_users(&[], SseEvent::StalledRemoved { title: "t".into() });
        hub.emit_to_users(&[1, 2], SseEvent::CommandStarted { name: "n".into() });
        hub.emit_raw("plugin.x.y", serde_json::json!({"k": 1}), Some(&[2]));
        assert!(hub.emit_to_connection(1, &ida, SseEvent::ActivityChanged {}));
        assert!(!hub.emit_to_connection(2, &ida, SseEvent::ActivityChanged {}));
        assert!(!hub.emit_to_connection(1, "nope", SseEvent::ActivityChanged {}));
        hub.emit(SseEvent::SeerrImportStarted {});
        assert_eq!(
            got(&mut a),
            [
                "queue.updated",
                "command.started",
                "activity.changed",
                "seerr.import.started"
            ]
        );
        assert_eq!(
            got(&mut b),
            ["command.started", "plugin.x.y", "seerr.import.started"]
        );
    }

    #[tokio::test]
    async fn the_bus_sees_every_event_whatever_its_audience() {
        let hub = Hub::new();
        let mut rx = hub.subscribe();
        let c = hub.connect(1, Identity::default());
        hub.emit_to_users(&[], SseEvent::QueueUpdated {});
        hub.emit_to_connection(1, &c.id, SseEvent::ActivityChanged {});
        hub.emit_domain(super::super::DomainEvent::SettingsChanged { key: "k".into() });
        let kinds: Vec<_> = (0..3)
            .map(|_| match &*rx.try_recv().unwrap() {
                Bus::Sse(_) => "sse",
                Bus::Raw(_) => "raw",
                Bus::Domain(_) => "domain",
            })
            .collect();
        assert_eq!(kinds, ["sse", "sse", "domain"]);
    }

    #[tokio::test]
    async fn the_domain_feed_is_not_lagged_by_a_burst_of_frames() {
        let hub = Hub::new();
        let mut rx = hub.subscribe_domain();
        for _ in 0..BUS_CAPACITY + 10 {
            hub.emit(SseEvent::QueueUpdated {});
        }
        hub.emit_domain(DomainEvent::SettingsChanged { key: "k".into() });
        assert_eq!(
            *rx.try_recv().unwrap(),
            DomainEvent::SettingsChanged { key: "k".into() }
        );
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_connection_that_stops_draining_is_closed_and_announced() {
        let hub = Hub::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let n = calls.clone();
        hub.register_household_fan_out(move |_, _| {
            n.fetch_add(1, Ordering::SeqCst);
        });
        let mut watcher = hub.connect(1, Identity::default());
        let mut tv = hub.connect(1, at("tv#a"));
        let _ = got(&mut watcher);
        let calls_before = calls.load(Ordering::SeqCst);
        for _ in 0..CONN_QUEUE_MAX {
            hub.emit_to_connection(1, &tv.id, SseEvent::QueueUpdated {});
        }
        assert!(!hub.has_connection(&tv.id));
        assert_eq!(got(&mut watcher), [CHANGED]);
        assert_eq!(calls.load(Ordering::SeqCst), calls_before + 1);
        assert_eq!(got(&mut tv).len(), CONN_QUEUE_MAX);
    }

    #[test]
    fn a_superseded_connection_is_closed_and_leaves_the_registry_quietly() {
        let hub = Hub::new();
        let mut old = hub.connect(1, at("d#a"));
        let mut tab = hub.connect(1, at("d#b"));
        let mut other_user = hub.connect(2, at("d#a"));
        let _ = (got(&mut old), got(&mut tab), got(&mut other_user));
        let new = hub.connect(1, at("d#a"));
        assert_eq!(got(&mut old), ["<close>"]);
        assert_eq!(got(&mut tab), [CHANGED]);
        assert!(got(&mut other_user).is_empty());
        assert!(!hub.has_connection(&old.id) && hub.has_connection(&new.id));
        drop(old);
        assert!(got(&mut tab).is_empty());
        assert_eq!(hub.list_for_user(1).len(), 2);
        drop(new);
        assert_eq!(got(&mut tab), [CHANGED]);
    }

    #[test]
    fn an_empty_device_is_never_a_target() {
        let hub = Hub::new();
        let mut a = hub.connect(1, at(""));
        let mut b = hub.connect(1, at(""));
        assert!(got(&mut a).len() == 1 && got(&mut b).len() == 1);
        assert!(hub.list_all().is_empty());
        drop(b);
        assert!(got(&mut a).is_empty());
    }

    #[test]
    fn dropping_a_user_closes_their_streams_and_polled_targets_and_announces() {
        let hub = Hub::new();
        let (mut a, mut b) = (hub.connect(1, at("d1#a")), hub.connect(2, at("d2#a")));
        let mut plain = hub.connect(1, Identity::default());
        hub.register_polled_target(1, at("tv#native"), None);
        let _ = (got(&mut a), got(&mut b), got(&mut plain));
        hub.drop_connections_for_user(1);
        assert_eq!(got(&mut a), ["<close>"]);
        assert_eq!(got(&mut plain).last().map(String::as_str), Some("<close>"));
        assert_eq!(got(&mut b), [] as [&str; 0]);
        assert!(hub.list_for_user(1).is_empty() && hub.list_for_user(2).len() == 1);
        assert!(hub.drain_commands(1, "tv#native").is_none());
        drop(a);
        assert!(got(&mut plain).is_empty());
    }

    #[test]
    fn a_session_scoped_drop_closes_only_that_sessions_streams() {
        let hub = Hub::new();
        let mut s1 = hub.connect_session(1, Some(10), Identity::default());
        let mut s2 = hub.connect_session(1, Some(11), Identity::default());
        let mut bare = hub.connect(1, Identity::default());
        let _ = (got(&mut s1), got(&mut s2), got(&mut bare));
        hub.drop_connections_for_session(10);
        assert_eq!(got(&mut s1), ["<close>"]);
        assert!(got(&mut s2).is_empty() && got(&mut bare).is_empty());
    }

    #[test]
    fn a_target_scoped_drop_leaves_the_users_other_devices() {
        let hub = Hub::new();
        let (mut a, mut b) = (hub.connect(1, at("d1#a")), hub.connect(1, at("d2#a")));
        let _ = (got(&mut a), got(&mut b));
        hub.drop_connections_for_target(1, "d2#a");
        hub.drop_connections_for_target(2, "d1#a");
        hub.drop_connections_for_target(1, "missing");
        assert_eq!(got(&mut b), ["<close>"]);
        assert_eq!(got(&mut a), [CHANGED]);
        assert!(hub.has_connection(&a.id) && !hub.has_connection(&b.id));
    }

    #[test]
    fn polled_targets_queue_drain_cap_and_expire() {
        let hub = Hub::new();
        let mut watcher = hub.connect(1, Identity::default());
        let _ = got(&mut watcher);
        hub.register_polled_target(1, at("tv#native"), None);
        hub.register_polled_target(1, at("tv#native"), None);
        hub.register_polled_target(1, Identity::default(), None);
        assert_eq!(got(&mut watcher), [CHANGED]);
        let key = "polled:tv#native";
        assert_eq!(hub.resolve_target(1, "tv#native").as_deref(), Some(key));
        assert_eq!(
            hub.identity_for(1, Some(key))
                .and_then(|i| i.target_id)
                .as_deref(),
            Some("tv#native")
        );
        assert!(!hub.has_connection(key));
        for _ in 0..POLLED_QUEUE_MAX {
            assert!(hub.emit_to_connection(1, key, SseEvent::QueueUpdated {}));
        }
        assert!(!hub.emit_to_connection(1, key, SseEvent::QueueUpdated {}));
        assert!(hub.drain_commands(2, "tv#native").is_none());
        assert_eq!(
            hub.drain_commands(1, "tv#native").unwrap().len(),
            POLLED_QUEUE_MAX
        );
        assert!(hub.drain_commands(1, "tv#native").unwrap().is_empty());
        let later = Instant::now() + POLLED_TARGET_TTL + Duration::from_secs(1);
        assert!(hub.collect(Some(1), later).is_empty());
        assert_eq!(got(&mut watcher), [CHANGED]);
        assert!(hub.drain_commands(1, "tv#native").is_none());
    }

    #[tokio::test]
    async fn a_playlist_change_reaches_the_owners_polled_targets_once() {
        let hub = Hub::new();
        hub.register_polled_target(1, at("tv#native"), None);
        hub.register_polled_target(2, at("tv#native"), None);
        let changed = |playlist_id| SseEvent::PlaylistChanged { playlist_id };
        let held = tokio::spawn({
            let hub = hub.clone();
            async move {
                let wait = Duration::from_secs(15);
                hub.wait_commands(1, None, "tv#native", wait).await
            }
        });
        tokio::task::yield_now().await;
        hub.emit_to_user(1, changed(7));
        let woken = tokio::time::timeout(Duration::from_secs(1), held).await;
        assert_eq!(woken.unwrap().unwrap().unwrap(), [changed(7)]);
        for id in [7, 8, 7] {
            hub.emit_to_user(1, changed(id));
        }
        assert_eq!(
            hub.drain_commands(1, "tv#native").unwrap(),
            [changed(7), changed(8)]
        );
        assert!(hub.drain_commands(2, "tv#native").unwrap().is_empty());
        for id in 0..POLLED_QUEUE_MAX as i32 {
            hub.emit_to_user(1, changed(id));
        }
        assert!(hub.emit_to_connection(1, "polled:tv#native", SseEvent::QueueUpdated {}));
        let held = hub.drain_commands(1, "tv#native").unwrap();
        assert_eq!(held.len(), POLLED_QUEUE_MAX / 2 + 1);
    }

    #[test]
    fn a_polled_device_is_per_account() {
        let hub = Hub::new();
        hub.register_polled_target(1, at("dev#native"), None);
        hub.register_polled_target(2, at("dev#native"), None);
        let key = hub.resolve_target(1, "dev#native").unwrap();
        assert!(hub.emit_to_connection(1, &key, SseEvent::QueueUpdated {}));
        assert!(hub.drain_commands(2, "dev#native").unwrap().is_empty());
        assert_eq!(hub.drain_commands(1, "dev#native").unwrap().len(), 1);
        hub.drop_connections_for_target(2, "dev#native");
        assert!(hub.list_for_user(2).is_empty() && hub.list_for_user(1).len() == 1);
    }

    #[test]
    fn a_silent_stream_is_unlisted_until_its_next_keepalive() {
        let hub = Hub::new();
        let quiet = hub.connect(1, at("quiet#a"));
        let _never = hub.connect(1, at("old#a"));
        assert!(hub.keepalive(1, &quiet.id));
        assert!(!hub.keepalive(2, &quiet.id) && !hub.keepalive(1, "gone"));
        let mut watcher = hub.connect(1, Identity::default());
        got(&mut watcher);
        let later = Instant::now() + SSE_SILENCE + Duration::from_secs(1);
        let ids = |rows: Vec<Target>| -> Vec<String> {
            rows.into_iter()
                .filter_map(|t| t.identity.target_id)
                .collect()
        };
        assert_eq!(ids(hub.collect(Some(1), later)), vec!["old#a"]);
        hub.collect(Some(1), later);
        assert_eq!(got(&mut watcher), [CHANGED]);
        assert!(hub.keepalive(1, &quiet.id));
        assert_eq!(ids(hub.collect(Some(1), Instant::now())).len(), 2);
    }

    #[test]
    fn a_native_face_speaks_for_its_device() {
        let hub = Hub::new();
        let _tab = hub.connect(1, at("dev"));
        let _other = hub.connect(1, at("other"));
        let _party = hub.connect(1, at("dev#party"));
        hub.register_polled_target(1, at("dev#native"), None);
        let listed = |hub: &Hub| -> Vec<String> {
            let mut ids: Vec<String> = hub
                .list_for_user(1)
                .into_iter()
                .filter(Target::is_remote)
                .filter_map(|t| t.identity.target_id)
                .collect();
            ids.sort();
            ids
        };
        assert_eq!(listed(&hub), vec!["dev#native", "other"]);
        assert!(
            hub.list_for_user(1)
                .iter()
                .any(|t| t.identity.target_id.as_deref() == Some("dev#party"))
        );
        assert_eq!(hub.resolve_target(1, "dev").unwrap(), "polled:dev#native");
        assert_eq!(
            hub.native_face(1, "dev").unwrap().connection_id,
            "polled:dev#native"
        );
        assert!(hub.native_face(2, "dev").is_none());
        hub.drop_connections_for_target(1, "dev#native");
        assert_eq!(listed(&hub), vec!["dev", "other"]);
    }

    #[test]
    fn leaving_the_face_hands_its_pending_commands_to_the_web_stream() {
        let hub = Hub::new();
        let mut tab = hub.connect(1, at("dev#tab"));
        hub.register_polled_target(1, at("dev#native"), Some(vec!["play".into()]));
        assert_eq!(
            hub.list_for_user(1)[0].actions.as_deref(),
            Some(&["play".to_owned()][..])
        );
        let face = hub.resolve_target(1, "dev#tab").unwrap();
        assert!(hub.emit_to_connection(1, &face, SseEvent::QueueUpdated {}));
        got(&mut tab);
        hub.release_polled_target(1, "dev#native");
        assert_eq!(
            got(&mut tab),
            vec!["remote.targets_changed", "queue.updated"]
        );
        assert_eq!(hub.resolve_target(1, "dev#native"), Some(tab.id.clone()));
        assert!(hub.resolve_target(1, "other#native").is_none());
    }

    #[test]
    fn leaving_the_face_reaches_a_web_stream_that_is_silent_right_now() {
        let hub = Hub::new();
        let mut tab = hub.connect(1, at("dev#tab"));
        hub.register_polled_target(1, at("dev#native"), None);
        let face = hub.resolve_target(1, "dev#native").unwrap();
        assert!(hub.emit_to_connection(1, &face, SseEvent::QueueUpdated {}));
        hub.lock().conns.get_mut(&tab.id).unwrap().keepalive =
            Instant::now().checked_sub(SSE_SILENCE + Duration::from_secs(1));
        got(&mut tab);
        hub.release_polled_target(1, "dev#native");
        assert!(got(&mut tab).contains(&"queue.updated".to_owned()));
    }

    #[test]
    fn leaving_the_face_prefers_a_live_stream_to_a_newer_silent_one() {
        let hub = Hub::new();
        let mut live = hub.connect(1, at("dev#a"));
        let mut frozen = hub.connect(1, at("dev#b"));
        hub.register_polled_target(1, at("dev#native"), None);
        let face = hub.resolve_target(1, "dev#native").unwrap();
        assert!(hub.emit_to_connection(1, &face, SseEvent::QueueUpdated {}));
        hub.lock().conns.get_mut(&frozen.id).unwrap().keepalive =
            Instant::now().checked_sub(SSE_SILENCE + Duration::from_secs(1));
        got(&mut live);
        got(&mut frozen);
        hub.release_polled_target(1, "dev#native");
        assert!(got(&mut live).contains(&"queue.updated".to_owned()));
        assert!(!got(&mut frozen).contains(&"queue.updated".to_owned()));
    }

    fn queued_face(hub: &Hub) {
        hub.register_polled_target(1, at("dev#native"), None);
        let face = hub.resolve_target(1, "dev#native").unwrap();
        assert!(hub.emit_to_connection(1, &face, SseEvent::QueueUpdated {}));
    }

    #[test]
    fn a_release_with_no_web_stream_keeps_the_commands_for_the_one_that_follows() {
        let hub = Hub::new();
        queued_face(&hub);
        hub.release_polled_target(1, "dev#native");
        let mut party = hub.connect(1, at("dev#party"));
        let mut other = hub.connect(2, at("dev#tab"));
        assert_eq!(got(&mut party), ["sse.connected"]);
        assert_eq!(got(&mut other), ["sse.connected"]);
        let mut tab = hub.connect(1, at("dev#tab"));
        assert_eq!(got(&mut tab), ["sse.connected", "queue.updated"]);
        let mut again = hub.connect(1, at("dev#tab2"));
        assert_eq!(got(&mut again), ["sse.connected"]);
        assert!(hub.lock().parked.is_empty());
    }

    #[test]
    fn a_parked_event_is_dropped_once_its_own_deadline_passed() {
        let hub = Hub::new();
        queued_face(&hub);
        hub.release_polled_target(1, "dev#native");
        for p in hub.lock().parked.get_mut(&(1, "dev".to_owned())).unwrap() {
            p.deadline = now_ms() - 1;
        }
        let mut tab = hub.connect(1, at("dev#tab"));
        assert_eq!(got(&mut tab), ["sse.connected"]);
        assert!(hub.lock().parked.is_empty());
    }

    #[test]
    fn a_parked_command_lives_until_its_own_expiry() {
        let hub = Hub::new();
        hub.register_polled_target(1, at("dev#native"), None);
        let face = hub.resolve_target(1, "dev#native").unwrap();
        let cmd = |expires_at| command(RemoteAction::Play, expires_at);
        assert!(hub.emit_to_connection(1, &face, cmd(now_ms() + 60_000)));
        assert!(hub.emit_to_connection(1, &face, cmd(now_ms() - 1)));
        hub.release_polled_target(1, "dev#native");
        let mut tab = hub.connect(1, at("dev#tab"));
        assert_eq!(got(&mut tab), ["sse.connected", "remote.command"]);
    }

    #[test]
    fn only_a_parked_load_outlives_the_ack_budget() {
        let at = now_ms();
        let cmd = |action| command(action, at + COMMAND_TTL_MS);
        assert_eq!(
            park_deadline(&cmd(RemoteAction::Load), at),
            at + COMMAND_TTL_MS
        );
        assert_eq!(
            park_deadline(&cmd(RemoteAction::Next), at),
            at + PARK_TTL_MS
        );
    }

    #[test]
    fn a_second_release_adds_to_the_parked_events() {
        let hub = Hub::new();
        queued_face(&hub);
        hub.release_polled_target(1, "dev#native");
        queued_face(&hub);
        hub.release_polled_target(1, "dev#native");
        let mut tab = hub.connect(1, at("dev#tab"));
        assert_eq!(
            got(&mut tab),
            ["sse.connected", "queue.updated", "queue.updated"]
        );
    }

    #[test]
    fn a_device_that_never_reconnects_leaves_nothing_parked() {
        let hub = Hub::new();
        queued_face(&hub);
        hub.release_polled_target(1, "dev#native");
        for p in hub.lock().parked.get_mut(&(1, "dev".to_owned())).unwrap() {
            p.deadline = now_ms() - 1;
        }
        let _other = hub.connect(2, at("elsewhere#tab"));
        assert!(hub.lock().parked.is_empty());
    }

    #[test]
    fn a_logout_or_a_drop_clears_the_parked_commands() {
        let hub = Hub::new();
        queued_face(&hub);
        hub.release_polled_target(1, "dev#native");
        hub.drop_connections_for_target(1, "dev#tab");
        assert!(hub.lock().parked.is_empty());
        queued_face(&hub);
        hub.release_polled_target(1, "dev#native");
        hub.drop_connections_for_user(1);
        assert!(hub.lock().parked.is_empty());
    }

    #[test]
    fn changed_actions_announce_the_targets_again() {
        let hub = Hub::new();
        let mut watcher = hub.connect(1, Identity::default());
        let acts = |a: &[&str]| Some(a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        hub.register_polled_target(1, at("dev#native"), acts(&["play"]));
        got(&mut watcher);
        hub.register_polled_target(1, at("dev#native"), acts(&["play"]));
        assert!(got(&mut watcher).is_empty());
        hub.register_polled_target(1, at("dev#native"), acts(&["play", "seek"]));
        assert_eq!(got(&mut watcher), [CHANGED]);
    }

    #[test]
    fn targets_list_newest_first_and_resolve_to_the_newest() {
        let hub = Hub::new();
        let _a = hub.connect(1, at("d1#a"));
        std::thread::sleep(Duration::from_millis(2));
        let b = hub.connect(1, at("d2#a"));
        let _c = hub.connect(2, at("d3#a"));
        let ids: Vec<_> = hub
            .list_for_user(1)
            .iter()
            .map(|t| t.identity.target_id.clone().unwrap())
            .collect();
        assert_eq!(ids, ["d2#a", "d1#a"]);
        assert_eq!(hub.list_all().len(), 3);
        assert_eq!(hub.resolve_target(1, "d2#a"), Some(b.id.clone()));
        assert_eq!(hub.resolve_target(1, "d3#a"), None);
        let target = |user, conn: Option<&str>| hub.identity_for(user, conn)?.target_id;
        assert_eq!(target(1, Some(&b.id)).as_deref(), Some("d2#a"));
        assert_eq!(target(2, Some(&b.id)), None);
        assert_eq!(target(1, None), None);
    }

    #[test]
    fn attribution_is_taken_once_for_the_same_file_within_a_minute() {
        let hub = Hub::new();
        hub.claim_attribution("t", 5, 10);
        assert_eq!(hub.take_attribution(Some("t"), 10), Some(5));
        assert_eq!(hub.take_attribution(Some("t"), 10), None);
        hub.claim_attribution("t", 5, 10);
        assert_eq!(hub.take_attribution(Some("t"), 11), None);
        assert_eq!(hub.take_attribution(Some("t"), 10), None);
        hub.claim_attribution("t", 5, 10);
        let late = Instant::now() + ATTRIBUTION_TTL + Duration::from_secs(1);
        assert_eq!(hub.take_attribution_at(Some("t"), 10, late), None);
        assert_eq!(hub.take_attribution(None, 10), None);
    }

    #[test]
    fn the_household_hook_runs_for_remote_events_of_emit_to_user_only() {
        let hub = Hub::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let n = calls.clone();
        hub.register_household_fan_out(move |_, owner| {
            assert_eq!(owner, 1);
            n.fetch_add(1, Ordering::SeqCst);
        });
        hub.emit_to_user(1, SseEvent::QueueUpdated {});
        hub.emit_to_users(&[1], SseEvent::RemoteTargetsChanged {});
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        hub.emit_to_user(
            1,
            SseEvent::RemoteStopped {
                target_id: "t".into(),
                session_id: "s".into(),
            },
        );
        let c = hub.connect(1, at("d#a"));
        drop(c);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    fn command(action: RemoteAction, expires_at: i64) -> SseEvent {
        SseEvent::RemoteCommand {
            cmd_id: "c".into(),
            expires_at,
            by_target_id: None,
            action,
            media_id: None,
            media_type: None,
            media_file_id: None,
            episode_id: None,
            item_id: None,
            position_seconds: None,
            level: None,
            muted: None,
            track_id: None,
            subtitle_id: None,
            quality_id: None,
            paused: None,
            queue: None,
            shuffle: None,
            repeat: None,
            kind: None,
            item_ids: None,
            position: None,
            stem_mode: None,
            pitch: None,
            stage: None,
            key: None,
            field_id: None,
            text: None,
            submit: None,
        }
    }

    #[test]
    fn a_screen_is_told_to_its_owner_only_and_only_when_it_changed() {
        let hub = Hub::new();
        hub.register_household_fan_out({
            let hub = hub.clone();
            move |ev, _| hub.emit_to_users(&[2], ev.clone())
        });
        let mut owner = hub.connect(1, at("phone#tab"));
        let mut admin = hub.connect(2, at("other#tab"));
        let said = |active| TargetScreen {
            screen: Screen {
                active,
                field: None,
            },
            ip: None,
        };
        assert!(!hub.set_screen(1, "tv#native", said(true)));
        hub.register_polled_target(1, at("tv#native"), None);
        got(&mut owner);
        got(&mut admin);
        assert!(!hub.set_screen(2, "tv#native", said(true)));
        assert!(hub.set_screen(1, "tv#native", said(true)));
        assert!(hub.set_screen(1, "tv#native", said(true)));
        hub.register_polled_target(1, at("tv#native"), None);
        assert_eq!(got(&mut owner), ["remote.screen"]);
        assert!(got(&mut admin).is_empty());
        let row = hub.native_face(1, "tv").unwrap();
        assert_eq!(row.screen, Some(said(true)), "a new registration keeps it");
    }

    #[test]
    fn a_drain_drops_the_commands_already_expired_on_the_server_clock() {
        let hub = Hub::new();
        hub.register_polled_target(1, at("tv#native"), None);
        let face = hub.resolve_target(1, "tv#native").unwrap();
        let live = command(RemoteAction::Pause, now_ms() + 5_000);
        assert!(hub.emit_to_connection(1, &face, command(RemoteAction::Play, now_ms() - 1)));
        assert!(hub.emit_to_connection(1, &face, live.clone()));
        assert!(hub.emit_to_connection(1, &face, SseEvent::QueueUpdated {}));
        assert_eq!(
            hub.drain_commands(1, "tv#native").unwrap(),
            [live, SseEvent::QueueUpdated {}]
        );
    }

    #[test]
    fn a_full_stream_queue_is_reported_not_delivered_and_the_stream_closed() {
        let hub = Hub::new();
        let tv = hub.connect(1, at("tv#a"));
        let accepted: Vec<bool> = (0..CONN_QUEUE_MAX)
            .map(|_| hub.emit_to_connection(1, &tv.id, SseEvent::QueueUpdated {}))
            .collect();
        assert!(accepted[..CONN_QUEUE_MAX - 1].iter().all(|ok| *ok));
        assert!(!accepted[CONN_QUEUE_MAX - 1]);
        assert!(!hub.has_connection(&tv.id));
    }

    #[test]
    fn leaving_the_face_does_not_hand_a_stale_command_to_a_live_stream() {
        let hub = Hub::new();
        let mut tab = hub.connect(1, at("dev#tab"));
        hub.register_polled_target(1, at("dev#native"), None);
        let face = hub.resolve_target(1, "dev#native").unwrap();
        // Past the sender's ack budget (6 s) though still inside its 10 s expiry.
        let stale = command(
            RemoteAction::Next,
            now_ms() + COMMAND_TTL_MS - PARK_TTL_MS - 1,
        );
        assert!(hub.emit_to_connection(1, &face, stale));
        assert!(hub.emit_to_connection(1, &face, command(RemoteAction::Play, now_ms() + 9_000)));
        got(&mut tab);
        hub.release_polled_target(1, "dev#native");
        assert_eq!(got(&mut tab), [CHANGED, "remote.command"]);
    }

    fn progress(command: &str, current: f64) -> SseEvent {
        SseEvent::TaskProgress {
            command: command.into(),
            current: current.into(),
            total: 10.0.into(),
            message: String::new(),
            subject: None,
        }
    }

    /// Registers a resolver admitting only `admit`; returns how many frames it was asked about.
    fn resolver_for(hub: &Hub, admit: Vec<i32>) -> Arc<AtomicUsize> {
        let asked = Arc::new(AtomicUsize::new(0));
        let n = asked.clone();
        hub.register_scope_resolver(
            Arc::new(move |_, users| {
                n.fetch_add(1, Ordering::SeqCst);
                let admit = admit.clone();
                Box::pin(async move { users.into_iter().filter(|u| admit.contains(u)).collect() })
            }),
            Arc::new(|| {}),
        );
        asked
    }

    #[tokio::test]
    async fn a_scoped_frame_reaches_only_the_users_the_resolver_admits() {
        let hub = Hub::new();
        resolver_for(&hub, vec![1]);
        let mut seen = hub.connect(1, Identity::default());
        let mut hidden = hub.connect(2, Identity::default());
        got(&mut seen);
        got(&mut hidden);
        hub.emit_scoped(Scope::Media(7), SseEvent::QueueUpdated {});
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        assert_eq!(got(&mut seen), ["queue.updated"]);
        assert!(got(&mut hidden).is_empty());
    }

    #[tokio::test]
    async fn scoped_frames_arrive_in_emit_order() {
        let hub = Hub::new();
        resolver_for(&hub, vec![1]);
        let mut c = hub.connect(1, Identity::default());
        got(&mut c);
        hub.emit_admin(SseEvent::CommandStarted { name: "c".into() });
        hub.emit_scoped(Scope::Media(1), SseEvent::QueueUpdated {});
        hub.emit_admin(SseEvent::CommandCompleted {
            name: "c".into(),
            status: "completed".into(),
        });
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        assert_eq!(
            got(&mut c),
            ["command.started", "queue.updated", "command.completed"]
        );
    }

    #[tokio::test]
    async fn task_progress_coalesces_per_command_and_keeps_the_other_frames() {
        let hub = Hub::new();
        let asked = resolver_for(&hub, vec![1]);
        let mut c = hub.connect(1, Identity::default());
        got(&mut c);
        for i in 0..5 {
            hub.emit_task(progress("a", f64::from(i)));
            hub.emit_task(progress("b", f64::from(i)));
        }
        hub.emit_admin(SseEvent::CommandStarted { name: "c".into() });
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        assert_eq!(
            got(&mut c),
            ["task.progress", "task.progress", "command.started"]
        );
        assert_eq!(asked.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_scoped_frame_without_a_resolver_is_dropped() {
        let hub = Hub::new();
        let mut c = hub.connect(1, Identity::default());
        got(&mut c);
        hub.emit_scoped(Scope::Settings, SseEvent::QueueUpdated {});
        assert!(got(&mut c).is_empty());
    }

    #[tokio::test]
    async fn a_full_scoped_queue_drops_the_frame_not_the_caller() {
        let hub = Hub::new();
        let (tx, _rx) = mpsc::channel(1);
        *hub.0.scoped.lock_clean() = Some(tx);
        hub.emit_scoped(Scope::Settings, SseEvent::QueueUpdated {});
        hub.emit_scoped(Scope::Settings, SseEvent::QueueUpdated {});
    }

    #[test]
    fn invalidating_without_a_resolver_is_a_no_op() {
        let hub = Hub::new();
        hub.invalidate_scopes();
    }

    #[tokio::test]
    async fn invalidating_calls_the_resolvers_hook() {
        let hub = Hub::new();
        let hits = Arc::new(AtomicUsize::new(0));
        let n = hits.clone();
        hub.register_scope_resolver(
            Arc::new(|_, users| Box::pin(async move { users })),
            Arc::new(move || {
                n.fetch_add(1, Ordering::SeqCst);
            }),
        );
        hub.invalidate_scopes();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    const LONG: Duration = Duration::from_secs(15);

    /// Spawns a held poll and lets it park.
    async fn held(hub: &Hub, session: i32) -> tokio::task::JoinHandle<Option<Vec<SseEvent>>> {
        let h = hub.clone();
        let task =
            tokio::spawn(async move { h.wait_commands(1, Some(session), "tv#native", LONG).await });
        tokio::task::yield_now().await;
        assert!(!task.is_finished());
        task
    }

    fn polled_tv() -> (Hub, String) {
        let hub = Hub::new();
        hub.register_polled_target(1, at("tv#native"), None);
        let face = hub.resolve_target(1, "tv#native").unwrap();
        (hub, face)
    }

    #[tokio::test(start_paused = true)]
    async fn a_held_poll_answers_on_a_command_or_when_the_time_is_up() {
        let (hub, face) = polled_tv();
        let started = tokio::time::Instant::now();
        let poll = held(&hub, 7).await;
        assert!(hub.emit_to_connection(1, &face, SseEvent::QueueUpdated {}));
        assert_eq!(poll.await.unwrap().unwrap(), [SseEvent::QueueUpdated {}]);
        assert_eq!(started.elapsed(), Duration::ZERO);
        assert_eq!(held(&hub, 7).await.await.unwrap().unwrap(), []);
        assert_eq!(started.elapsed(), LONG);
        assert_eq!(hub.wait_commands(1, None, "nope", LONG).await, None);
    }

    #[tokio::test]
    async fn a_dropped_poll_loses_no_command() {
        let (hub, face) = polled_tv();
        let poll = held(&hub, 7).await;
        poll.abort();
        assert!(poll.await.is_err());
        assert!(hub.emit_to_connection(1, &face, SseEvent::QueueUpdated {}));
        assert_eq!(
            hub.drain_commands(1, "tv#native").unwrap(),
            [SseEvent::QueueUpdated {}]
        );
    }

    #[tokio::test]
    async fn a_newer_poll_a_sign_out_and_a_shutdown_end_the_held_one() {
        let (hub, _) = polled_tv();
        let first = held(&hub, 7).await;
        let second = held(&hub, 7).await;
        assert_eq!(first.await.unwrap().unwrap(), []);
        hub.drop_connections_for_session(8);
        tokio::task::yield_now().await;
        assert!(!second.is_finished(), "another session's sign-out");
        hub.drop_connections_for_session(7);
        assert_eq!(second.await.unwrap().unwrap(), []);
        let poll = held(&hub, 7).await;
        hub.drop_connections_for_target(1, "tv#native");
        assert_eq!(poll.await.unwrap().unwrap(), []);
        hub.register_polled_target(1, at("tv#native"), None);
        let poll = held(&hub, 7).await;
        hub.shutdown();
        assert_eq!(poll.await.unwrap().unwrap(), []);
    }

    #[tokio::test]
    async fn a_held_poll_keeps_the_device_present() {
        let (hub, face) = polled_tv();
        hub.lock()
            .polled
            .get_mut(&(1, face.clone()))
            .unwrap()
            .last_poll -= POLLED_TARGET_TTL - Duration::from_secs(1);
        let poll = held(&hub, 7).await;
        assert!(hub.lock().polled[&(1, face)].last_poll.elapsed() < Duration::from_secs(1));
        poll.abort();
    }

    #[test]
    fn shutdown_closes_every_stream() {
        let hub = Hub::new();
        let mut c = hub.connect(1, Identity::default());
        let _ = got(&mut c);
        hub.shutdown();
        assert_eq!(got(&mut c), ["<close>"]);
        assert!(*hub.0.down.borrow());
        let mut late = hub.connect(1, Identity::default());
        assert_eq!(got(&mut late), ["sse.connected", "<close>"]);
    }

    #[test]
    fn connection_ids_are_v4_uuids() {
        let id = uuid_v4();
        let p: Vec<_> = id.split('-').map(str::len).collect();
        assert_eq!(p, [8, 4, 4, 4, 12]);
        assert!(id.as_bytes()[14] == b'4' && "89ab".contains(id.as_bytes()[19] as char));
    }
}
