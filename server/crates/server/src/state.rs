//! Shared handler state (`State<AppState>`); no DI container, plain fields.
use crate::{
    auth_token::Jwt, config::Config, engine::Engine, events::Hub, images::ImageStore,
    metadata::Metadata, playback::Debounce, plugins::Claims, presence::Presence, qoe::Qoe, stream,
    system,
};
use sqlx::PgPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub cfg: Arc<Config>,
    pub jwt: Arc<Jwt>,
    pub engine: Engine,
    pub hub: Hub,
    pub presence: Presence,
    pub account_sessions: crate::account_session::AccountSessions,
    pub parties: crate::party::Parties,
    pub relay: crate::party::Relay,
    pub qoe: Qoe,
    pub debounce: Arc<Debounce>,
    pub stream: Arc<stream::Shared>,
    pub ingest: Arc<crate::ingest::Shared>,
    /// Read: what places or moves files under the library folders; write: what changes a folder's path.
    pub folder_moves: Arc<tokio::sync::RwLock<()>>,
    pub metadata: Arc<Metadata>,
    pub xem: Arc<crate::scene::Xem>,
    pub images: Arc<ImageStore>,
    pub image_keys: Arc<crate::images::keys::Keys>,
    pub system: Arc<system::Shared>,
    pub jobs: Arc<Claims>,
    pub tasks: crate::tasks::Tasks,
    pub watch: Arc<crate::libraries::watch::Service>,
    pub queue: Arc<crate::queue::Shared>,
    pub subtitles: Arc<crate::subtitles::Shared>,
    pub livetv: Arc<crate::livetv::Shared>,
    pub plugins: Arc<crate::plugins::Plugins>,
    pub karaoke: Arc<crate::karaoke::Shared>,
    pub login_throttle: Arc<crate::auth::LoginThrottle>,
    /// Wrong pairing codes per approver, apart from login so no username can collide with its key.
    pub pairing_throttle: Arc<crate::auth::LoginThrottle>,
    /// Its own map, so no client-named key shares it.
    pub setup_throttle: Arc<crate::auth::LoginThrottle>,
    /// Problem reports created per user, apart from login so no username can collide with its key.
    pub problem_throttle: Arc<crate::auth::LoginThrottle>,
    /// Password reset requests, apart from login so no username can collide with its keys.
    pub reset_throttle: Arc<crate::auth::LoginThrottle>,
    /// Share passwords and unknown share links; its own map, apart from login.
    pub share_throttle: Arc<crate::auth::LoginThrottle>,
    pub rooms: crate::shares::play::Rooms,
    /// OpenID Connect caches and outbound network; a test harness swaps the network.
    pub oidc: Arc<crate::auth::oidc::Oidc>,
    pub passkeys: Arc<crate::auth::passkeys::Ceremonies>,
    pub sse_tickets: Arc<crate::events::Tickets>,
    /// The Gmail account mail leaves from; a test harness swaps Google.
    pub google: Arc<crate::email::Google>,
    /// Base URL of the Kobo store the proxy forwards to; only a test harness sets another.
    pub kobo_store: Arc<str>,
    /// Where converted KEPUB files live; `None` is `<cache dir>/kepub`, only a test harness sets one.
    pub kepub_cache: Option<Arc<std::path::Path>>,
    /// Signs the read grants of remote workers, so they outlive a restart.
    pub grant_key: Arc<[u8]>,
    /// Signs the tokens the front presents to playback nodes (`queue::node`).
    pub node_key: Arc<[u8]>,
    pub push: Arc<crate::push::Push>,
    /// Encrypts the secrets of `subsonic` device tokens (`device-tokens.md` rule 15).
    pub subsonic_key: Arc<[u8]>,
    /// The parents of a series request whose children are being imported (`requests.md` rule 59).
    /// Signs the playback session ids of the ABS API (`abs.md` rule 15).
    pub abs_key: Arc<[u8]>,
    /// Encrypts the secrets of login-issued `abs` device tokens (`device-tokens.md` rule 15).
    pub abs_secret_key: Arc<[u8]>,
}

impl AppState {
    /// The plugin namespaces declared now, to parse or normalise an id of one.
    pub fn namespaces(&self) -> Arc<fliks_domain::external_id::Namespaces> {
        self.plugins.namespaces.get()
    }

    /// `jwt_secret` is the resolved secret (`jwt_secret::resolve`); TTLs come from `cfg`.
    pub fn new(db: PgPool, cfg: Config, jwt_secret: &str) -> Self {
        let presence = Presence::default();
        let qoe = Qoe::new(db.clone());
        let jobs: Arc<Claims> = Arc::default();
        let plugins = Arc::new(crate::plugins::Plugins::new(
            db.clone(),
            crate::plugins::Options::from_config(&cfg),
        ));
        let node_key = crate::queue::node::key(jwt_secret);
        let engine = Engine::new(&cfg.engine_url, &cfg.engine_token);
        engine.set_node_key(node_key.clone());
        Self {
            jwt: Arc::new(Jwt::new(
                jwt_secret,
                cfg.jwt_ttl_secs,
                cfg.stream_token_ttl_secs,
            )),
            engine,
            hub: crate::events::scoped::hub(db.clone()),
            presence,
            account_sessions: Default::default(),
            parties: crate::party::Parties::default(),
            relay: crate::party::Relay::default(),
            qoe,
            debounce: Arc::default(),
            stream: Arc::default(),
            ingest: Arc::default(),
            folder_moves: Arc::default(),
            metadata: Arc::new(Metadata::new(db.clone())),
            images: Arc::new(ImageStore::new()),
            image_keys: Arc::new(crate::images::keys::Keys::new(db.clone())),
            xem: Arc::default(),
            system: Arc::default(),
            jobs: jobs.clone(),
            tasks: crate::tasks::Tasks::new(jobs.clone()),
            watch: Arc::default(),
            queue: Arc::default(),
            subtitles: Arc::new(
                crate::subtitles::Shared::default().with_own_ports(cfg.own_ports()),
            ),
            livetv: Arc::default(),
            plugins,
            karaoke: Arc::default(),
            login_throttle: Arc::default(),
            pairing_throttle: Arc::default(),
            setup_throttle: Arc::default(),
            problem_throttle: Arc::default(),
            reset_throttle: Arc::default(),
            share_throttle: Arc::default(),
            rooms: Default::default(),
            oidc: Arc::default(),
            passkeys: Arc::default(),
            sse_tickets: Arc::default(),
            google: Arc::new(crate::email::Google::new(jwt_secret)),
            kobo_store: crate::kobo::STORE.into(),
            kepub_cache: None,
            grant_key: <sha2::Sha256 as sha2::Digest>::digest(format!(
                "fliks-job-grants:{jwt_secret}"
            ))
            .to_vec()
            .into(),
            node_key,
            subsonic_key: <sha2::Sha256 as sha2::Digest>::digest(format!(
                "fliks-subsonic-secrets:{jwt_secret}"
            ))
            .to_vec()
            .into(),
            abs_key: <sha2::Sha256 as sha2::Digest>::digest(format!(
                "fliks-abs-sessions:{jwt_secret}"
            ))
            .to_vec()
            .into(),
            abs_secret_key: <sha2::Sha256 as sha2::Digest>::digest(format!(
                "fliks-abs-secrets:{jwt_secret}"
            ))
            .to_vec()
            .into(),
            push: Arc::new(crate::push::Push::new(&cfg)),
            cfg: Arc::new(cfg),
            db,
        }
    }
}
